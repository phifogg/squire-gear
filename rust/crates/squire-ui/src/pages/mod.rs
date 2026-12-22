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
    /// The page for `model`, by its kind.
    pub fn new(model: &Model) -> Option<Self> {
        match model.kind.as_str() {
            "mouse" => Some(Self::Mouse(Box::new(mouse::MousePage::new(&model.id)))),
            "keyboard" => keyboard::KeyboardPage::new(&model.id).map(|p| Self::Keyboard(Box::new(p))),
            _ => None,
        }
    }

    /// "mouse" / "keyboard" in sentences.
    pub fn noun(&self) -> &'static str {
        match self {
            Self::Mouse(_) => "mouse",
            Self::Keyboard(_) => "keyboard",
        }
    }

    /// The banner above the page.
    pub fn banner(&self) -> &'static str {
        match self {
            Self::Mouse(_) => {
                "Lights, DPI, sensor and power settings can be changed. Nothing is sent until you click Apply."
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
                format!(
                    "{}, then read again.",
                    if noun == "mouse" {
                        "Move the mouse"
                    } else {
                        "Press a key"
                    }
                ),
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
        let wake = if noun == "mouse" { "Move it" } else { "Press a key" };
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
            Self::Keyboard(_) => keyboard_logic::change_title(key).into(),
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
            (Self::Keyboard(p), Settings::Keyboard(_)) => keyboard_logic::apply_status(&p.pending),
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
            Self::Keyboard(_) => keyboard::KeyboardPage::success_title(work),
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
