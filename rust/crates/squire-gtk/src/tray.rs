//! The top bar item (StatusNotifierItem via ksni, no GTK): the label "⌨︎ 78%  🖱︎ 80%" through the AppIndicator
//! label extension (GNOME's ubuntu-appindicators shows it), one menu with each device's lines, Settings…, Refresh
//! now and Quit. Menu clicks arrive on ksni's thread and are sent to the GTK thread as a `Command`.

use squire_core::battery::{Battery, DEFAULT_LOW_WARNING};

use crate::core::Model;

/// What a menu click asks the GTK thread to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Open (or raise) the settings window.
    Settings,
    /// Read the batteries now.
    Refresh,
    /// Leave.
    Quit,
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
    /// Folder with squire-gear-symbolic.svg.
    pub icon_dir: String,
    /// Menu clicks go here.
    pub commands: async_channel::Sender<Command>,
}

impl Tray {
    fn battery(&self, id: &str) -> Option<&Battery> {
        self.batteries.iter().find(|b| b.device == id)
    }

    /// "⌨︎ 78%  🖱︎ 80%" (the same as the Python tray's label).
    pub fn label(&self) -> String {
        self.models
            .iter()
            .map(|m| {
                let value = match self.battery(&m.id) {
                    Some(Battery {
                        percent: Some(p),
                        charging,
                        ..
                    }) => {
                        format!("{p}%{}", if *charging { bolt() } else { String::new() })
                    }
                    _ => "–".into(),
                };
                format!("{} {value}", symbol(&m.kind))
            })
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// The widest label: keeps the top bar item's width stable.
    fn guide(&self) -> String {
        self.models
            .iter()
            .map(|m| format!("{} 100%{}", symbol(&m.kind), bolt()))
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// Menu lines of one device: name, bar + percentage, connection + warning level.
    pub fn device_lines(&self, model: &Model) -> Vec<String> {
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
        let connection = match b.connection.as_str() {
            "omni" => "Omni receiver",
            "wired" => "Wired",
            "bluetooth" => "Bluetooth",
            other => other,
        };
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

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "squire-gear-gtk".into()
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
        use ksni::menu::StandardItem;
        let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();
        for model in &self.models {
            for line in self.device_lines(model) {
                items.push(
                    StandardItem {
                        label: line,
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                );
            }
            items.push(ksni::MenuItem::Separator);
        }
        let send = |command: Command| -> Box<dyn Fn(&mut Self) + Send> {
            Box::new(move |t: &mut Self| {
                let _ = t.commands.send_blocking(command);
            })
        };
        items.push(
            StandardItem {
                label: "Settings…".into(),
                activate: send(Command::Settings),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Refresh now".into(),
                activate: send(Command::Refresh),
                ..Default::default()
            }
            .into(),
        );
        items.push(ksni::MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: send(Command::Quit),
                ..Default::default()
            }
            .into(),
        );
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
            icon_dir: String::new(),
            commands: async_channel::unbounded().0,
        }
    }

    /// The label shows both devices in devices.json's order, a dash for one not found.
    #[test]
    fn label_like_the_python_tray() {
        let mut b = crate::core::read(true).batteries;
        let keyboard = b.remove("falchion-rx-lp").expect("demo keyboard");
        let t = tray(vec![keyboard]);
        assert_eq!(t.label(), "\u{2328}\u{fe0e} 78%  \u{1f5b1}\u{fe0e} –");
    }
}
