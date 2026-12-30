//! Device pages without their widgets: one per model, its kind choosing the page type. A page holds what is selected
//! and what is pending; the window owns the frame and runs Apply the same way for every page: each `Work` written and
//! read back, one save with the last saved one, and only if all of them matched. Below: pending edits, what Apply
//! writes, the wording.

pub mod apply;
pub mod board;
pub mod firmware;
pub mod keyboard;
pub mod keyboard_logic;
pub mod mouse;
pub mod mouse_logic;
pub mod pad_logic;
pub mod vib_logic;

use squire_core::battery::Battery;
use squire_core::edit::Edit;
use squire_core::session::WriteResult;
use squire_core::settings::Settings;
use squire_core::tray::connection_label;

use crate::core::Model;

/// One write Apply makes.
#[derive(Debug, Clone)]
pub struct Work {
    /// The page's key of the change (a zone, a setting).
    pub key: String,
    /// The edit the core writes.
    pub edit: Edit,
    /// Saved with the device's save command (per-key colours are not: RAM only).
    pub saved: bool,
}

/// The page of one model.
pub enum Page {
    /// A mouse (pages/mouse.rs).
    Mouse(Box<mouse::MousePage>),
    /// A keyboard (pages/keyboard.rs).
    Keyboard(Box<keyboard::KeyboardPage>),
}

impl Page {
    /// The page for `model`, by its kind. A gamepad (battery level only so far) gets the keyboard's page with no
    /// cards, as a battery-only keyboard does: the windows show it the battery-only status page.
    pub fn new(model: &Model) -> Option<Self> {
        match model.kind.as_str() {
            "mouse" => Some(Self::Mouse(Box::new(mouse::MousePage::new(&model.id)))),
            "keyboard" | "gamepad" => keyboard::KeyboardPage::new(&model.id).map(|p| Self::Keyboard(Box::new(p))),
            _ => None,
        }
    }

    /// Whether the model has settings Squire can show (a keyboard known from another source may have none: its
    /// battery level only).
    pub fn has_settings(&self) -> bool {
        match self {
            Self::Mouse(_) => true,
            Self::Keyboard(p) => !p.caps.zones().is_empty(),
        }
    }

    /// "mouse" / "keyboard" / "controller" in sentences.
    pub fn noun(&self) -> &'static str {
        match self {
            Self::Mouse(_) => "mouse",
            Self::Keyboard(p) => crate::core::sessions()
                .registry()
                .by_id(p.caps.id())
                .map_or("keyboard", |m| m.kind().noun()),
        }
    }

    /// What wakes the device up, as the start of a sentence.
    fn wake(&self) -> &'static str {
        match self.noun() {
            "mouse" => "Move the mouse",
            "controller" => "Press a button on the controller",
            _ => "Press a key",
        }
    }

    /// The banner above the page.
    pub fn banner(&self) -> &'static str {
        match self {
            Self::Mouse(_) => {
                "Lights, DPI, sensor and power settings can be changed. Nothing is sent until you click Apply."
            }
            Self::Keyboard(p) if p.caps.pad_vibration().is_some() => {
                "Lights, sleep, the low-battery warning and vibration can be changed. Nothing is sent until you click \
                 Apply."
            }
            Self::Keyboard(p) if p.caps.pad_lighting().is_some() => {
                "Lights, sleep and the low-battery warning can be changed. Nothing is sent until you click Apply."
            }
            Self::Keyboard(p) if p.caps.lighting().is_none() => {
                "Sleep and the low-battery warning can be changed. Nothing is sent until you click Apply."
            }
            Self::Keyboard(_) => {
                "Lighting, sleep and the low-battery warning can be changed. Nothing is sent until you click Apply."
            }
        }
    }

    /// Title and text of the status page for a read that did not work.
    pub fn status_text(&self, status: &str) -> (String, String) {
        let noun = self.noun();
        let (title, text): (String, String) = match status {
            "asleep" | "no-response" => (
                if status == "asleep" {
                    format!("The {noun} is asleep")
                } else {
                    format!("No answer from the {noun}")
                },
                format!("{}, then read again.", self.wake()),
            ),
            "no-access" => (
                "No access to the receiver".into(),
                "Install the udev rule (see the README), then re-plug the receiver.".into(),
            ),
            "not-found" => (
                format!("{} not found", capitalize(noun)),
                "Plug in the Omni receiver or the USB cable.".into(),
            ),
            other => (format!("Could not read the {noun}"), other.into()),
        };
        (title, text)
    }

    /// The dialog line for a change that did not go through.
    pub fn failure_text(&self, r: &WriteResult) -> String {
        let noun = self.noun();
        let wake = match noun {
            "mouse" => "Move it",
            "controller" => "Press a button",
            _ => "Press a key",
        };
        match r.status.as_str() {
            "asleep" => format!("The {noun} is asleep. {wake} and click Apply again."),
            "ok" => format!("Written to the {noun}'s memory but not saved (lost when it is switched off)."),
            "mismatch" => format!("The {noun} did not take the new value (read back differs). Nothing was saved."),
            "no-response" => format!("The {noun} did not answer. {wake} and click Apply again."),
            other => format!("{other} {}", r.message),
        }
    }

    /// What Apply writes, in order.
    pub fn work(&self, s: &Settings) -> Vec<Work> {
        match (self, s) {
            (Self::Mouse(p), Settings::Mouse(s)) => p.work(s),
            (Self::Keyboard(p), Settings::Keyboard(_)) => p.work(),
            _ => Vec::new(),
        }
    }

    /// The title of a change in the apply bar and the failure dialog.
    pub fn change_title(&self, key: &str) -> String {
        match self {
            Self::Mouse(p) => mouse_logic::change_title(&p.caps, key),
            Self::Keyboard(_) => keyboard_logic::change_title(key),
        }
    }

    /// Take a written and saved change over into the settings read.
    pub fn accept(&mut self, s: &mut Settings, work: &Work) {
        match (self, s) {
            (Self::Mouse(p), Settings::Mouse(s)) => p.accept(s, work),
            (Self::Keyboard(p), Settings::Keyboard(k)) => p.accept(k, work),
            _ => {}
        }
    }

    /// The line above Revert / Apply.
    pub fn apply_status(&self, s: &Settings) -> String {
        match (self, s) {
            (Self::Mouse(p), Settings::Mouse(s)) => mouse_logic::apply_status(&p.caps, s, &p.pending),
            (Self::Keyboard(p), Settings::Keyboard(_)) => keyboard_logic::apply_status(&p.pending, self.noun()),
            _ => String::new(),
        }
    }

    /// Show bytes: every packet Apply sends, then the save.
    pub fn planned(&self, s: &Settings) -> Vec<String> {
        match (self, s) {
            (Self::Mouse(p), Settings::Mouse(s)) => mouse_logic::planned_packets(&p.caps, s, &p.pending),
            (Self::Keyboard(p), Settings::Keyboard(k)) => keyboard_logic::planned_packets(&p.caps, k, &p.pending),
            _ => Vec::new(),
        }
    }

    /// Drop every pending edit.
    pub fn revert(&mut self) {
        match self {
            Self::Mouse(p) => p.pending = Default::default(),
            Self::Keyboard(p) => p.pending = Default::default(),
        }
    }

    /// The toast after a successful Apply of `work`.
    pub fn success_title(&self, work: &[Work]) -> String {
        match self {
            Self::Keyboard(_) => keyboard::KeyboardPage::success_title(work, self.noun()),
            Self::Mouse(_) => format!("Saved to the {}", self.noun()),
        }
    }

    /// `--screenshot … ZONE edit [flags]`: a sample edit, not sent. True when it was made (once: a page with edits
    /// is left alone).
    pub fn demo_edit(&mut self, s: &Settings, zone: &str, flags: &[String]) -> bool {
        match (self, s) {
            (Self::Mouse(p), Settings::Mouse(s)) => p.demo_edit(s, zone),
            (Self::Keyboard(p), Settings::Keyboard(k)) => p.demo_edit(k, flags),
            _ => false,
        }
    }

    /// After a read: what the page derives from the settings (the keyboard's remembered lighting).
    pub fn loaded(&mut self, s: &Settings, demo: bool) {
        if let (Self::Keyboard(p), Settings::Keyboard(k)) = (self, s) {
            p.loaded(k, demo);
        }
    }
}

/// Title and text when no device was found.
pub const NO_DEVICES: (&str, &str) = (
    "No devices found",
    "Squire found no supported device. Plug in the Omni receiver or the USB cable, or connect a device over \
     Bluetooth, then read again.",
);

/// The banner of a device connected over Bluetooth (no vendor HID collection there, so no settings).
pub const BLUETOOTH_BANNER: &str = "Connected over Bluetooth: battery level only, no settings.";

/// The banner above an untested model's page (instead of the page's own), `None` for a tested one.
pub fn untested_banner(model: &Model) -> Option<String> {
    model.is_untested().then(|| {
        format!(
            "Untested: nobody has checked the {} with Squire yet; its settings come from {}. Reading is safe, changing \
             settings is at your own risk.",
            model.name,
            source_name(model.source.as_deref())
        )
    })
}

/// Title and text of the question before Apply sends an untested write to `model`; the answers are "Cancel" and
/// `UNTESTED_ACCEPT`.
pub fn untested_question(model: &Model) -> (String, String) {
    (
        "Write untested settings?".into(),
        format!(
            "Nobody has checked these settings on the {} with Squire yet. Squire reads every change back, but an \
             untested write could leave the {} in a wrong state until you change it back or reset it.\n\nSquire will \
             not ask again for this {}.",
            model.name,
            kind_noun(&model.kind),
            kind_noun(&model.kind)
        ),
    )
}

/// A devices.json kind as a word in sentences ("gamepad" -> "controller").
pub fn kind_noun(kind: &str) -> &str {
    match kind {
        "gamepad" => "controller",
        other => other,
    }
}

/// The button on an untested model's banner that shows its device report.
pub const REPORT_BUTTON: &str = "Report…";

/// Title and text of the device report dialog (the report itself below them).
pub const REPORT_DIALOG: (&str, &str) = (
    "Report this device",
    "Squire filled in what it read and how its writes read back on this computer. \"Open on GitHub\" opens an issue \
     form with it in your browser: check the feature lines, correct what you saw differently, and submit it there. \
     Squire sends nothing itself.",
);

/// The answer that sends untested writes (and accepts them for the model from now on).
pub const UNTESTED_ACCEPT: &str = "Write anyway";

/// A devices.json `source` as people read it.
fn source_name(source: Option<&str>) -> String {
    match source {
        Some("g-helper") => "G-Helper's device data".into(),
        Some("gear-link") => "ASUS Gear Link's web page".into(),
        Some(other) => other.into(),
        None => "another tool".into(),
    }
}

/// Title and text of the status page for a model whose settings Squire does not know (battery level only).
pub fn battery_only_text(model: &Model) -> (String, String) {
    (
        format!("Battery level only for the {}", model.name),
        format!(
            "Squire reads this {}'s battery but knows none of its settings yet. If you know them, or a capture of \
             Armoury Crate has them, please open an issue.",
            kind_noun(&model.kind)
        ),
    )
}

/// Title and text of the status page for a `noun` connected over Bluetooth.
pub fn bluetooth_text(noun: &str) -> (String, String) {
    (
        format!("The {noun} is connected over Bluetooth"),
        format!(
            "Over Bluetooth Squire can only read the battery level. To change settings, connect the {noun} through the \
             Omni receiver or the USB cable, then read again."
        ),
    )
}

/// The line under a device's name in the sidebar.
pub fn sidebar_text(battery: Option<&Battery>) -> String {
    let Some(b) = battery else {
        return "not found".into();
    };
    match b.percent {
        None => match b.status.as_str() {
            "asleep" => "asleep".into(),
            "no-access" => "no access".into(),
            other => other.into(),
        },
        Some(p) => format!(
            "{} · {p} %{}",
            connection_label(&b.connection),
            if b.charging { " · charging" } else { "" }
        ),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(untested: &[&str], source: Option<&str>) -> Model {
        Model {
            id: "keris-ii-ace".into(),
            name: "ROG Keris II Ace".into(),
            kind: "mouse".into(),
            firmware_source: false,
            untested: untested.iter().map(|c| (*c).to_owned()).collect(),
            source: source.map(str::to_owned),
        }
    }

    #[test]
    fn only_an_untested_model_has_the_untested_banner() {
        assert_eq!(untested_banner(&model(&[], None)), None);
        let banner = untested_banner(&model(&["dpi"], Some("g-helper"))).unwrap();
        assert!(banner.starts_with("Untested: nobody has checked the ROG Keris II Ace with Squire yet"));
        assert!(banner.contains("G-Helper's device data") && banner.contains("at your own risk"));
        // untested reads alone (battery only) still say so
        assert!(untested_banner(&model(&[], Some("g-helper"))).is_some());
    }

    /// A keyboard known by its battery only gets a status page instead of an empty stage; the others have settings.
    #[test]
    fn a_battery_only_keyboard_has_no_settings() {
        let models = crate::core::models();
        let page = |id: &str| Page::new(models.iter().find(|m| m.id == id).unwrap()).unwrap();
        assert!(!page("azoth").has_settings());
        assert!(page("falchion-rx-lp").has_settings() && page("harpe-ace-mini").has_settings());
        let azoth = models.iter().find(|m| m.id == "azoth").unwrap();
        let (title, text) = battery_only_text(azoth);
        assert_eq!(title, "Battery level only for the ROG Azoth");
        assert!(text.starts_with("Squire reads this keyboard's battery"));
    }

    /// A gamepad gets the keyboard's page with two cards, Lights (shown first) and Power (sleep and warning,
    /// written together), worded for a controller; every command is confirmed (#101), so no banner.
    #[test]
    fn a_gamepad_has_a_power_page() {
        let models = crate::core::models();
        let pad = models.iter().find(|m| m.id == "raikiri-ii").unwrap();
        let page = Page::new(pad).unwrap();
        assert!(page.has_settings());
        assert_eq!(page.noun(), "controller");
        assert_eq!(untested_banner(pad), None);
        assert!(page
            .banner()
            .starts_with("Lights, sleep, the low-battery warning and vibration can be changed."));
        let Page::Keyboard(p) = &page else {
            panic!("a keyboard-shaped page")
        };
        assert_eq!(p.caps.zones(), ["pad_light", "kb_power", "pad_vibration"]);
        assert_eq!(p.selected, "pad_light");
        assert_eq!(
            page.status_text("asleep"),
            (
                "The controller is asleep".to_owned(),
                "Press a button on the controller, then read again.".to_owned()
            )
        );
        assert!(untested_question(pad)
            .1
            .contains("leave the controller in a wrong state"));
    }

    #[test]
    fn the_question_names_the_model_and_says_it_is_asked_once() {
        let (title, text) = untested_question(&model(&["dpi"], Some("g-helper")));
        assert_eq!(title, "Write untested settings?");
        assert!(text.contains("on the ROG Keris II Ace") && text.contains("leave the mouse in a wrong state"));
        assert!(text.ends_with("Squire will not ask again for this mouse."));
    }

    #[test]
    fn tested_models_need_no_acceptance() {
        let work = vec![Work {
            key: "logo".into(),
            edit: squire_core::edit::Edit::Polling { hz: 1000 },
            saved: true,
        }];
        assert!(!apply::needs_acceptance("keris-ii-origin", &work, false));
        assert!(!apply::needs_acceptance("keris-ii-origin", &work, true));
    }
}
