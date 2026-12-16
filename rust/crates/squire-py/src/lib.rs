//! The Python module `squire_rust` (PyO3): the Rust core for the Linux tray and settings window (phase 7, option A
//! of docs/rust-core.md). squirelib/rust.py loads it; squirelib.core routes the device reads, Apply and the firmware
//! request through it, and the GTK code stays Python.
//!
//! Values cross as JSON text with the field names of squirelib's dataclasses (Battery, MouseSettings,
//! KeyboardSettings, WriteResult), which squire-core's structs already serialize to; an edit arrives as
//! squire_core::edit's JSON. Calls that talk to a device take the device lock (the same flock file as squirelib and
//! the CLI) and release the GIL while they block, so the tray's worker thread does not stall GTK.
//!
//! Errors: `ValueError` for an edit or value the core refuses (as squirelib's builders raise), `RuntimeError`
//! for anything else (no transport, devices.json, Gear Link).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[cfg(feature = "python")]
use pyo3::exceptions::{PyRuntimeError, PyValueError};
#[cfg(feature = "python")]
use pyo3::prelude::*;
use serde_json::Value;
use squire_core::battery::Battery;
use squire_core::bluez::parse_bluez_objects;
use squire_core::capabilities::Refused;
use squire_core::edit::Edit;
use squire_core::hex;
use squire_core::registry::Registry;
use squire_core::session::Sessions;
use squire_core::settings::Settings;
use squire_core::transport::Transport;

/// `set_debug(True)`: the sessions' log lines (paths, packets, replies) go to stderr, like squirelib's `debug=True`.
static DEBUG: AtomicBool = AtomicBool::new(false);

/// Why a call failed: refused by the core (a `ValueError` in Python) or anything else.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The core refused the edit or value; the message is the one squirelib would raise.
    Refused(String),
    /// Anything else.
    Failed(String),
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        Error::Refused(r.0)
    }
}

#[cfg(feature = "python")]
impl From<Error> for PyErr {
    fn from(e: Error) -> Self {
        match e {
            Error::Refused(m) => PyValueError::new_err(m),
            Error::Failed(m) => PyRuntimeError::new_err(m),
        }
    }
}

fn failed(message: impl ToString) -> Error {
    Error::Failed(message.to_string())
}

/// The sessions over the device models built into the module, made once per process.
pub fn sessions() -> Result<&'static Sessions, Error> {
    static SESSIONS: OnceLock<Result<Sessions, String>> = OnceLock::new();
    SESSIONS
        .get_or_init(|| {
            let registry = Registry::bundled().map_err(|e| format!("devices.json: {e:?}"))?;
            let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(|line: &str| {
                if DEBUG.load(Ordering::Relaxed) {
                    eprintln!("{line}");
                }
            });
            Ok(Sessions::new(registry).map_err(|e| e.to_string())?.with_log(log))
        })
        .as_ref()
        .map_err(failed)
}

fn to_json(value: &impl serde::Serialize) -> Result<String, Error> {
    serde_json::to_string(value).map_err(failed)
}

fn edit_of(edit: &str) -> Result<Edit, Error> {
    serde_json::from_str(edit).map_err(|e| Error::Refused(format!("not an edit Squire knows: {e}")))
}

/// A settings struct as squirelib's dataclass fields.
fn settings_json(settings: &Settings) -> Result<Value, Error> {
    match settings {
        Settings::Mouse(s) => serde_json::to_value(s),
        Settings::Keyboard(s) => serde_json::to_value(s),
    }
    .map_err(failed)
}

/// The Bluetooth levels BlueZ holds (Linux only).
pub fn read_bluetooth(sessions: &Sessions) -> Vec<Battery> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let log = |line: &str| {
        if DEBUG.load(Ordering::Relaxed) {
            eprintln!("{line}");
        }
    };
    parse_bluez_objects(&squire_io::bluez::bluez_objects(&log), sessions.registry())
}

// --- the calls, on any transport (the module passes the system's; tests a fake device) ---------------------------

/// Every battery: HID first (receiver, cable), BlueZ only for a device without a HID value.
pub fn read_all_with(
    sessions: &Sessions,
    transport: &dyn Transport,
    bluetooth: &dyn Fn() -> Vec<Battery>,
) -> Result<String, Error> {
    to_json(&sessions.read_all(transport, Some(bluetooth))?)
}

/// One device's settings, as squirelib's MouseSettings / KeyboardSettings fields.
pub fn read_settings_with(sessions: &Sessions, transport: &dyn Transport, device: &str) -> Result<String, Error> {
    to_json(&settings_json(&sessions.read_settings(transport, device)?)?)
}

/// write_verified for `edit`: squirelib's WriteResult fields plus `settings`, the settings as read back (`null`
/// when nothing was read back).
pub fn write_with(
    sessions: &Sessions,
    transport: &dyn Transport,
    device: &str,
    edit: &str,
    save: bool,
) -> Result<String, Error> {
    let caps = sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let change = edit_of(edit)?.change(caps)?;
    let result = sessions.write_verified(transport, &change, device, save, false)?;
    let settings = match &result.after_settings {
        Some(s) => settings_json(s)?,
        None => Value::Null,
    };
    let mut out = serde_json::to_value(&result).map_err(failed)?;
    out["settings"] = settings;
    to_json(&out)
}

/// The packets `edit` sends to `device` (hex, without report ID), without a device: `before` is the value read
/// just before (squirelib's `Change.extract()`), needed only by an edit built on it.
pub fn commands_with(
    sessions: &Sessions,
    device: &str,
    edit: &str,
    before: Option<&str>,
) -> Result<Vec<String>, Error> {
    let caps = sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let change = edit_of(edit)?.change(caps)?;
    let commands = match change.fixed_commands() {
        Some(commands) => commands.to_vec(),
        None => {
            let before: Value = match before {
                Some(text) => serde_json::from_str(text).map_err(failed)?,
                None => return Err(Error::Refused("this edit is built on a value read first".into())),
            };
            change.commands(&before)?
        }
    };
    Ok(commands.iter().map(|c| hex::format(c)).collect())
}

// --- the module (feature "python") ---------------------------------------------------------------------------------------------------

/// The product version the module was built from; squirelib uses the module only when it equals `__version__`.
#[cfg_attr(feature = "python", pyfunction)]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Log the sessions' lines to stderr (squirelib's `debug=True`).
#[cfg(feature = "python")]
#[pyfunction]
fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

/// The model ids, in devices.json's order.
#[cfg(feature = "python")]
#[pyfunction]
fn device_ids() -> PyResult<Vec<String>> {
    Ok(sessions()?
        .registry()
        .devices()
        .iter()
        .map(|d| d.id().to_owned())
        .collect())
}

/// Every battery as a JSON list of squirelib Battery fields: HID, then BlueZ for a device without a value.
#[cfg(feature = "python")]
#[pyfunction]
fn read_all(py: Python<'_>) -> PyResult<String> {
    py.detach(|| {
        let sessions = sessions()?;
        let transport = squire_io::system().map_err(failed)?;
        read_all_with(sessions, transport.as_ref(), &|| read_bluetooth(sessions))
    })
    .map_err(PyErr::from)
}

/// The settings of model `device` (active profile only) as JSON with squirelib's settings fields.
#[cfg(feature = "python")]
#[pyfunction]
fn read_settings(py: Python<'_>, device: String) -> PyResult<String> {
    py.detach(|| {
        let sessions = sessions()?;
        let transport = squire_io::system().map_err(failed)?;
        read_settings_with(sessions, transport.as_ref(), &device)
    })
    .map_err(PyErr::from)
}

/// Write `edit` (JSON) to model `device` the verified way, saving only with `save` and a matching read-back.
#[cfg(feature = "python")]
#[pyfunction]
fn write(py: Python<'_>, device: String, edit: String, save: bool) -> PyResult<String> {
    py.detach(|| {
        let sessions = sessions()?;
        let transport = squire_io::system().map_err(failed)?;
        write_with(sessions, transport.as_ref(), &device, &edit, save)
    })
    .map_err(PyErr::from)
}

/// The packets `edit` sends to `device`, without a device (tests compare them with squirelib's).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, edit, before=None))]
fn commands(device: String, edit: String, before: Option<String>) -> PyResult<Vec<String>> {
    Ok(commands_with(sessions()?, &device, &edit, before.as_deref())?)
}

/// Gear Link's answer for these cable pids, as JSON text (squirelib.firmware parses it).
#[cfg(feature = "python")]
#[pyfunction]
fn fetch_gearlink(py: Python<'_>, pids: Vec<u16>) -> PyResult<String> {
    py.detach(|| {
        let body = squire_io::net::fetch_gearlink(&pids).map_err(failed)?;
        to_json(&body)
    })
    .map_err(PyErr::from)
}

/// The module squirelib/rust.py imports.
#[cfg(feature = "python")]
#[pymodule]
fn squire_rust(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(set_debug, m)?)?;
    m.add_function(wrap_pyfunction!(device_ids, m)?)?;
    m.add_function(wrap_pyfunction!(read_all, m)?)?;
    m.add_function(wrap_pyfunction!(read_settings, m)?)?;
    m.add_function(wrap_pyfunction!(write, m)?)?;
    m.add_function(wrap_pyfunction!(commands, m)?)?;
    m.add_function(wrap_pyfunction!(fetch_gearlink, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MOUSE: &str = "keris-ii-origin";
    const KEYBOARD: &str = "falchion-rx-lp";

    /// A fixed edit gives its packets without a device; the hex is the golden spelling.
    #[test]
    fn fixed_edit_packets() {
        let s = sessions().unwrap();
        assert_eq!(
            commands_with(s, MOUSE, r#"{"kind": "polling", "hz": 1000}"#, None).unwrap(),
            ["51 31 04 00 03"]
        );
        assert_eq!(
            commands_with(s, KEYBOARD, r#"{"kind": "kb_warning", "percent": 20}"#, None).unwrap(),
            ["51 3a 00 00 14"]
        );
    }

    /// An edit built on a read needs the value read before; given it, the packet keeps what was read.
    #[test]
    fn built_edit_needs_before() {
        let s = sessions().unwrap();
        let edit = r#"{"kind": "liftoff", "liftoff": "high"}"#;
        assert!(matches!(commands_with(s, MOUSE, edit, None), Err(Error::Refused(_))));
        let before = r#"{"liftoff": "low", "surface_id": 11, "surface_params": "1c 34 16"}"#;
        let packets = commands_with(s, MOUSE, edit, Some(before)).unwrap();
        assert_eq!(packets.len(), 1);
        assert!(packets[0].starts_with("51 35 00 00 0b 01"), "{packets:?}");
    }

    /// Refusals are ValueErrors with the core's message; a device the module does not know is not.
    #[test]
    fn refusals() {
        let s = sessions().unwrap();
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "polling", "hz": 999}"#, None),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "kb_warning", "percent": 20}"#, None),
            Err(Error::Refused(m)) if m.contains("no warning setting")
        ));
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "profile", "profile": 2}"#, None),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            commands_with(s, "no-such-model", r#"{"kind": "polling", "hz": 1000}"#, None),
            Err(Error::Failed(_))
        ));
    }

    /// The module's version is the product version.
    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    // --- a fake Omni answering with protocol.json's captures ---------------------------------------------------

    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::num::NonZeroU32;

    use squire_core::transport::{DeviceInfo, HidDevice, OpenError, DRAIN_TIMEOUT_MS};

    /// The Omni's vendor interface: a packet gets the first capture echoing its report ID and first three command
    /// bytes; a write (51) or save (50) without one is echoed.
    struct Omni {
        replies: Vec<Vec<u8>>,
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
                .find(|r| r[..4] == data[..4])
                .cloned()
                .or_else(|| [0x51, 0x50].contains(&data[1]).then(|| data.to_vec()))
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

    /// The Omni battery capture of `device` (keyboard | mouse) and every settings capture of `section`.
    fn omni(device: &str, section: &str) -> Omni {
        let protocol = protocol();
        let mut replies: Vec<Vec<u8>> = protocol["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["device"] == device && v["connection"] == "omni")
            .map(|v| hex::parse(v["reply"].as_str().unwrap()).unwrap())
            .take(1)
            .collect();
        for c in protocol[section]["captures"].as_array().unwrap() {
            replies.push(hex::parse(c["reply"].as_str().unwrap()).unwrap());
        }
        Omni {
            replies,
            sent: RefCell::new(Vec::new()),
        }
    }

    fn keys(v: &Value) -> Vec<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }

    /// squirelib builds MouseSettings / KeyboardSettings from these keys: exactly the dataclasses' fields, in order.
    #[test]
    fn settings_json_has_the_dataclass_fields() {
        let s = sessions().unwrap();
        let mouse: Value =
            serde_json::from_str(&read_settings_with(s, &omni("mouse", "mouse_settings"), MOUSE).unwrap()).unwrap();
        assert_eq!(
            keys(&mouse),
            [
                "name",
                "connection",
                "status",
                "profile",
                "dpi_stage",
                "dpi_stage_count",
                "dpi",
                "dpi_xy",
                "dpi_colors",
                "polling_hz",
                "debounce_index",
                "debounce_ms",
                "polling_raw",
                "angle_snapping",
                "angle_tuning",
                "liftoff",
                "surface_id",
                "surface_params",
                "leds",
                "led_speed_raw",
                "power_off_minutes",
                "low_warning",
                "firmware",
                "receiver_firmware",
                "raw"
            ]
        );
        assert_eq!(mouse["status"], "ok");
        assert_eq!(keys(&mouse["leds"]), ["logo", "wheel", "side"]);
        let keyboard: Value =
            serde_json::from_str(&read_settings_with(s, &omni("keyboard", "keyboard_settings"), KEYBOARD).unwrap())
                .unwrap();
        assert_eq!(
            keys(&keyboard),
            [
                "name",
                "connection",
                "status",
                "profile",
                "light_mode",
                "layout_id",
                "layout",
                "iso",
                "sleep_minutes",
                "low_warning",
                "firmware",
                "receiver_firmware",
                "raw"
            ]
        );
        assert_eq!(keyboard["status"], "ok");
    }

    /// A matching write is read back and saved; the JSON holds WriteResult's fields and the settings read back.
    #[test]
    fn write_reads_back_and_saves() {
        let s = sessions().unwrap();
        let device = omni("mouse", "mouse_settings");
        let settings: Value = serde_json::from_str(&read_settings_with(s, &device, MOUSE).unwrap()).unwrap();
        let hz = settings["polling_hz"].as_i64().unwrap();
        let out: Value = serde_json::from_str(
            &write_with(
                s,
                &device,
                MOUSE,
                &format!(r#"{{"kind": "polling", "hz": {hz}}}"#),
                true,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            keys(&out),
            ["status", "sent", "before", "after", "saved", "message", "settings"]
        );
        assert_eq!(out["status"], "ok", "{out}");
        assert_eq!(out["saved"], true);
        assert_eq!(out["after"], json!({"polling_hz": hz}));
        assert_eq!(out["settings"]["polling_hz"], hz);
        let sent = device.sent.borrow();
        assert_eq!(sent.last().unwrap()[..3], [0x03, 0x50, 0x03], "the save goes last");
    }

    /// A refused edit sends nothing.
    #[test]
    fn refused_write_sends_nothing() {
        let s = sessions().unwrap();
        let device = omni("mouse", "mouse_settings");
        let result = write_with(s, &device, MOUSE, r#"{"kind": "polling", "hz": 999}"#, true);
        assert!(matches!(result, Err(Error::Refused(_))));
        assert!(device.sent.borrow().is_empty());
    }
}
