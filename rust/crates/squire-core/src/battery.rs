//! A battery reading as every reader reports it (receiver, cable, Bluetooth), and the low-battery notice rule.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The level used when a device does not report a plausible warning level of its own.
pub const DEFAULT_LOW_WARNING: u8 = 20;

/// One device's battery as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    /// Model id from devices.json: the identity.
    pub device: String,
    /// Display name.
    pub name: String,
    /// omni | wired | bluetooth (level only: no charging flag, no warning level).
    pub connection: String,
    /// Level in %; `None` = not reachable.
    pub percent: Option<u8>,
    /// Charging.
    pub charging: bool,
    /// ok | asleep | no-response | no-access | error.
    pub status: String,
    /// The low-battery warning level the device is set to, in %.
    pub low_warning: Option<u8>,
    /// What the reading came from, for --debug.
    pub raw: String,
    /// keyboard | mouse: icons and wording only.
    pub kind: String,
}

/// A notice to show: battery low.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Model id.
    pub device: String,
    /// Notification title.
    pub title: String,
    /// Notification body.
    pub body: String,
}

/// Which devices were told about a low battery (the notified.json file: model id -> true).
pub type Notified = BTreeMap<String, bool>;

/// Notify once per device when the battery falls to the device's own warning level (`DEFAULT_LOW_WARNING` when it
/// reports none; 0 = the device is set to never warn). The flag resets when the device charges or recovers above
/// the level; a device without a level (asleep) keeps its flag. Returns the notices to show; `state` is updated.
pub fn check_low_battery(results: &[Battery], state: &mut Notified) -> Vec<Notice> {
    let mut notices = Vec::new();
    for b in results {
        let Some(percent) = b.percent else { continue };
        let level = b.low_warning.unwrap_or(DEFAULT_LOW_WARNING);
        if level == 0 || b.charging || percent > level {
            state.remove(&b.device);
        } else if !state.get(&b.device).copied().unwrap_or(false) {
            notices.push(Notice {
                device: b.device.clone(),
                title: format!("{}: battery low", b.name),
                body: format!("{percent}% left (device warning level {level}%)"),
            });
            state.insert(b.device.clone(), true);
        }
    }
    notices
}
