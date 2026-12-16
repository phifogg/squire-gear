//! Desktop notifications over D-Bus (org.freedesktop.Notifications), with notify-send as the fallback. A notice
//! with a key replaces the one shown before under that key instead of stacking (one per device).

use std::cell::RefCell;
use std::collections::HashMap;

use gtk::prelude::*;
use gtk::{gio, glib};

/// The desktop entry notifications name (GNOME shows its icon and groups them by it).
pub const DESKTOP_ENTRY: &str = "io.github.phifogg.Squire";

/// The session bus's notification service.
pub struct Notifier {
    bus: Option<gio::DBusConnection>,
    /// Key -> the id of the notice shown under it.
    ids: RefCell<HashMap<String, u32>>,
}

impl Notifier {
    /// Connect to the session bus (no bus: every notice goes to notify-send).
    pub fn new() -> Self {
        Self {
            bus: gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok(),
            ids: RefCell::default(),
        }
    }

    fn call(&self, method: &str, args: Option<&glib::Variant>, reply: &str) -> Result<glib::Variant, String> {
        let bus = self.bus.as_ref().ok_or("no session bus")?;
        bus.call_sync(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            method,
            args,
            glib::VariantTy::new(reply).ok(),
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .map_err(|e| e.message().to_owned())
    }

    /// Show a notice; `key` (non-empty) replaces the last one shown under it.
    pub fn post(&self, title: &str, body: &str, key: &str) {
        let replaces = self.ids.borrow().get(key).copied().unwrap_or(0);
        let hints: HashMap<String, glib::Variant> = HashMap::from([
            ("desktop-entry".to_owned(), DESKTOP_ENTRY.to_variant()),
            ("urgency".to_owned(), 1u8.to_variant()),
        ]);
        let args = (
            "Squire",
            replaces,
            "squire-gear",
            title,
            body,
            Vec::<String>::new(),
            hints,
            -1i32,
        )
            .to_variant();
        match self.call("Notify", Some(&args), "(u)") {
            Ok(reply) => {
                if let (false, Some((id,))) = (key.is_empty(), reply.get::<(u32,)>()) {
                    self.ids.borrow_mut().insert(key.to_owned(), id);
                }
            }
            Err(_) => squire_io::notify::send_notification(title, body),
        }
    }

    /// The service's name and version, for the tray's Debug menu.
    pub fn status(&self) -> String {
        if self.bus.is_none() {
            return "no notification service".into();
        }
        match self.call("GetServerInformation", None, "(ssss)") {
            Ok(reply) => reply
                .get::<(String, String, String, String)>()
                .map_or("unknown".into(), |(name, _, version, _)| format!("{name} {version}")),
            Err(e) => format!("unavailable ({e})"),
        }
    }
}
