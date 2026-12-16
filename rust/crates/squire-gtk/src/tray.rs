//! The top bar item (StatusNotifierItem via ksni, no GTK): the label "⌨︎ 78%  🖱︎ 80%" through the AppIndicator
//! label extension (GNOME's ubuntu-appindicators shows it), one menu with each device's lines, Settings…, the
//! switches (notify when low, launch at login, percentages in the top bar), Debug, Refresh now, About and Quit.
//! Menu clicks arrive on ksni's thread and go to the GTK thread as a `Command`; the GTK thread owns every state
//! change and hands the tray its new state.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use squire_core::battery::{Battery, DEFAULT_LOW_WARNING};

use crate::core::Model;

/// What a menu click asks the GTK thread to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Open (or raise) the settings window.
    Settings,
    /// Read the batteries now.
    Refresh,
    /// Notify when a battery is low: on / off.
    Notify(bool),
    /// The autostart entry: on / off.
    LaunchAtLogin(bool),
    /// Percentages in the top bar (off: the icon alone).
    Percentages(bool),
    /// Debug: a test notification.
    TestNotification,
    /// Debug: forget which low batteries were notified.
    ResetNotifications,
    /// The About window.
    About,
    /// Leave.
    Quit,
}

/// The tray's switches, kept in `settings.json` (the Python tray's file and keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraySettings {
    /// Low-battery notices.
    pub notify_when_low: bool,
    /// Percentages next to the icon.
    pub show_percentages: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            notify_when_low: true,
            show_percentages: true,
        }
    }
}

/// `$XDG_CONFIG_HOME`, else ~/.config.
pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

/// The tray's settings file.
pub fn settings_file() -> PathBuf {
    config_dir().join("squire-gear").join("settings.json")
}

/// The login autostart entry.
pub fn autostart_file() -> PathBuf {
    config_dir().join("autostart").join("squire-gear.desktop")
}

impl TraySettings {
    /// The switches from `path`; a missing, unreadable or wrongly typed value keeps its default.
    pub fn load(path: &Path) -> Self {
        let data: Map<String, Value> = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut s = Self::default();
        if let Some(v) = data.get("notify_when_low").and_then(Value::as_bool) {
            s.notify_when_low = v;
        }
        if let Some(v) = data.get("show_percentages").and_then(Value::as_bool) {
            s.show_percentages = v;
        }
        s
    }

    /// Write them to `path` (errors ignored: the switch still holds for this run).
    pub fn save(&self, path: &Path) {
        let text = json!({"notify_when_low": self.notify_when_low, "show_percentages": self.show_percentages});
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text.to_string());
    }
}

/// A value quoted for a .desktop file's Exec line.
fn desktop_quote(s: &str) -> String {
    let escaped = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$");
    format!("\"{escaped}\"")
}

/// The autostart entry: this binary with `--tray` (the tray alone at login, no window).
pub fn autostart_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Squire\nComment=Battery of ROG keyboard and mouse in the top bar\n\
         Exec={} --tray\nIcon=squire-gear\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        desktop_quote(&exe.to_string_lossy())
    )
}

/// Write or remove the autostart entry; returns whether it exists now.
pub fn set_launch_at_login(enabled: bool, path: &Path, exe: &Path) -> bool {
    if enabled {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, autostart_entry(exe));
    } else {
        let _ = std::fs::remove_file(path);
    }
    path.exists()
}

/// An autostart entry that starts another command (0.9's `/usr/bin/squire-tray`, a moved binary) is written again
/// for `exe`; returns whether it was. No entry: nothing (launch at login stays off).
pub fn refresh_launch_at_login(path: &Path, exe: &Path) -> bool {
    match std::fs::read_to_string(path) {
        Ok(text) if text != autostart_entry(exe) => std::fs::write(path, autostart_entry(exe)).is_ok(),
        _ => false,
    }
}

/// Text style for symbols: monochrome, never colour emoji.
const TEXT_STYLE: &str = "\u{fe0e}";

fn symbol(kind: &str) -> String {
    let base = if kind == "keyboard" { "\u{2328}" } else { "\u{1f5b1}" };
    format!("{base}{TEXT_STYLE}")
}

fn bolt() -> String {
    format!("\u{26a1}{TEXT_STYLE}")
}

/// The top bar item's state.
pub struct Tray {
    /// Every model, in devices.json's order (one label part and menu block each).
    pub models: Vec<Model>,
    /// The last poll's results.
    pub batteries: Vec<Battery>,
    /// No poll finished yet: "Looking for devices…".
    pub first_poll_pending: bool,
    /// A poll runs (Refresh now is greyed out).
    pub refreshing: bool,
    /// The switches.
    pub settings: TraySettings,
    /// Whether the autostart entry exists.
    pub launch_at_login: bool,
    /// Debug: the notification service.
    pub notification_status: String,
    /// Debug: the time of the last poll, `HH:MM:SS`.
    pub last_update: Option<String>,
    /// Folder with squire-gear-symbolic.svg.
    pub icon_dir: String,
    /// Menu clicks go here.
    pub commands: async_channel::Sender<Command>,
}

impl Tray {
    fn battery(&self, id: &str) -> Option<&Battery> {
        self.batteries.iter().find(|b| b.device == id)
    }

    /// "⌨︎ 78%  🖱︎ 80%"; empty in icon-only mode.
    pub fn label(&self) -> String {
        if !self.settings.show_percentages {
            return String::new();
        }
        self.models
            .iter()
            .map(|m| {
                let value = match self.battery(&m.id) {
                    Some(Battery {
                        percent: Some(p),
                        charging,
                        ..
                    }) => format!("{p}%{}", if *charging { bolt() } else { String::new() }),
                    _ => "–".into(),
                };
                format!("{} {value}", symbol(&m.kind))
            })
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// The widest label: keeps the top bar item's width stable.
    fn guide(&self) -> String {
        if !self.settings.show_percentages {
            return String::new();
        }
        self.models
            .iter()
            .map(|m| format!("{} 100%{}", symbol(&m.kind), bolt()))
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// Menu lines of one device: name, bar + percentage, connection + warning level.
    pub fn device_lines(&self, model: &Model) -> Vec<String> {
        if self.first_poll_pending {
            return vec![model.name.clone(), "Looking for devices…".into()];
        }
        let Some(b) = self.battery(&model.id) else {
            return vec![model.name.clone(), "Not found".into()];
        };
        let Some(p) = b.percent else {
            let status = match b.status.as_str() {
                "asleep" => "Asleep / not connected",
                "no-response" => "No response",
                "no-access" => "No access: install the udev rule (see README)",
                "error" => "Error",
                other => other,
            };
            return vec![b.name.clone(), status.into()];
        };
        let warning = b.low_warning.unwrap_or(DEFAULT_LOW_WARNING);
        let state = if b.charging {
            " charging"
        } else if p <= warning {
            " low"
        } else {
            ""
        };
        // Python's round(): halves to even, so 25 % gives two blocks as in the Python tray
        let filled = ((f64::from(p) / 10.0).round_ties_even() as usize).min(10);
        let bar = "▰".repeat(filled) + &"▱".repeat(10 - filled);
        let connection = crate::widgets::connection_label(&b.connection);
        let caption = if b.connection == "bluetooth" {
            format!("{connection} · level only, no charging state")
        } else if b.low_warning == Some(0) {
            format!("{connection} · no low-battery warning")
        } else {
            format!("{connection} · warning at {warning}%")
        };
        let bolt = if b.charging {
            format!(" {}", bolt())
        } else {
            String::new()
        };
        vec![b.name.clone(), format!("{bar}  {p}%{bolt}{state}"), caption]
    }
}

fn send(command: Command) -> Box<dyn Fn(&mut Tray) + Send> {
    Box::new(move |t: &mut Tray| {
        let _ = t.commands.send_blocking(command);
    })
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "squire-gear".into()
    }

    fn title(&self) -> String {
        "Squire".into()
    }

    fn icon_name(&self) -> String {
        "squire-gear-symbolic".into()
    }

    fn icon_theme_path(&self) -> String {
        self.icon_dir.clone()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn x_ayatana_label(&self) -> String {
        self.label()
    }

    fn x_ayatana_label_guide(&self) -> String {
        self.guide()
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
        let item = |label: &str, command: Command| -> ksni::MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: send(command),
                ..Default::default()
            }
            .into()
        };
        let info = |label: String| -> ksni::MenuItem<Self> {
            StandardItem {
                label,
                enabled: false,
                ..Default::default()
            }
            .into()
        };
        let check = |label: &str, checked: bool, command: fn(bool) -> Command| -> ksni::MenuItem<Self> {
            CheckmarkItem {
                label: label.into(),
                checked,
                activate: send(command(!checked)),
                ..Default::default()
            }
            .into()
        };
        let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();
        for model in &self.models {
            items.extend(self.device_lines(model).into_iter().map(info));
            items.push(ksni::MenuItem::Separator);
        }
        items.push(item("Settings…", Command::Settings));
        items.push(ksni::MenuItem::Separator);
        items.push(check("Notify when low", self.settings.notify_when_low, Command::Notify));
        items.push(check("Launch at login", self.launch_at_login, Command::LaunchAtLogin));
        items.push(check(
            "Show percentages in top bar",
            self.settings.show_percentages,
            Command::Percentages,
        ));
        items.push(ksni::MenuItem::Separator);
        items.push(
            SubMenu {
                label: "Debug".into(),
                submenu: vec![
                    info(format!("Notifications: {}", self.notification_status)),
                    info(format!("Last update: {}", self.last_update.as_deref().unwrap_or("–"))),
                    ksni::MenuItem::Separator,
                    item("Send test notification", Command::TestNotification),
                    item("Reset notification state", Command::ResetNotifications),
                ],
                ..Default::default()
            }
            .into(),
        );
        items.push(ksni::MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Refresh now".into(),
                enabled: !self.refreshing,
                activate: send(Command::Refresh),
                ..Default::default()
            }
            .into(),
        );
        items.push(item("About Squire", Command::About));
        items.push(item("Quit", Command::Quit));
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tray(batteries: Vec<Battery>) -> Tray {
        Tray {
            models: crate::core::models(),
            batteries,
            first_poll_pending: false,
            refreshing: false,
            settings: TraySettings::default(),
            launch_at_login: false,
            notification_status: String::new(),
            last_update: None,
            icon_dir: String::new(),
            commands: async_channel::unbounded().0,
        }
    }

    fn demo_keyboard() -> Battery {
        crate::core::read(true)
            .batteries
            .remove("falchion-rx-lp")
            .expect("demo keyboard")
    }

    /// The label shows both devices in devices.json's order, a dash for one not found; empty in icon-only mode.
    #[test]
    fn label_like_the_python_tray() {
        let mut t = tray(vec![demo_keyboard()]);
        assert_eq!(t.label(), "\u{2328}\u{fe0e} 78%  \u{1f5b1}\u{fe0e} –");
        t.settings.show_percentages = false;
        assert_eq!(t.label(), "");
        assert_eq!(t.guide(), "");
    }

    /// Menu lines: name, bar rounded half to even, connection and warning; charging and low marked.
    #[test]
    fn device_lines() {
        let mut b = demo_keyboard();
        b.percent = Some(25);
        let t = tray(vec![b.clone()]);
        let keyboard = &t.models[0];
        assert_eq!(
            t.device_lines(keyboard),
            [
                "ROG Falchion RX LP",
                "▰▰▱▱▱▱▱▱▱▱  25%",
                "Omni receiver · warning at 20%"
            ]
        );
        b.percent = Some(15);
        assert!(tray(vec![b.clone()]).device_lines(keyboard)[1].ends_with("15% low"));
        b.charging = true;
        assert!(tray(vec![b]).device_lines(keyboard)[1].ends_with("15% \u{26a1}\u{fe0e} charging"));
        let mut pending = tray(Vec::new());
        pending.first_poll_pending = true;
        assert_eq!(pending.device_lines(keyboard)[1], "Looking for devices…");
        assert_eq!(tray(Vec::new()).device_lines(keyboard)[1], "Not found");
    }

    /// settings.json: defaults for a missing file or a wrong type; a save reads back.
    #[test]
    fn settings_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("squire-gtk-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(TraySettings::load(&path), TraySettings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"notify_when_low": "no", "show_percentages": false}"#).unwrap();
        let loaded = TraySettings::load(&path);
        assert!(loaded.notify_when_low && !loaded.show_percentages);
        let changed = TraySettings {
            notify_when_low: false,
            show_percentages: true,
        };
        changed.save(&path);
        assert_eq!(TraySettings::load(&path), changed);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The autostart entry starts this binary with --tray, quoted for a .desktop file; off removes it.
    #[test]
    fn autostart_entry_and_switch() {
        let entry = autostart_entry(Path::new("/opt/my $dir/squire"));
        assert!(entry.contains("Exec=\"/opt/my \\$dir/squire\" --tray\n"));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
        let dir = std::env::temp_dir().join(format!("squire-gtk-autostart-{}", std::process::id()));
        let path = dir.join("autostart").join("squire-gear.desktop");
        let exe = Path::new("/usr/bin/squire");
        assert!(!refresh_launch_at_login(&path, exe)); // off stays off
        assert!(set_launch_at_login(true, &path, exe));
        assert!(!refresh_launch_at_login(&path, exe)); // current: untouched
                                                       // 0.9's entry (the Python tray's wrapper) is written again for this binary
        std::fs::write(&path, "[Desktop Entry]\nExec=/usr/bin/squire-tray\n").unwrap();
        assert!(refresh_launch_at_login(&path, exe));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), autostart_entry(exe));
        assert!(!set_launch_at_login(false, &path, exe));
        let _ = std::fs::remove_dir_all(dir);
    }
}
