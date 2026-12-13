//! Swift bindings for the Mac app, generated with uniffi.
//!
//! The Swift side (`squire_ffi.swift` plus a C header and module map) is generated from this crate by
//! `rust/scripts/build-macos-lib.sh`; nothing here is written by hand on the Swift side.
//!
//! [`Core`] is the app's handle on the Rust core. Its calls block (HID reads wait for replies), so the app makes
//! them from a background queue; the object is `Send + Sync` and holds no open device between calls.

use std::sync::Arc;

use squire_core::battery::Battery;
use squire_core::registry::Registry;
use squire_core::session::{best_reading, Sessions};
use squire_core::settings::Settings;
use squire_core::transport::Transport;

mod settings;

pub use settings::{KeyboardSettingsReading, LedReading, MouseSettingsReading};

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
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::num::NonZeroU32;

    use serde_json::{json, Value};
    use squire_core::hex;
    use squire_core::transport::{DeviceInfo, HidDevice, OpenError, DRAIN_TIMEOUT_MS};

    use super::*;

    /// The exported version is the workspace's product version, not a separate number.
    #[test]
    fn core_version_is_the_workspace_version() {
        assert_eq!(core_version(), env!("CARGO_PKG_VERSION"));
        assert!(!core_version().is_empty());
    }

    /// The Omni's vendor interface: a packet is answered with the first capture echoing its report ID and its
    /// first three command bytes.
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
