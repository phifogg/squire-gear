//! Swift bindings for the Mac app, generated with uniffi.
//!
//! The Swift side (`squire_ffi.swift` plus a C header and module map) is generated from this crate by
//! `rust/scripts/build-macos-lib.sh`; nothing here is written by hand on the Swift side.
//!
//! [`Core`] is the app's handle on the Rust core. Calls that talk to a device block (HID reads wait for replies),
//! so the app makes them from a background queue; the object is `Send + Sync` and holds no open device between
//! calls. Settings, a model's options and the model list cross as JSON text with the field names of
//! `--settings --json` (the same text the Linux window reads, see [`squire_core::api`]); everything else
//! as records.

use std::collections::HashMap;
use std::sync::Arc;

use squire_core::api;
use squire_core::battery::{check_low_battery, Battery, Notified};
use squire_core::hex;
use squire_core::registry::{Connection, Registry};
use squire_core::session::{best_reading, Sessions};
use squire_core::transport::Transport;
use squire_core::{bluez, lighting_memory, presets};

mod firmware;
mod writes;

pub use firmware::{FirmwareCheck, FirmwareStatus};
pub use writes::{Edit, LightingEdit, WriteOutcome};

uniffi::setup_scaffolding!();

/// The product version this library was built from, e.g. `0.7.0-alpha`.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Why a call into the core failed.
#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum CoreError {
    /// The core could not do what was asked, or refused the value; `message` says why.
    Failed { message: String },
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CoreError::Failed { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<api::Error> for CoreError {
    fn from(e: api::Error) -> Self {
        match e {
            api::Error::Refused(message) | api::Error::Failed(message) => CoreError::Failed { message },
        }
    }
}

fn failed(message: impl ToString) -> CoreError {
    CoreError::Failed {
        message: message.to_string(),
    }
}

/// A low-battery notice to show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LowBatteryNotice {
    /// Model id.
    pub device: String,
    pub title: String,
    pub body: String,
}

/// The notices of one poll and the devices notified from now on.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LowBatteryCheck {
    pub notices: Vec<LowBatteryNotice>,
    /// Model ids, sorted.
    pub notified: Vec<String>,
}

/// The warning level of a device that does not report its own, in percent.
#[uniffi::export]
pub fn default_low_warning() -> u8 {
    squire_core::battery::DEFAULT_LOW_WARNING
}

/// Notify once per device when its battery falls to the device's own warning level; `notified` holds the devices
/// already told (kept by the app between polls). The flag resets when a device charges or recovers above its level;
/// a device without a value (asleep) keeps it.
#[uniffi::export]
pub fn low_battery(batteries: Vec<BatteryReading>, notified: Vec<String>) -> LowBatteryCheck {
    let batteries: Vec<Battery> = batteries.into_iter().map(Battery::from).collect();
    let mut state: Notified = notified.into_iter().map(|d| (d, true)).collect();
    let notices = check_low_battery(&batteries, &mut state)
        .into_iter()
        .map(|n| LowBatteryNotice {
            device: n.device,
            title: n.title,
            body: n.body,
        })
        .collect();
    LowBatteryCheck {
        notices,
        notified: state.into_iter().filter(|(_, told)| *told).map(|(d, _)| d).collect(),
    }
}

/// One device's battery as read, the Swift side of [`Battery`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BatteryReading {
    /// Model id: the identity.
    pub device: String,
    pub name: String,
    /// keyboard | mouse: icons and wording only.
    pub kind: String,
    /// omni | wired | bluetooth.
    pub connection: String,
    /// Level in %; `None` = not reachable.
    pub percent: Option<u8>,
    pub charging: bool,
    /// ok | asleep | no-response | no-access | error.
    pub status: String,
    /// The low-battery warning level the device is set to, in %.
    pub low_warning: Option<u8>,
    /// What the reading came from.
    pub raw: String,
}

impl From<Battery> for BatteryReading {
    fn from(b: Battery) -> Self {
        BatteryReading {
            device: b.device,
            name: b.name,
            kind: b.kind,
            connection: b.connection,
            percent: b.percent,
            charging: b.charging,
            status: b.status,
            low_warning: b.low_warning,
            raw: b.raw,
        }
    }
}

impl From<BatteryReading> for Battery {
    fn from(r: BatteryReading) -> Self {
        Battery {
            device: r.device,
            name: r.name,
            kind: r.kind,
            connection: r.connection,
            percent: r.percent,
            charging: r.charging,
            status: r.status,
            low_warning: r.low_warning,
            raw: r.raw,
        }
    }
}

/// One captured reply for [`Core::parse_settings`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CapturedReply {
    /// The devices.json read name, or `battery`.
    pub read: String,
    /// The reply as hex, from the echoed command on.
    pub payload: String,
}

/// One stop of a gradient.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GradientStop {
    /// Position in %.
    pub position: u8,
    /// `rrggbb`.
    pub color: String,
}

/// A named set of per-key colours.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeyPreset {
    pub name: String,
    /// Key id -> `#rrggbb`.
    pub keys: HashMap<u8, String>,
    /// One of the presets that come with Squire (cannot be saved over or deleted).
    pub builtin: bool,
}

/// The device report of one model ("Report…"): the text the user checks and the link to the prefilled issue.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceReport {
    /// The report and its feature lines, as the dialog shows them.
    pub text: String,
    /// The GitHub issue form with the report filled in; the browser opens it, Squire sends nothing.
    pub url: String,
}

/// A model reachable over Bluetooth: how macOS lists it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BluetoothModel {
    /// Model id.
    pub device: String,
    /// The Bluetooth product id.
    pub pid: u16,
    /// A part of the name the device advertises, upper case.
    pub gatt_name: String,
}

/// The Rust core with the bundled device models.
#[derive(uniffi::Object)]
pub struct Core {
    sessions: Sessions,
}

#[uniffi::export]
impl Core {
    /// The core for the device models built into the library.
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, CoreError> {
        let registry = Registry::bundled().map_err(failed)?;
        let sessions = Sessions::new(registry)
            .map_err(failed)?
            .with_write_note(squire_io::state::write_note());
        // the models whose untested writes the user accepted in an earlier run
        squire_io::state::load_accepted(&sessions);
        Ok(Arc::new(Core { sessions }))
    }

    /// The model ids, in the order readings are returned.
    pub fn device_ids(&self) -> Vec<String> {
        self.sessions
            .registry()
            .devices()
            .iter()
            .map(|d| d.id().to_owned())
            .collect()
    }

    /// The device models as JSON: `[{id, name, kind, capabilities, firmware_source, untested}, ...]` in model order
    /// (`untested`: the capabilities whose writes nobody checked on the model with Squire).
    pub fn devices(&self) -> Result<String, CoreError> {
        Ok(api::devices_with(&self.sessions)?)
    }

    /// The choices the settings window offers for each capability of `device`, as JSON keyed by capability.
    pub fn options(&self, device: String) -> Result<String, CoreError> {
        Ok(api::options_with(&self.sessions, &device)?)
    }

    // --- batteries -----------------------------------------------------------------------------------------------

    /// The battery of every device found over HID (receiver, then cable), in model order; a device not found has
    /// no entry. Takes the device lock and blocks for the length of the reads.
    pub fn read_batteries(&self) -> Result<Vec<BatteryReading>, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.read_batteries_with(transport.as_ref())
    }

    /// The best reading per device: HID when it has a value, else Bluetooth's (read by the app), else HID's status.
    pub fn merge_bluetooth(&self, hid: Vec<BatteryReading>, bluetooth: Vec<BatteryReading>) -> Vec<BatteryReading> {
        let hid: Vec<Battery> = hid.into_iter().map(Battery::from).collect();
        let bluetooth: Vec<Battery> = bluetooth.into_iter().map(Battery::from).collect();
        best_reading(&hid, &bluetooth, &self.device_ids())
            .into_iter()
            .map(BatteryReading::from)
            .collect()
    }

    /// The models the menu bar shows for these readings, in model order: those found, asleep included (none found =
    /// none), as the Linux and Windows trays (`squire_core::tray::shown`).
    pub fn shown_models(&self, batteries: Vec<BatteryReading>) -> Vec<String> {
        let batteries: Vec<Battery> = batteries.into_iter().map(Battery::from).collect();
        let devices = self.sessions.registry().devices();
        let models: Vec<(&str, &str)> = devices.iter().map(|d| (d.id(), d.kind().as_str())).collect();
        squire_core::tray::shown(&models, &batteries)
            .into_iter()
            .map(|i| models[i].0.to_owned())
            .collect()
    }

    /// The battery a captured reply shows (`--demo`): `reply` as hex, with the report ID on the receiver route.
    pub fn parse_battery(
        &self,
        device: String,
        connection: String,
        reply: String,
    ) -> Result<BatteryReading, CoreError> {
        let connection = connection_of(&connection)?;
        let reply = hex::parse(&reply).ok_or_else(|| failed(format!("not hex: {reply}")))?;
        let battery = self
            .sessions
            .battery_from_reply(&device, connection, &reply)
            .map_err(|r| failed(r.0))?;
        Ok(battery.into())
    }

    /// The vendor id every model shares (the one macOS lists Bluetooth devices under).
    pub fn vendor_id(&self) -> u16 {
        self.sessions.registry().vendor_id()
    }

    /// The models reachable over Bluetooth, in model order.
    pub fn bluetooth_models(&self) -> Vec<BluetoothModel> {
        self.sessions
            .registry()
            .devices()
            .iter()
            .filter_map(|d| {
                let route = d.route(Connection::Bluetooth)?;
                Some(BluetoothModel {
                    device: d.id().to_owned(),
                    pid: route.pid,
                    gatt_name: route.gatt_name.clone().unwrap_or_default().to_uppercase(),
                })
            })
            .collect()
    }

    /// The battery a GATT Battery Level value (read by the app) shows for `device`; `None` for a model without a
    /// Bluetooth route.
    pub fn gatt_battery(&self, device: String, level: Vec<u8>) -> Option<BatteryReading> {
        bluez::gatt_battery(self.sessions.registry(), &device, &level).map(BatteryReading::from)
    }

    // --- settings ------------------------------------------------------------------------------------------------

    /// Every confirmed read of model `device` (active profile only), parsed, as JSON. Takes the device lock and
    /// blocks for the length of the reads; a device not found or asleep comes back with that status, not as an
    /// error.
    pub fn read_settings(&self, device: String) -> Result<String, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        Ok(api::read_settings_with(&self.sessions, transport.as_ref(), &device)?)
    }

    /// Settings of `device` filled from captured replies the way a read fills them, without a device (`--demo`).
    pub fn parse_settings(
        &self,
        device: String,
        connection: String,
        replies: Vec<CapturedReply>,
    ) -> Result<String, CoreError> {
        let replies: Vec<(String, String)> = replies.into_iter().map(|r| (r.read, r.payload)).collect();
        let replies = serde_json::to_string(&replies).map_err(failed)?;
        Ok(api::parse_settings_with(
            &self.sessions,
            &device,
            &connection,
            &replies,
        )?)
    }

    /// What the settings window shows without a device (`--demo`), from protocol.json's text: JSON
    /// `{"batteries": [...], "settings": {model id: settings}}`.
    pub fn demo(&self, protocol: String) -> Result<String, CoreError> {
        let protocol: serde_json::Value = serde_json::from_str(&protocol).map_err(failed)?;
        Ok(api::demo_with(&self.sessions, &protocol)?)
    }

    /// Write `edit` to `device` the verified way: awake check, the reads it depends on, the write (each chunk echoed
    /// or acknowledged before the next), read back, and with `save` the save, only if the read-back matched. Takes
    /// the device lock and blocks. A device asleep or a mismatch is a status; an error only for an edit refused
    /// before anything is sent.
    pub fn write(&self, device: String, edit: Edit, save: bool) -> Result<WriteOutcome, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.write_with(transport.as_ref(), &device, &edit, save)
    }

    /// Whether Apply of `edit` (and the save, if `save`) on `device` would send an untested write the user has not
    /// accepted: the window asks first, then calls `accept_untested`.
    pub fn needs_acceptance(&self, device: String, edit: Edit, save: bool) -> Result<bool, CoreError> {
        let edit = writes::edit_json(&edit)?;
        Ok(api::needs_acceptance_with(&self.sessions, &device, &edit, save)?)
    }

    /// The user accepted untested writes for `device`: from now on, and in later runs (the state folder's
    /// untested.json).
    pub fn accept_untested(&self, device: String) -> Result<(), CoreError> {
        api::caps_of(&self.sessions, &device)?;
        squire_io::state::remember_accepted(&self.sessions, &device).map_err(failed)
    }

    /// The device report of `device`: what the window read (`settings`, JSON; `None` before a read) and the write
    /// log of the state folder, with the app's `version`.
    pub fn report(&self, device: String, settings: Option<String>, version: String) -> Result<DeviceReport, CoreError> {
        let log = squire_io::state::read_state_file(squire_io::state::DEVICE_REPORT);
        let (text, url) = api::report_with(
            &self.sessions,
            &device,
            settings.as_deref(),
            &version,
            std::env::consts::OS,
            log.as_deref(),
        )?;
        Ok(DeviceReport { text, url })
    }

    /// The packets `edit` sends to `device` (hex, without report ID) when the device holds `settings` (JSON, as
    /// read): an edit built on a value read first (surface, lift-off, DPI stages) is built on them, as Apply builds
    /// it on the read it makes just before. Without `settings` such an edit gives `None`, every other one its
    /// packets. An error for a value the model refuses.
    pub fn planned(
        &self,
        device: String,
        edit: Edit,
        settings: Option<String>,
    ) -> Result<Option<Vec<String>>, CoreError> {
        let edit = writes::edit_json(&edit)?;
        Ok(api::planned_with(&self.sessions, &device, &edit, settings.as_deref())?)
    }

    /// `command` (hex) as it goes out to `device` over `connection` (omni | wired), through the allowlist gate like
    /// every packet sent: Show bytes.
    pub fn packet(&self, device: String, connection: String, command: String) -> Result<String, CoreError> {
        Ok(api::packet_with(&self.sessions, &device, &connection, &command)?)
    }

    // --- keyboard lighting and per-key colours --------------------------------------------------------------------

    /// A lighting value checked and normalised the way it is written: missing options take the effect's defaults,
    /// colours become lower case `#rrggbb`, a field the effect does not use `None`. An error if it would be refused.
    pub fn lighting_value(&self, device: String, value: LightingEdit) -> Result<LightingEdit, CoreError> {
        let json = writes::lighting_json(&value)?;
        writes::lighting_from_json(&api::lighting_value_with(&self.sessions, &device, &json)?)
    }

    /// The stops of a gradient preset or of a custom `POS:RRGGBB,...` gradient.
    pub fn gradient_stops(&self, device: String, gradient: Option<String>) -> Result<Vec<GradientStop>, CoreError> {
        let stops = api::lighting_of(&self.sessions, &device)?
            .gradient_stops(gradient.as_deref())
            .map_err(|r| failed(r.0))?;
        Ok(stops
            .into_iter()
            .map(|(position, color)| GradientStop { position, color })
            .collect())
    }

    /// The lighting Squire last saved to `profile` if the keyboard still runs `effect` (read from the state folder's
    /// file); `None` if there is none or it is stale.
    pub fn remembered_lighting(
        &self,
        device: String,
        profile: Option<i64>,
        effect: Option<String>,
    ) -> Result<Option<LightingEdit>, CoreError> {
        use squire_io::state::{read_state_file, KEYBOARD_LIGHTING};
        let file = read_state_file(KEYBOARD_LIGHTING);
        let lighting = api::lighting_of(&self.sessions, &device)?;
        lighting_memory::remembered(file.as_deref(), profile, effect.as_deref(), lighting)
            .map(|v| writes::lighting_from_json(&serde_json::to_string(&v).map_err(failed)?))
            .transpose()
    }

    /// Remember `value` (normalised first) as what `profile` was saved with, in the state folder.
    pub fn remember_lighting(&self, device: String, profile: i64, value: LightingEdit) -> Result<(), CoreError> {
        use squire_io::state::{read_state_file, write_state_file, KEYBOARD_LIGHTING};
        let json = api::lighting_value_with(&self.sessions, &device, &writes::lighting_json(&value)?)?;
        let value = serde_json::from_str(&json).map_err(failed)?;
        let text = lighting_memory::remember(read_state_file(KEYBOARD_LIGHTING).as_deref(), profile, &value);
        write_state_file(KEYBOARD_LIGHTING, &text).map_err(failed)
    }

    /// The key presets for the layout (`iso`; `None` = unknown): the saved ones by name, then the built-in ones.
    pub fn key_presets(&self, device: String, iso: Option<bool>) -> Result<Vec<KeyPreset>, CoreError> {
        use squire_io::state::{read_state_file, KEY_PRESETS};
        let per_key = api::per_key_of(&self.sessions, &device)?;
        let builtin = presets::builtin_key_presets(per_key, iso);
        let file = read_state_file(KEY_PRESETS);
        let mut saved: Vec<KeyPreset> = presets::key_presets(file.as_deref(), per_key)
            .into_iter()
            .filter(|(name, _)| !builtin.iter().any(|(b, _)| b == name))
            .map(|(name, keys)| KeyPreset {
                name,
                keys: keys.into_iter().collect(),
                builtin: false,
            })
            .collect();
        saved.sort_by_key(|p| p.name.to_lowercase());
        saved.extend(builtin.into_iter().map(|(name, keys)| KeyPreset {
            name,
            keys: keys.into_iter().collect(),
            builtin: true,
        }));
        Ok(saved)
    }

    /// Save `keys` as preset `name` in the state folder; an error for a missing or built-in name or a key the
    /// layout does not have.
    pub fn save_key_preset(&self, device: String, name: String, keys: HashMap<u8, String>) -> Result<(), CoreError> {
        use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
        let per_key = api::per_key_of(&self.sessions, &device)?;
        let keys = keys.into_iter().collect();
        let text = presets::save_key_preset(read_state_file(KEY_PRESETS).as_deref(), &name, &keys, per_key)
            .map_err(|r| failed(r.0))?;
        write_state_file(KEY_PRESETS, &text).map_err(failed)
    }

    /// Delete the saved preset `name`; `false` if there was none.
    pub fn delete_key_preset(&self, device: String, name: String) -> Result<bool, CoreError> {
        use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
        let per_key = api::per_key_of(&self.sessions, &device)?;
        match presets::delete_key_preset(read_state_file(KEY_PRESETS).as_deref(), &name, per_key) {
            Some(text) => write_state_file(KEY_PRESETS, &text).map(|()| true).map_err(failed),
            None => Ok(false),
        }
    }

    // --- firmware ------------------------------------------------------------------------------------------------

    /// One firmware check: the installed versions of every model with an update source (its settings reads,
    /// read-only), then one HTTPS request to Gear Link carrying the cable pids and nothing else. Blocks for the
    /// reads and up to the request's timeout; an error if the request failed.
    pub fn check_firmware(&self) -> Result<Vec<FirmwareCheck>, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        firmware::check(&self.sessions, transport.as_ref(), &squire_io::net::fetch_gearlink)
    }
}

/// `omni` | `wired` | `bluetooth`.
fn connection_of(name: &str) -> Result<Connection, CoreError> {
    serde_json::from_value(serde_json::Value::String(name.into())).map_err(|_| failed(format!("connection {name}")))
}

impl Core {
    fn read_batteries_with(&self, transport: &dyn Transport) -> Result<Vec<BatteryReading>, CoreError> {
        let batteries = self.sessions.read_batteries(transport).map_err(failed)?;
        Ok(batteries.into_iter().map(BatteryReading::from).collect())
    }

    fn write_with(
        &self,
        transport: &dyn Transport,
        device: &str,
        edit: &Edit,
        save: bool,
    ) -> Result<WriteOutcome, CoreError> {
        let caps = api::caps_of(&self.sessions, device)?;
        let change = edit.change(caps).map_err(failed)?;
        let result = self
            .sessions
            .write_verified(transport, &change, device, save, false)
            .map_err(failed)?;
        WriteOutcome::new(result)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::num::NonZeroU32;

    use serde_json::{json, Value};
    use squire_core::transport::{DeviceInfo, HidDevice, OpenError, DRAIN_TIMEOUT_MS};

    use super::*;
    use crate::firmware::{firmware_notice, firmware_status, firmware_succeeded};

    /// The exported version is the workspace's product version, not a separate number.
    #[test]
    fn core_version_is_the_workspace_version() {
        assert_eq!(core_version(), env!("CARGO_PKG_VERSION"));
        assert!(!core_version().is_empty());
    }

    /// Writes and saves, which the fake Omni echoes when no capture answers them.
    const WRITES: [u8; 2] = [0x51, 0x50];

    /// The Omni's vendor interface: a packet is answered with the first capture echoing its report ID and its
    /// first three command bytes; a write or save without one is echoed (the device takes it, its reads stay as
    /// captured).
    struct Omni {
        replies: Vec<Vec<u8>>,
        sent: RefCell<Vec<Vec<u8>>>,
    }

    impl Omni {
        fn new(replies: Vec<Vec<u8>>) -> Self {
            Omni {
                replies,
                sent: RefCell::new(Vec::new()),
            }
        }
    }

    struct OmniDev<'a> {
        omni: &'a Omni,
        pending: VecDeque<Vec<u8>>,
    }

    impl HidDevice for OmniDev<'_> {
        fn write(&mut self, data: &[u8]) -> Result<usize, String> {
            self.omni.sent.borrow_mut().push(data.to_vec());
            self.pending = self
                .omni
                .replies
                .iter()
                .find(|r| r[..4] == data[..4])
                .cloned()
                .or_else(|| WRITES.contains(&data[1]).then(|| data.to_vec()))
                .into_iter()
                .collect();
            Ok(data.len())
        }

        fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
            if timeout_ms == DRAIN_TIMEOUT_MS {
                return Ok(Vec::new());
            }
            Ok(self.pending.pop_front().unwrap_or_default())
        }
    }

    impl Transport for Omni {
        fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo> {
            if product_id != 0x1ace {
                return Vec::new();
            }
            vec![DeviceInfo {
                path: "omni".into(),
                vendor_id,
                product_id,
                usage_page: 0xff00,
                interface: Some(2),
            }]
        }

        fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
            Ok(Box::new(OmniDev {
                omni: self,
                pending: VecDeque::new(),
            }))
        }
    }

    fn protocol() -> Value {
        serde_json::from_str(include_str!("../../../../protocol.json")).expect("protocol.json parses")
    }

    /// The first Omni battery capture of `device` (keyboard | mouse) in protocol.json: (reply, expect).
    fn capture(device: &str) -> (Vec<u8>, Value) {
        let protocol = protocol();
        let v = protocol["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["device"] == device && v["connection"] == "omni")
            .unwrap();
        (hex::parse(v["reply"].as_str().unwrap()).unwrap(), v["expect"].clone())
    }

    /// The settings captures of one protocol.json section: (read name, reply, expect), the first per read name.
    fn settings_captures(section: &str) -> Vec<(String, Vec<u8>, Value)> {
        let protocol = protocol();
        let mut out: Vec<(String, Vec<u8>, Value)> = Vec::new();
        for c in protocol[section]["captures"].as_array().unwrap() {
            let name = c["command"].as_str().unwrap().to_owned();
            if out.iter().all(|(n, _, _)| *n != name) {
                out.push((
                    name,
                    hex::parse(c["reply"].as_str().unwrap()).unwrap(),
                    c["expect"].clone(),
                ));
            }
        }
        out
    }

    /// Every `expect` value of `captures` is in `got`.
    fn assert_expects(got: &Value, captures: &[(String, Vec<u8>, Value)]) {
        for (read, _, expect) in captures {
            for (key, want) in expect.as_object().unwrap() {
                assert_eq!(&got[key], want, "{read}: {key}");
            }
        }
    }

    fn reading(device: &str, connection: &str, percent: Option<u8>, status: &str) -> BatteryReading {
        BatteryReading {
            device: device.into(),
            name: device.into(),
            kind: "mouse".into(),
            connection: connection.into(),
            percent,
            charging: false,
            status: status.into(),
            low_warning: None,
            raw: String::new(),
        }
    }

    /// Both devices on the Omni, answered with real captures: one reading each, in model order, as captured.
    #[test]
    fn reads_both_batteries_through_the_omni() {
        let core = Core::new().unwrap();
        let (kb_reply, kb_expect) = capture("keyboard");
        let (ms_reply, ms_expect) = capture("mouse");
        let omni = Omni::new(vec![kb_reply, ms_reply]);
        let read = core.read_batteries_with(&omni).unwrap();
        let ids: Vec<&str> = read.iter().map(|b| b.device.as_str()).collect();
        assert_eq!(ids, core.device_ids()[..2], "the two paired on the Omni");
        for (b, expect) in read.iter().zip([kb_expect, ms_expect]) {
            assert_eq!((b.connection.as_str(), b.status.as_str()), ("omni", "ok"));
            assert_eq!(b.percent.map(u64::from), expect["percent"].as_u64());
            assert_eq!(b.charging, expect["charging"].as_bool().unwrap());
            assert_eq!(b.low_warning.map(u64::from), expect["low_warning"].as_u64());
        }
        let sent = omni.sent.borrow();
        assert_eq!(
            &sent[0][..4],
            &[0x01, 0xa0, 0x00, 0x00],
            "the receiver's pair list first"
        );
        assert_eq!(sent.len(), 3, "then one battery read per device, nothing else");
    }

    /// No device listed: no readings.
    #[test]
    fn nothing_found_reads_nothing() {
        let core = Core::new().unwrap();
        struct Empty;
        impl Transport for Empty {
            fn enumerate(&self, _: u16, _: u16) -> Vec<DeviceInfo> {
                Vec::new()
            }
            fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
                unreachable!("nothing is listed")
            }
        }
        assert!(core.read_batteries_with(&Empty).unwrap().is_empty());
    }

    /// HID with a value wins, else Bluetooth's value, else HID's status; in model order whatever the input order.
    #[test]
    fn bluetooth_fills_in_only_where_hid_has_no_value() {
        let core = Core::new().unwrap();
        let ids = core.device_ids();
        let (kb, ms) = (ids[0].as_str(), ids[1].as_str());
        let hid = vec![reading(ms, "omni", Some(80), "ok"), reading(kb, "omni", None, "asleep")];
        let ble = vec![
            reading(kb, "bluetooth", Some(60), "ok"),
            reading(ms, "bluetooth", Some(10), "ok"),
        ];
        let merged = core.merge_bluetooth(hid.clone(), ble);
        let got: Vec<(&str, &str, Option<u8>)> = merged
            .iter()
            .map(|b| (b.device.as_str(), b.connection.as_str(), b.percent))
            .collect();
        assert_eq!(got, [(kb, "bluetooth", Some(60)), (ms, "omni", Some(80))]);

        let asleep = core.merge_bluetooth(hid, vec![reading(kb, "bluetooth", None, "asleep")]);
        assert_eq!(
            (asleep[0].connection.as_str(), asleep[0].status.as_str()),
            ("omni", "asleep")
        );
    }

    /// The mouse on the Omni, every read answered with its capture: each value protocol.json expects arrives, and
    /// `raw` holds every read under its devices.json name, the battery read included.
    #[test]
    fn reads_the_mouse_settings_through_the_omni() {
        let core = Core::new().unwrap();
        let device = &core.device_ids()[1];
        let captures = settings_captures("mouse_settings");
        let (battery, battery_expect) = capture("mouse");
        let mut replies: Vec<Vec<u8>> = captures.iter().map(|c| c.1.clone()).collect();
        replies.push(battery);
        let m = settings(&core, &Omni::new(replies), device);
        assert_eq!(
            (m["status"].as_str(), m["connection"].as_str()),
            (Some("ok"), Some("omni"))
        );
        let mut flat = m.clone();
        for (zone, led) in m["leds"].as_object().unwrap() {
            flat[zone] = led.clone();
        }
        assert_expects(&flat, &captures);
        assert_eq!(m["low_warning"], battery_expect["low_warning"]);
        let zones: Vec<&String> = m["leds"].as_object().unwrap().keys().collect();
        assert_eq!(zones, ["logo", "wheel", "side"], "in the order read");
        for (read, reply, _) in &captures {
            assert_eq!(m["raw"][read], hex::format(&reply[1..]), "{read}");
        }
        assert!(m["raw"]["battery"].as_str().unwrap().starts_with("12 07"));
    }

    /// The keyboard on the Omni: its profile and layout reads as captured, sleep and warning from the battery read.
    #[test]
    fn reads_the_keyboard_settings_through_the_omni() {
        let core = Core::new().unwrap();
        let device = &core.device_ids()[0];
        let captures = settings_captures("keyboard_settings");
        let (battery, _) = capture("keyboard");
        let mut replies: Vec<Vec<u8>> = captures.iter().map(|c| c.1.clone()).collect();
        replies.push(battery);
        let k = settings(&core, &Omni::new(replies), device);
        assert_eq!(
            (k["status"].as_str(), k["connection"].as_str()),
            (Some("ok"), Some("omni"))
        );
        assert_expects(&k, &captures);
        assert_eq!((&k["sleep_minutes"], &k["low_warning"]), (&json!(3), &json!(20)));
        assert!(k["raw"]["battery"].as_str().unwrap().starts_with("12 01"));
    }

    /// A device not found is a status, not an error.
    #[test]
    fn settings_of_no_device() {
        let core = Core::new().unwrap();
        let ids = core.device_ids();
        struct Empty;
        impl Transport for Empty {
            fn enumerate(&self, _: u16, _: u16) -> Vec<DeviceInfo> {
                Vec::new()
            }
            fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
                unreachable!("nothing is listed")
            }
        }
        let m = settings(&core, &Empty, &ids[1]);
        assert_eq!(
            (m["status"].as_str(), m["connection"].as_str()),
            (Some("not-found"), Some(""))
        );
    }

    fn golden(device: &str, capability: &str, builder: &str) -> Vec<Value> {
        let all: Value = serde_json::from_str(include_str!("../../../../tests/golden/builders.json")).unwrap();
        all[device][capability][builder].as_array().unwrap().clone()
    }

    fn int(v: &Value) -> i64 {
        v.as_i64().unwrap()
    }

    fn text(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    /// The packets planned for each case match the golden ones; a refused case is refused. Every case is fixed.
    fn check_fixed(device: &str, cases: &[Value], edit: impl Fn(&Value) -> Edit) -> usize {
        let core = Core::new().unwrap();
        for case in cases {
            let planned = core.planned(device.into(), edit(case), None);
            match case.get("packets") {
                Some(packets) => assert_eq!(json!(planned.unwrap().unwrap()), *packets, "{case}"),
                None => assert!(planned.is_err(), "{case}: should be refused"),
            }
        }
        cases.len()
    }

    /// Every edit whose packets need no read gives the golden packets for the same values, without a device.
    #[test]
    fn fixed_edits_plan_the_golden_packets() {
        let (ms, kb) = ("keris-ii-origin", "falchion-rx-lp");
        let mut n = 0;
        n += check_fixed(ms, &golden(ms, "led_zones", "command"), |c| {
            let a = &c["args"];
            Edit::Led {
                zone: text(&a[0]).unwrap(),
                mode: text(&a[1]).unwrap(),
                brightness: int(&a[2]),
                color: text(&a[3]).unwrap(),
            }
        });
        n += check_fixed(ms, &golden(ms, "power", "command"), |c| Edit::Power {
            off_minutes: c["args"][0].as_i64(),
            low_warning: int(&c["args"][1]),
        });
        n += check_fixed(ms, &golden(ms, "polling", "command"), |c| Edit::Polling {
            hz: int(&c["args"][0]),
        });
        n += check_fixed(ms, &golden(ms, "sensor", "snapping_command"), |c| Edit::AngleSnapping {
            on: c["args"][0].as_bool().unwrap(),
        });
        n += check_fixed(ms, &golden(ms, "sensor", "tuning_command"), |c| Edit::AngleTuning {
            degrees: int(&c["args"][0]),
        });
        n += check_fixed(kb, &golden(kb, "kb_sleep", "command"), |c| Edit::KbSleep {
            minutes: c["args"][0].as_i64(),
        });
        n += check_fixed(kb, &golden(kb, "kb_warning", "command"), |c| Edit::KbWarning {
            percent: int(&c["args"][0]),
        });
        n += check_fixed(kb, &golden(kb, "kb_lighting", "value+packets"), |c| {
            let k = &c["kwargs"];
            Edit::KbLighting {
                light: LightingEdit {
                    effect: text(&k["effect"]).unwrap(),
                    brightness: k["brightness"].as_i64().unwrap_or(100),
                    color: text(&k["color"]),
                    speed: text(&k["speed"]),
                    gradient: text(&k["gradient"]),
                    direction: text(&k["direction"]),
                    thickness: text(&k["thickness"]),
                    mode: text(&k["mode"]),
                    color2: text(&k["color2"]),
                    background: text(&k["background"]),
                },
            }
        });
        assert!(n > 300, "{n} cases");
    }

    /// Per-key colours: key id -> `#rrggbb` becomes the golden packet; a key outside the matrix is refused.
    #[test]
    fn per_key_edits_plan_the_golden_packet() {
        let core = Core::new().unwrap();
        let kb = "falchion-rx-lp";
        let one = golden(kb, "per_key", "packets")
            .into_iter()
            .find(|c| c["keys"] == "one key")
            .unwrap();
        let edit = Edit::KbKeys {
            colours: HashMap::from([(0x01, "#123456".to_owned())]),
        };
        assert_eq!(
            json!(core.planned(kb.into(), edit, None).unwrap().unwrap()),
            one["packets"]
        );
        let outside = Edit::KbKeys {
            colours: HashMap::from([(0x00, "#123456".to_owned())]),
        };
        assert!(core.planned(kb.into(), outside, None).is_err());
    }

    /// Edits built on the value read just before are planned on the settings given (here as read through the
    /// Omni from protocol.json's captures): the stage's colour, the surface, the lift-off. Without settings: `None`.
    #[test]
    fn built_edits_use_the_settings_given() {
        let core = Core::new().unwrap();
        let ms = core.device_ids()[1].clone();
        let read = settings(&core, &mouse_omni(), &ms).to_string();
        let plan = |edit: Edit| core.planned(ms.clone(), edit, Some(read.clone()));
        // stage 2 reads 800 dpi in #c100ff; 1600 dpi = (1600 - 50) / 50 = 31 = 0x1f
        let kept = plan(Edit::Dpi {
            stage: 2,
            dpi: 1600,
            color: None,
        });
        assert_eq!(kept.unwrap().unwrap(), ["51 31 01 00 1f 00 c1 00 ff"]);
        let chosen = plan(Edit::Dpi {
            stage: 2,
            dpi: 1600,
            color: Some("#00ff00".into()),
        });
        assert_eq!(chosen.unwrap().unwrap(), ["51 31 01 00 1f 00 00 ff 00"]);
        let liftoff = plan(Edit::Liftoff { liftoff: "high".into() });
        assert_eq!(liftoff.unwrap().unwrap(), ["51 35 ff 00 ff 01"], "no surface set");
        let surface = golden("keris-ii-origin", "surface", "surface_command")
            .into_iter()
            .find(|c| c["args"] == json!([1, "low"]))
            .unwrap();
        assert_eq!(
            json!(plan(Edit::Surface { id: 1 }).unwrap().unwrap()),
            surface["packets"]
        );
        assert_eq!(
            plan(Edit::ActiveStage { stage: 2 }).unwrap().unwrap(),
            ["51 31 09 00 02"]
        );
        assert!(plan(Edit::ActiveStage { stage: 5 }).is_err(), "only stages 1-4");
        let none = core.planned(ms.clone(), Edit::Liftoff { liftoff: "high".into() }, None);
        assert_eq!(none.unwrap(), None);
    }

    /// The mouse on the Omni with its captures, taking every write.
    fn mouse_omni() -> Omni {
        let (battery, _) = capture("mouse");
        let mut replies: Vec<Vec<u8>> = settings_captures("mouse_settings").into_iter().map(|c| c.1).collect();
        replies.push(battery);
        Omni::new(replies)
    }

    /// A write whose read-back shows the new value is ok and saved, and the settings read back come with it.
    #[test]
    fn a_matching_write_is_saved_and_read_back() {
        let core = Core::new().unwrap();
        let ms = &core.device_ids()[1];
        let omni = mouse_omni();
        let out = core.write_with(&omni, ms, &Edit::Polling { hz: 1000 }, true).unwrap();
        assert_eq!((out.status.as_str(), out.saved), ("ok", true), "{}", out.message);
        assert_eq!(out.sent, ["03 51 31 04 00 03", "03 50 03"]);
        let after: Value = serde_json::from_str(&out.after.expect("read back")).unwrap();
        assert_eq!(after["polling_hz"], 1000);
    }

    /// A read-back that differs is a mismatch: nothing is saved, and the save is not sent.
    #[test]
    fn a_mismatch_is_not_saved() {
        let core = Core::new().unwrap();
        let ms = &core.device_ids()[1];
        let omni = mouse_omni();
        let out = core.write_with(&omni, ms, &Edit::Polling { hz: 125 }, true).unwrap();
        assert_eq!((out.status.as_str(), out.saved), ("mismatch", false));
        assert_eq!(out.sent, ["03 51 31 04 00 00"]);
        assert!(omni.sent.borrow().iter().all(|p| p[1] != 0x50), "no save sent");
    }

    /// A keyboard write reads back the reply it depends on, kept in `raw` under the read's name, as the keyboard
    /// page needs it after a sleep or warning change.
    #[test]
    fn a_keyboard_write_keeps_the_reply_read_back() {
        let core = Core::new().unwrap();
        let kb = &core.device_ids()[0];
        let (battery, _) = capture("keyboard");
        let omni = Omni::new(vec![battery.clone()]);
        let out = core
            .write_with(&omni, kb, &Edit::KbSleep { minutes: Some(3) }, false)
            .unwrap();
        assert_eq!((out.status.as_str(), out.saved), ("ok", false), "{}", out.message);
        let after: Value = serde_json::from_str(&out.after.expect("read back")).unwrap();
        assert_eq!(after["sleep_minutes"], 3);
        assert_eq!(after["raw"]["battery"], hex::format(&battery[1..]));
    }

    /// A refused value sends nothing at all; a device that does not answer is a status, not an error.
    #[test]
    fn refused_or_unanswered_writes() {
        let core = Core::new().unwrap();
        let ms = &core.device_ids()[1];
        let omni = mouse_omni();
        assert!(core.write_with(&omni, ms, &Edit::Polling { hz: 300 }, false).is_err());
        assert!(omni.sent.borrow().is_empty());
        let silent = Omni::new(Vec::new());
        let out = core.write_with(&silent, ms, &Edit::Polling { hz: 1000 }, true).unwrap();
        assert_ne!(out.status, "ok");
        assert!(!out.saved);
        assert!(silent.sent.borrow().iter().all(|p| p[1] != 0x51), "nothing written");
    }

    /// Once per device at its own level: told on the way down, not again while low, again after charging; asleep
    /// keeps the flag; a level of 0 never warns.
    #[test]
    fn low_battery_notifies_once_per_discharge() {
        let mut mouse = reading("keris-ii-origin", "omni", Some(21), "ok");
        mouse.name = "ROG Keris II Origin".into();
        mouse.low_warning = Some(20);
        let poll = |percent: Option<u8>, charging: bool, notified: Vec<String>| {
            let mut b = mouse.clone();
            b.percent = percent;
            b.charging = charging;
            low_battery(vec![b], notified)
        };
        let above = poll(Some(21), false, Vec::new());
        assert!(above.notices.is_empty() && above.notified.is_empty());
        let low = poll(Some(20), false, Vec::new());
        assert_eq!(
            low.notices,
            [LowBatteryNotice {
                device: "keris-ii-origin".into(),
                title: "ROG Keris II Origin: battery low".into(),
                body: "20% left (device warning level 20%)".into(),
            }]
        );
        assert_eq!(low.notified, ["keris-ii-origin"]);
        let again = poll(Some(15), false, low.notified.clone());
        assert!(again.notices.is_empty(), "not twice");
        let asleep = poll(None, false, low.notified.clone());
        assert_eq!(asleep.notified, ["keris-ii-origin"], "asleep keeps the flag");
        let charging = poll(Some(15), true, low.notified.clone());
        assert!(charging.notified.is_empty(), "charging resets it");
        let mut never = mouse.clone();
        never.percent = Some(5);
        never.low_warning = Some(0);
        assert!(
            low_battery(vec![never], Vec::new()).notices.is_empty(),
            "0 = never warn"
        );
    }

    /// A reading survives the trip to Swift and back unchanged.
    #[test]
    fn readings_convert_both_ways() {
        let mut r = reading("keris-ii-origin", "wired", Some(42), "ok");
        r.charging = true;
        r.low_warning = Some(20);
        r.raw = "03 12 07".into();
        assert_eq!(BatteryReading::from(Battery::from(r.clone())), r);
    }

    /// The settings `core` reads through `transport`, as JSON.
    fn settings(core: &Core, transport: &dyn Transport, device: &str) -> Value {
        serde_json::from_str(&api::read_settings_with(&core.sessions, transport, device).unwrap()).unwrap()
    }

    /// The demo data is the ui.json fixture the Swift tests read, and its batteries are protocol.json's.
    #[test]
    fn demo_is_the_fixture() {
        let core = Core::new().unwrap();
        let demo: Value = serde_json::from_str(&core.demo(protocol().to_string()).unwrap()).unwrap();
        let fixture: Value = serde_json::from_str(include_str!("../../../../tests/golden/ui.json")).unwrap();
        assert_eq!(demo, fixture["demo"]);
        let percents: Vec<&Value> = demo["batteries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| &b["percent"])
            .collect();
        assert_eq!(percents, [&json!(78), &json!(77)]);
        let (reply, expect) = capture("mouse");
        let b = core
            .parse_battery("keris-ii-origin".into(), "omni".into(), hex::format(&reply))
            .unwrap();
        assert_eq!(json!(b.percent), expect["percent"]);
    }

    /// The menu bar shows the models found (asleep too), not every model and no placeholder.
    #[test]
    fn menu_bar_shows_the_models_found() {
        let core = Core::new().unwrap();
        assert!(core.device_ids().len() > 2);
        assert!(core.shown_models(Vec::new()).is_empty());
        let spatha = reading("spatha-x", "dongle", Some(100), "ok");
        let falchion = reading("falchion-rx-lp", "omni", None, "asleep");
        assert_eq!(
            core.shown_models(vec![spatha, falchion]),
            ["falchion-rx-lp", "spatha-x"]
        );
    }

    /// Bluetooth: the models macOS lists, and a GATT level as a reading.
    #[test]
    fn bluetooth_models_and_levels() {
        let core = Core::new().unwrap();
        let models = core.bluetooth_models();
        let ids: Vec<&str> = models.iter().map(|m| m.device.as_str()).collect();
        assert_eq!(ids, ["falchion-rx-lp", "keris-ii-origin", "harpe-ii-ace"]);
        assert!(models
            .iter()
            .all(|m| m.pid != 0 && !m.gatt_name.is_empty() && m.gatt_name == m.gatt_name.to_uppercase()));
        assert_eq!(core.vendor_id(), 0x0b05);
        let b = core.gatt_battery("keris-ii-origin".into(), vec![52]).unwrap();
        assert_eq!((b.connection.as_str(), b.percent), ("bluetooth", Some(52)));
        assert_eq!(
            core.gatt_battery("keris-ii-origin".into(), vec![0]).unwrap().status,
            "asleep"
        );
    }

    /// A lighting value comes back normalised (defaults filled in); a value the keyboard refuses is an error.
    #[test]
    fn lighting_values_are_normalised() {
        let core = Core::new().unwrap();
        let kb = "falchion-rx-lp".to_owned();
        let value = LightingEdit {
            effect: "breathing".into(),
            brightness: 60,
            color: Some("#FF0000".into()),
            speed: None,
            gradient: None,
            direction: None,
            thickness: None,
            mode: None,
            color2: None,
            background: None,
        };
        let out = core.lighting_value(kb.clone(), value.clone()).unwrap();
        assert_eq!(out.color.as_deref(), Some("#ff0000"));
        assert!(out.speed.is_some(), "the effect's default speed");
        let lava = LightingEdit {
            effect: "lava".into(),
            ..value
        };
        assert!(core.lighting_value(kb.clone(), lava).is_err());
        assert!(core.gradient_stops(kb, Some("red".into())).unwrap().len() >= 2);
    }

    /// The built-in presets come last and are marked; with no saved file they are all there is.
    #[test]
    fn builtin_key_presets() {
        let dir = std::env::temp_dir().join(format!("squire-ffi-test-{}", std::process::id()));
        std::env::set_var("SQUIRE_STATE_DIR", &dir);
        let core = Core::new().unwrap();
        let presets = core.key_presets("falchion-rx-lp".into(), Some(true)).unwrap();
        assert!(presets.iter().all(|p| p.builtin));
        assert!(presets.iter().any(|p| p.name == "Fixed rainbow"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A firmware check reads the installed versions through the transport and compares them with the answer.
    #[test]
    fn firmware_check_compares_with_the_answer() {
        let core = Core::new().unwrap();
        let answer = protocol()["firmware"]["gearlink"]["answer"].clone();
        let checks = firmware::check(&core.sessions, &mouse_omni(), &|_| Ok(answer.clone())).unwrap();
        let mouse = checks.iter().find(|c| c.device == "keris-ii-origin").unwrap();
        assert_eq!(mouse.installed.as_deref(), Some("01.00.09"));
        assert!(mouse.update, "1.00.10 is published");
        assert_eq!(firmware_status(mouse.clone()).status, "update");
        assert!(firmware_notice(mouse.clone()).title.contains("01.00.10"));
        assert!(firmware_succeeded(checks.clone()));
        assert!(firmware::check(&core.sessions, &mouse_omni(), &|_| Err("offline".into())).is_err());
    }
}
