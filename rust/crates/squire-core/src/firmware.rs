//! Firmware update check, without the request itself: the Gear Link manifest URL and answer, version comparison,
//! and what the check shows and notifies. Read-only towards the devices; it never downloads or applies firmware.
//!
//! Gear Link (ASUS's browser tool for ROG peripherals) answers
//! `/api/v1/firmware-update-tools/manifests?pids[]=<cable pid, decimal>&os=Windows` with the newest update tool of
//! each device: the device firmware it carries and, for a device that ships with a receiver, the receiver's. Parts
//! are compared as numbers, like Gear Link does. The request carries the pid and nothing else.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::registry::{Device, FirmwareSource, Registry};
use crate::settings::Settings;

/// The manifest endpoint.
pub const GEARLINK: &str = "https://gearlink.asus.com/api/v1/firmware-update-tools/manifests";
/// Seconds between daily checks.
pub const CHECK_INTERVAL_S: f64 = 24.0 * 3600.0;
/// Seconds before a failed check (no network, device asleep) is tried again.
pub const RETRY_INTERVAL_S: f64 = 3600.0;
/// Shown with every notice: Squire only reports, ASUS's tools apply the update.
pub const HOW_TO_UPDATE: &str = "Update with Armoury Crate or ASUS Gear Link (Windows).";

/// What ASUS publishes for one device (a Gear Link manifest entry).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    /// deviceFWVersion.
    pub device: Option<String>,
    /// dongleFWVersion: the receiver the device ships with.
    pub receiver: Option<String>,
    /// toolVersion.
    pub tool: Option<String>,
    /// The zip's file name.
    pub tool_name: Option<String>,
    /// lastModified (HTTP date).
    pub published: Option<String>,
}

/// One device or receiver: installed against published version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Model id, or the receiver id.
    pub device: String,
    /// Display name.
    pub name: String,
    /// As read from the device; `None`: not read (asleep).
    pub installed: Option<String>,
    /// The newest ASUS publishes; `None`: nothing published.
    pub published: Option<String>,
    /// Published is newer than installed.
    pub update: bool,
    /// Why a value is missing, or a remark.
    pub note: String,
    /// Model id whose update tool carries this receiver's firmware.
    pub receiver_of: Option<String>,
}

/// `01.00.10` / `v1.00.10` -> [1, 0, 10]; `None` for anything else.
pub fn version_parts(version: &str) -> Option<Vec<u64>> {
    let parts: Vec<&str> = version.trim().trim_start_matches(['v', 'V']).split('.').collect();
    parts
        .iter()
        .map(|p| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect()
}

/// True only if both are versions and `published` is higher, part by part as numbers (missing parts are 0).
pub fn is_newer(published: Option<&str>, installed: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (published.filter(|s| !s.is_empty()), installed.filter(|s| !s.is_empty())) else {
        return false;
    };
    let (Some(mut a), Some(mut b)) = (version_parts(a), version_parts(b)) else {
        return false;
    };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// A version as the devices report it, two digits per part (Gear Link's `1.00.10` -> `01.00.10`), so installed
/// and published line up. Anything else is shown as it is; nothing as `missing`.
pub fn shown(version: Option<&str>, missing: &str) -> String {
    match version.filter(|v| !v.is_empty()) {
        None => missing.to_owned(),
        Some(v) => version_parts(v).map_or_else(
            || v.to_owned(),
            |parts| parts.iter().map(|p| format!("{p:02}")).collect::<Vec<_>>().join("."),
        ),
    }
}

/// The manifest URL for cable pids, sent as decimal numbers (`pids[]` encoded: Gear Link refuses it literal).
pub fn gearlink_url(pids: &[u16]) -> String {
    let mut query: Vec<String> = pids.iter().map(|p| format!("pids%5B%5D={p}")).collect();
    query.push("os=Windows".into());
    format!("{GEARLINK}?{}", query.join("&"))
}

/// Gear Link's answer -> {cable pid as 4 hex digits: Published}. Entries without a numeric pid are skipped.
pub fn parse_gearlink(body: &Value) -> Result<BTreeMap<String, Published>, String> {
    let entries = body
        .as_array()
        .ok_or("Gear Link answered something other than a list")?;
    let mut found = BTreeMap::new();
    for entry in entries {
        let Some(entry) = entry.as_object() else { continue };
        let pid = match entry.get("pid") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = pid.parse::<u64>() else { continue };
        let text = |key: &str| {
            entry
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        found.insert(
            format!("{pid:04x}"),
            Published {
                device: text("deviceFWVersion"),
                receiver: text("dongleFWVersion"),
                tool: text("toolVersion"),
                tool_name: text("filename"),
                published: text("lastModified"),
            },
        );
    }
    Ok(found)
}

/// The cable pids to ask Gear Link about, sorted, once each.
pub fn gearlink_pids(registry: &Registry) -> Vec<u16> {
    let mut pids: Vec<u16> = registry
        .devices()
        .iter()
        .filter_map(Device::firmware_updates)
        .filter(|f| matches!(f.source(), FirmwareSource::Gearlink))
        .map(|f| f.pid())
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// The firmware a device reported: its own and its receiver's (`None`: not read).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    /// The device's own firmware.
    pub firmware: Option<String>,
    /// The receiver's, read through it.
    pub receiver_firmware: Option<String>,
}

impl From<&Settings> for Installed {
    fn from(settings: &Settings) -> Self {
        let (firmware, receiver_firmware) = match settings {
            Settings::Mouse(s) => (&s.firmware, &s.receiver_firmware),
            Settings::Keyboard(s) => (&s.firmware, &s.receiver_firmware),
        };
        Installed {
            firmware: firmware.clone(),
            receiver_firmware: receiver_firmware.clone(),
        }
    }
}

/// One check: the installed versions of every model with a source (`read_installed(model id)`, the settings reads,
/// read-only), then one request for the Gear Link pids (`fetch`: its answer as JSON). A failed request is an error.
pub fn check(
    registry: &Registry,
    read_installed: &mut dyn FnMut(&str) -> Installed,
    fetch: &dyn Fn(&[u16]) -> Result<Value, String>,
) -> Result<Vec<Check>, String> {
    let installed: BTreeMap<String, Installed> = registry
        .devices()
        .iter()
        .filter(|d| d.firmware_updates().is_some())
        .map(|d| (d.id().to_owned(), read_installed(d.id())))
        .collect();
    let published = parse_gearlink(&fetch(&gearlink_pids(registry))?)?;
    Ok(compare(registry, &installed, &published))
}

/// The daily check is on in firmware.json's data (off by default: it is a web request).
pub fn daily(state: &Map<String, Value>) -> bool {
    state.get("daily") == Some(&Value::Bool(true))
}

/// Record one check in firmware.json's data `state` (`checks`: `None` when it failed): the attempt always, the
/// result only when it read an installed version (else the next try waits an hour, not a day). Returns the updates
/// to notify: once per device and published version, marked in `notified`. The caller writes the file back.
pub fn record(state: &mut Map<String, Value>, now: f64, checks: Option<&[Check]>) -> Vec<Check> {
    state.insert("attempted".into(), json!(now));
    let Some(checks) = checks else {
        return Vec::new();
    };
    if succeeded(checks) {
        state.insert("checked".into(), json!(now));
        state.insert("checks".into(), json!(checks));
    }
    let mut notified: BTreeMap<String, Option<String>> = state
        .get("notified")
        .and_then(|n| serde_json::from_value(n.clone()).ok())
        .unwrap_or_default();
    let fresh: Vec<Check> = new_notices(checks, &mut notified).into_iter().cloned().collect();
    state.insert("notified".into(), json!(notified));
    fresh
}

/// The checks for every model with a source, in devices.json's order: the device, then its receiver.
pub fn compare(
    registry: &Registry,
    installed: &BTreeMap<String, Installed>,
    published: &BTreeMap<String, Published>,
) -> Vec<Check> {
    let mut checks = Vec::new();
    for d in registry.devices() {
        let Some(source) = d.firmware_updates() else { continue };
        let p = published.get(&format!("{:04x}", source.pid()));
        let s = installed.get(d.id());
        let mine = s.and_then(|s| s.firmware.clone());
        let theirs_published = p.and_then(|p| p.device.clone());
        let mut check = Check {
            device: d.id().to_owned(),
            name: d.name().to_owned(),
            update: is_newer(theirs_published.as_deref(), mine.as_deref()),
            installed: mine.clone(),
            published: theirs_published,
            note: String::new(),
            receiver_of: None,
        };
        if p.is_none() {
            check.note = "nothing published".into();
        } else if mine.is_none() {
            check.note = "installed version not read (asleep or not connected?)".into();
        }
        checks.push(check);
        let (Some(receiver), Some(p)) = (source.receiver(), p) else {
            continue;
        };
        let Some(published_receiver) = p.receiver.clone() else {
            continue;
        };
        let theirs = s.and_then(|s| s.receiver_firmware.clone());
        let update = is_newer(Some(&published_receiver), theirs.as_deref());
        let note = if theirs.is_none() {
            "receiver version not read (the device is not on it?)"
        } else if !update && is_newer(theirs.as_deref(), Some(&published_receiver)) {
            "newer than this tool's (updated elsewhere)"
        } else {
            ""
        };
        checks.push(Check {
            device: receiver.to_owned(),
            name: registry.receiver(receiver).map_or(receiver, |r| r.name()).to_owned(),
            installed: theirs,
            published: Some(published_receiver),
            update,
            note: note.into(),
            receiver_of: Some(d.id().to_owned()),
        });
    }
    checks
}

/// What a row's icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Up to date.
    Ok,
    /// Newer than published (updated elsewhere).
    Newer,
    /// Update available.
    Update,
    /// Not read, or nothing published.
    Unknown,
}

/// (kind, short text) of one check.
pub fn status(c: &Check) -> (Status, &'static str) {
    if c.update {
        (Status::Update, "Update available")
    } else if c.installed.as_deref().is_none_or(str::is_empty) {
        (Status::Unknown, "Not read (asleep?)")
    } else if c.published.as_deref().is_none_or(str::is_empty) {
        (Status::Unknown, "Nothing published")
    } else if is_newer(c.installed.as_deref(), c.published.as_deref()) {
        (Status::Newer, "Newer than published")
    } else {
        (Status::Ok, "Up to date")
    }
}

/// The daily check is due: the last success is a day old and the last attempt at least an hour (seconds).
pub fn is_due(checked: Option<f64>, attempted: Option<f64>, now: f64) -> bool {
    checked.is_none_or(|t| now - t >= CHECK_INTERVAL_S) && attempted.is_none_or(|t| now - t >= RETRY_INTERVAL_S)
}

/// A check counts (and waits a day) only if an installed version was read: an asleep mouse retries.
pub fn succeeded(checks: &[Check]) -> bool {
    checks
        .iter()
        .any(|c| c.receiver_of.is_none() && c.installed.as_deref().is_some_and(|v| !v.is_empty()))
}

/// Updates not notified yet: once per device and published version. `notified` (device -> published version)
/// is updated.
pub fn new_notices<'a>(checks: &'a [Check], notified: &mut BTreeMap<String, Option<String>>) -> Vec<&'a Check> {
    let mut fresh = Vec::new();
    for c in checks {
        if c.update && notified.get(&c.device) != Some(&c.published) {
            notified.insert(c.device.clone(), c.published.clone());
            fresh.push(c);
        }
    }
    fresh
}

/// Notification title and body for one available update.
pub fn notice(c: &Check) -> (String, String) {
    (
        format!("{}: firmware {} available", c.name, shown(c.published.as_deref(), "?")),
        format!("Installed: {}. {HOW_TO_UPDATE}", shown(c.installed.as_deref(), "?")),
    )
}
