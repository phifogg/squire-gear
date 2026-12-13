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
use squire_core::transport::Transport;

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
}

impl Core {
    fn read_batteries_with(&self, transport: &dyn Transport) -> Result<Vec<BatteryReading>, CoreError> {
        let batteries = self.sessions.read_batteries(transport).map_err(failed)?;
        Ok(batteries.into_iter().map(BatteryReading::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::num::NonZeroU32;

    use serde_json::Value;
    use squire_core::hex;
    use squire_core::transport::{DeviceInfo, HidDevice, OpenError, DRAIN_TIMEOUT_MS};

    use super::*;

    /// The exported version is the workspace's product version, not a separate number.
    #[test]
    fn core_version_is_the_workspace_version() {
        assert_eq!(core_version(), env!("CARGO_PKG_VERSION"));
        assert!(!core_version().is_empty());
    }

    /// The Omni's vendor interface, answering each query with the capture for its report ID.
    struct Omni {
        replies: Vec<(u8, Vec<u8>)>,
        sent: RefCell<Vec<Vec<u8>>>,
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
                .filter(|(rid, _)| *rid == data[0])
                .map(|(_, r)| r.clone())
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

    /// The first Omni battery capture of `device` (keyboard | mouse) in protocol.json: (report ID, reply, expect).
    fn capture(device: &str) -> (u8, Vec<u8>, Value) {
        let protocol: Value =
            serde_json::from_str(include_str!("../../../../protocol.json")).expect("protocol.json parses");
        let v = protocol["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["device"] == device && v["connection"] == "omni")
            .unwrap();
        let rid = u8::try_from(v["report_id"].as_u64().unwrap()).unwrap();
        (
            rid,
            hex::parse(v["reply"].as_str().unwrap()).unwrap(),
            v["expect"].clone(),
        )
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
        let (kb_rid, kb_reply, kb_expect) = capture("keyboard");
        let (ms_rid, ms_reply, ms_expect) = capture("mouse");
        let omni = Omni {
            replies: vec![(kb_rid, kb_reply), (ms_rid, ms_reply)],
            sent: RefCell::new(Vec::new()),
        };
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
