//! Swift bindings for the Mac app, generated with uniffi.
//!
//! The Swift side (`squire_ffi.swift` plus a C header and module map) is generated from this crate by
//! `rust/scripts/build-macos-lib.sh`; nothing here is written by hand on the Swift side.
//!
//! [`Core`] is the app's handle on the Rust core. Its calls block (HID reads wait for replies), so the app makes
//! them from a background queue; the object is `Send + Sync` and holds no open device between calls.

use std::sync::Arc;

use squire_core::battery::{check_low_battery, Battery, Notified};
use squire_core::firmware::gearlink_pids;
use squire_core::hex;
use squire_core::registry::Registry;
use squire_core::session::{best_reading, Sessions};
use squire_core::settings::Settings;
use squire_core::transport::Transport;

mod firmware;
mod settings;
mod writes;

pub use firmware::PublishedFirmware;
pub use settings::{KeyboardSettingsReading, LedReading, MouseSettingsReading};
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
    /// The core could not do what was asked; `message` says why.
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
        let sessions = Sessions::new(registry).map_err(failed)?;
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

    /// What ASUS publishes for every model that names Gear Link as its update source, sorted by cable pid: one
    /// HTTPS request carrying those pids and nothing else. No such model: no request, an empty list. Blocks for up
    /// to the request's timeout.
    pub fn fetch_firmware(&self) -> Result<Vec<PublishedFirmware>, CoreError> {
        let pids = gearlink_pids(self.sessions.registry());
        let body = squire_io::net::fetch_gearlink(&pids).map_err(failed)?;
        firmware::published(&body).map_err(failed)
    }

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

    /// Every confirmed read of mouse model `device` (active profile only), parsed. Takes the device lock and blocks
    /// for the length of the reads; a device not found or asleep comes back with that status, not as an error.
    pub fn read_mouse_settings(&self, device: String) -> Result<MouseSettingsReading, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.read_mouse_settings_with(transport.as_ref(), &device)
    }

    /// Every confirmed read of keyboard model `device` (active profile only), parsed; as `read_mouse_settings`.
    pub fn read_keyboard_settings(&self, device: String) -> Result<KeyboardSettingsReading, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.read_keyboard_settings_with(transport.as_ref(), &device)
    }

    /// The packets `edit` would send to `device` now, in sending order, as hex without the report ID. An edit built
    /// on the current value reads the device first (its settings reads; nothing is written). An error for a value
    /// the model refuses or a packet its write allowlist does not take.
    pub fn plan_write(&self, device: String, edit: Edit) -> Result<Vec<String>, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.plan_write_with(transport.as_ref(), &device, &edit)
    }

    /// Write `edit` to `device` the verified way: awake check, the reads it depends on, the write (each chunk echoed
    /// or acknowledged before the next), read back, and with `save` the save, only if the read-back matched. Takes
    /// the device lock and blocks. A device asleep or a mismatch is a status; an error only for an edit refused
    /// before anything is sent.
    pub fn write(&self, device: String, edit: Edit, save: bool) -> Result<WriteOutcome, CoreError> {
        let transport = squire_io::system().map_err(failed)?;
        self.write_with(transport.as_ref(), &device, &edit, save)
    }
}

impl Core {
    fn read_batteries_with(&self, transport: &dyn Transport) -> Result<Vec<BatteryReading>, CoreError> {
        let batteries = self.sessions.read_batteries(transport).map_err(failed)?;
        Ok(batteries.into_iter().map(BatteryReading::from).collect())
    }

    fn read_mouse_settings_with(
        &self,
        transport: &dyn Transport,
        device: &str,
    ) -> Result<MouseSettingsReading, CoreError> {
        match self.sessions.read_settings(transport, device).map_err(failed)? {
            Settings::Mouse(s) => Ok(s.into()),
            Settings::Keyboard(_) => Err(failed(format!("{device} is not a mouse"))),
        }
    }

    fn read_keyboard_settings_with(
        &self,
        transport: &dyn Transport,
        device: &str,
    ) -> Result<KeyboardSettingsReading, CoreError> {
        match self.sessions.read_settings(transport, device).map_err(failed)? {
            Settings::Keyboard(s) => Ok(s.into()),
            Settings::Mouse(_) => Err(failed(format!("{device} is not a keyboard"))),
        }
    }

    fn plan_write_with(&self, transport: &dyn Transport, device: &str, edit: &Edit) -> Result<Vec<String>, CoreError> {
        let caps = self
            .sessions
            .allowlist()
            .capabilities(device)
            .ok_or_else(|| failed(format!("unknown device {device}")))?;
        let change = edit.change(caps).map_err(failed)?;
        let commands = match change.fixed_commands() {
            Some(commands) => commands.to_vec(),
            None => {
                let settings = self.sessions.read_settings(transport, device).map_err(failed)?;
                if settings.status() != "ok" {
                    return Err(failed(format!("{device}: {}", settings.status())));
                }
                change.commands(&change.extract(&settings)).map_err(failed)?
            }
        };
        if let Some(c) = commands.iter().find(|c| !caps.is_allowed_write(c)) {
            return Err(failed(format!(
                "not on the {device} write allowlist: {}",
                hex::format(c)
            )));
        }
        Ok(commands.iter().map(|c| hex::format(c)).collect())
    }

    fn write_with(
        &self,
        transport: &dyn Transport,
        device: &str,
        edit: &Edit,
        save: bool,
    ) -> Result<WriteOutcome, CoreError> {
        let caps = self
            .sessions
            .allowlist()
            .capabilities(device)
            .ok_or_else(|| failed(format!("unknown device {device}")))?;
        let change = edit.change(caps).map_err(failed)?;
        let result = self
            .sessions
            .write_verified(transport, &change, device, save, false)
            .map_err(failed)?;
        Ok(result.into())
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

    /// Gear Link's captured answer arrives as one record for the mouse's cable pid; the core's pid list is the
    /// one that capture was asked for.
    #[test]
    fn published_firmware_from_the_captured_answer() {
        let gearlink = &protocol()["firmware"]["gearlink"];
        let found = firmware::published(&gearlink["answer"]).unwrap();
        assert_eq!(
            found,
            vec![PublishedFirmware {
                pid: 0x1c0c,
                device: Some("1.00.10".into()),
                receiver: Some("7.00.07".into()),
                tool: Some("1.00.06".into()),
                tool_name: Some("ROG KERIS II ORIGIN Firmware Update Tool v1.0.0.6.zip".into()),
                published: Some("Mon, 15 Jun 2026 07:28:41 GMT".into()),
            }]
        );
        let pids = gearlink_pids(&Registry::bundled().unwrap());
        assert_eq!(
            squire_core::firmware::gearlink_url(&pids),
            gearlink["url"].as_str().unwrap()
        );
        assert!(firmware::published(&serde_json::json!({"pid": "7180"})).is_err());
        assert_eq!(firmware::published(&serde_json::json!([])).unwrap(), vec![]);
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

    /// A mouse reading with its LED zones as top-level keys, the shape of protocol.json's `expect`.
    fn mouse_json(m: &MouseSettingsReading) -> Value {
        let mut v = json!({
            "profile": m.profile, "dpi_stage": m.dpi_stage, "dpi_stage_count": m.dpi_stage_count,
            "firmware": m.firmware, "receiver_firmware": m.receiver_firmware, "polling_hz": m.polling_hz,
            "debounce_ms": m.debounce_ms, "angle_snapping": m.angle_snapping, "angle_tuning": m.angle_tuning,
            "dpi": m.dpi, "dpi_colors": m.dpi_colors, "liftoff": m.liftoff, "surface_id": m.surface_id,
            "surface_params": m.surface_params, "low_warning": m.low_warning,
        });
        for led in &m.leds {
            v[&led.zone] = json!({"mode": led.mode, "brightness": led.brightness, "color": led.color});
        }
        v
    }

    fn keyboard_json(k: &KeyboardSettingsReading) -> Value {
        json!({
            "profile": k.profile, "light_mode": k.light_mode, "layout_id": k.layout_id, "layout": k.layout,
            "iso": k.iso, "firmware": k.firmware, "receiver_firmware": k.receiver_firmware,
            "sleep_minutes": k.sleep_minutes, "low_warning": k.low_warning,
        })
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
        assert_eq!(ids, core.device_ids());
        for (b, expect) in read.iter().zip([kb_expect, ms_expect]) {
            assert_eq!((b.connection.as_str(), b.status.as_str()), ("omni", "ok"));
            assert_eq!(b.percent.map(u64::from), expect["percent"].as_u64());
            assert_eq!(b.charging, expect["charging"].as_bool().unwrap());
            assert_eq!(b.low_warning.map(u64::from), expect["low_warning"].as_u64());
        }
        assert_eq!(omni.sent.borrow().len(), 2, "one battery read per device, nothing else");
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
        let m = core.read_mouse_settings_with(&Omni::new(replies), device).unwrap();
        assert_eq!((m.status.as_str(), m.connection.as_str()), ("ok", "omni"));
        assert_expects(&mouse_json(&m), &captures);
        assert_eq!(m.low_warning.map(u64::from), battery_expect["low_warning"].as_u64());
        let zones: Vec<&str> = m.leds.iter().map(|l| l.zone.as_str()).collect();
        assert_eq!(zones, ["logo", "wheel", "side"], "in the order read");
        for (read, reply, _) in &captures {
            assert_eq!(m.raw[read], hex::format(&reply[1..]), "{read}");
        }
        assert!(m.raw["battery"].starts_with("12 07"));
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
        let k = core.read_keyboard_settings_with(&Omni::new(replies), device).unwrap();
        assert_eq!((k.status.as_str(), k.connection.as_str()), ("ok", "omni"));
        assert_expects(&keyboard_json(&k), &captures);
        assert_eq!((k.sleep_minutes, k.low_warning), (Some(3), Some(20)));
        assert!(k.raw["battery"].starts_with("12 01"));
    }

    /// Asking for the wrong kind is an error; a device not found is a status.
    #[test]
    fn settings_of_the_wrong_kind_or_of_no_device() {
        let core = Core::new().unwrap();
        let ids = core.device_ids();
        let omni = Omni::new(Vec::new());
        assert!(core.read_mouse_settings_with(&omni, &ids[0]).is_err());
        assert!(core.read_keyboard_settings_with(&omni, &ids[1]).is_err());
        struct Empty;
        impl Transport for Empty {
            fn enumerate(&self, _: u16, _: u16) -> Vec<DeviceInfo> {
                Vec::new()
            }
            fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
                unreachable!("nothing is listed")
            }
        }
        let m = core.read_mouse_settings_with(&Empty, &ids[1]).unwrap();
        assert_eq!((m.status.as_str(), m.connection.as_str()), ("not-found", ""));
    }

    /// A transport that must not be touched: edits whose packets do not depend on a read.
    struct NoDevice;

    impl Transport for NoDevice {
        fn enumerate(&self, _: u16, _: u16) -> Vec<DeviceInfo> {
            panic!("a fixed edit must not look for a device")
        }
        fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
            panic!("a fixed edit must not open a device")
        }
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
            let planned = core.plan_write_with(&NoDevice, device, &edit(case));
            match case.get("packets") {
                Some(packets) => assert_eq!(json!(planned.unwrap()), *packets, "{case}"),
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
            json!(core.plan_write_with(&NoDevice, kb, &edit).unwrap()),
            one["packets"]
        );
        let outside = Edit::KbKeys {
            colours: HashMap::from([(0x00, "#123456".to_owned())]),
        };
        assert!(core.plan_write_with(&NoDevice, kb, &outside).is_err());
    }

    /// Edits built on the value read just before: the mouse on the Omni answers with protocol.json's captures, and
    /// each plan uses what it read (the stage's colour, the surface, the lift-off).
    #[test]
    fn built_edits_use_the_value_read_before() {
        let core = Core::new().unwrap();
        let ms = &core.device_ids()[1];
        let (battery, _) = capture("mouse");
        let mut replies: Vec<Vec<u8>> = settings_captures("mouse_settings").into_iter().map(|c| c.1).collect();
        replies.push(battery);
        let omni = Omni::new(replies);
        let plan = |edit: Edit| core.plan_write_with(&omni, ms, &edit);
        // stage 2 reads 800 dpi in #c100ff; 1600 dpi = (1600 - 50) / 50 = 31 = 0x1f
        let kept = plan(Edit::Dpi {
            stage: 2,
            dpi: 1600,
            color: None,
        });
        assert_eq!(kept.unwrap(), ["51 31 01 00 1f 00 c1 00 ff"]);
        let chosen = plan(Edit::Dpi {
            stage: 2,
            dpi: 1600,
            color: Some("#00ff00".into()),
        });
        assert_eq!(chosen.unwrap(), ["51 31 01 00 1f 00 00 ff 00"]);
        // no surface is set: lift-off alone, with the model's "no surface" id
        let liftoff = plan(Edit::Liftoff { liftoff: "high".into() });
        assert_eq!(liftoff.unwrap(), ["51 35 ff 00 ff 01"]);
        let surface = golden("keris-ii-origin", "surface", "surface_command")
            .into_iter()
            .find(|c| c["args"] == json!([1, "low"]))
            .unwrap();
        assert_eq!(json!(plan(Edit::Surface { id: 1 }).unwrap()), surface["packets"]);
        assert_eq!(plan(Edit::ActiveStage { stage: 2 }).unwrap(), ["51 31 09 00 02"]);
        assert!(plan(Edit::ActiveStage { stage: 5 }).is_err(), "only stages 1-4");
    }

    /// A built edit with no device to read from is not planned.
    #[test]
    fn built_edits_need_the_device() {
        let core = Core::new().unwrap();
        let ms = &core.device_ids()[1];
        let omni = Omni::new(Vec::new());
        let dpi = Edit::Dpi {
            stage: 1,
            dpi: 800,
            color: None,
        };
        assert!(core.plan_write_with(&omni, ms, &dpi).is_err());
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
        let after = out.mouse_after.expect("read back");
        assert_eq!(after.polling_hz, Some(1000));
        assert!(out.keyboard_after.is_none());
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
        let after = out.keyboard_after.expect("read back");
        assert_eq!(after.sleep_minutes, Some(3));
        assert_eq!(after.raw["battery"], hex::format(&battery[1..]));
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
}
