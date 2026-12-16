//! The Python module `squire_rust` (PyO3): the Rust core for the Linux tray and settings window (phase 7, option A
//! of docs/rust-core.md). squirelib/rust.py loads it; squirelib is a shim over it since phase 8 step 3 (models,
//! options, reads, Apply, Show bytes, presets, notices, firmware), and the GTK code stays Python.
//!
//! Values cross as JSON text with the field names of squirelib's dataclasses (Battery, MouseSettings,
//! KeyboardSettings, WriteResult), which squire-core's structs already serialize to; an edit arrives as
//! squire_core::edit's JSON. Calls that talk to a device take the device lock (the flock file the tray, window and
//! CLI share) and release the GIL while they block, so the tray's worker thread does not stall GTK.
//!
//! Errors: `ValueError` for an edit or value the core refuses, `RuntimeError` for anything else (no transport,
//! devices.json, Gear Link).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[cfg(feature = "python")]
use pyo3::exceptions::{PyRuntimeError, PyValueError};
#[cfg(feature = "python")]
use pyo3::prelude::*;
use serde_json::Value;
use squire_core::battery::Battery;
use squire_core::bluez::parse_bluez_objects;
use squire_core::capabilities::kb_lighting::{KbLighting, LightingOptions};
use squire_core::capabilities::per_key::PerKey;
use squire_core::capabilities::{DeviceCapabilities, Refused};
use squire_core::edit::Edit;
use squire_core::hex;
use squire_core::registry::{Connection, Kind, Registry};
use squire_core::session::Sessions;
use squire_core::settings::Settings;
use squire_core::transport::Transport;
use squire_core::{firmware, lighting_memory, presets};

/// `set_debug(True)`: the sessions' log lines (paths, packets, replies) go to stderr, like squirelib's `debug=True`.
static DEBUG: AtomicBool = AtomicBool::new(false);

/// Why a call failed: refused by the core (a `ValueError` in Python) or anything else.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The core refused the edit or value; the message says why.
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
/// just before (the core's `Change::extract`), needed only by an edit built on it.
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

// --- what the Linux window takes besides reads and writes (docs/rust-core.md phase 8, step 2) ---------------------

fn caps_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a DeviceCapabilities, Error> {
    sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))
}

fn per_key_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a PerKey, Error> {
    caps_of(sessions, device)?
        .per_key()
        .ok_or_else(|| Error::Refused(format!("{device} has no per-key colours")))
}

fn lighting_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a KbLighting, Error> {
    caps_of(sessions, device)?
        .kb_lighting()
        .ok_or_else(|| Error::Refused(format!("{device} has no keyboard lighting")))
}

/// The choices the window offers for each of `device`'s capabilities (squire_core::options).
pub fn options_with(sessions: &Sessions, device: &str) -> Result<String, Error> {
    to_json(&squire_core::options::options(caps_of(sessions, device)?))
}

/// The device models built into the module, in devices.json's order: JSON `[{id, name, kind, capabilities,
/// firmware_source}, ...]` (`capabilities`: their names; `firmware_source`: whether Squire can check its firmware).
pub fn devices_with(sessions: &Sessions) -> Result<String, Error> {
    let models: Vec<Value> = sessions
        .registry()
        .devices()
        .iter()
        .map(|d| {
            let caps: Vec<&str> = caps_of(sessions, d.id())
                .map(|c| c.iter().map(|cap| cap.name()).collect())
                .unwrap_or_default();
            serde_json::json!({
                "id": d.id(),
                "name": d.name(),
                "kind": d.kind().as_str(),
                "capabilities": caps,
                "firmware_source": d.firmware_updates().is_some(),
            })
        })
        .collect();
    to_json(&models)
}

/// The packets `edit` sends to `device` (hex, without report ID) when the device holds `settings` (JSON with the
/// settings dataclass fields): an edit built on a value read first (surface, lift-off, DPI stages) is built on
/// them, as Apply builds it on the read it makes just before (Show bytes). Without `settings` such an edit gives
/// `None`, every other one its packets: building the change checks its values either way.
pub fn planned_with(
    sessions: &Sessions,
    device: &str,
    edit: &str,
    settings: Option<&str>,
) -> Result<Option<Vec<String>>, Error> {
    let caps = caps_of(sessions, device)?;
    let change = edit_of(edit)?.change(caps)?;
    let commands = match (change.fixed_commands(), settings) {
        (Some(commands), _) => commands.to_vec(),
        (None, None) => return Ok(None),
        (None, Some(settings)) => {
            let model = sessions
                .registry()
                .by_id(device)
                .ok_or_else(|| failed(format!("unknown device {device}")))?;
            let settings = match model.kind() {
                Kind::Mouse => Settings::Mouse(serde_json::from_str(settings).map_err(failed)?),
                Kind::Keyboard => Settings::Keyboard(serde_json::from_str(settings).map_err(failed)?),
            };
            change.commands(&change.extract(&settings))?
        }
    };
    Ok(Some(commands.iter().map(|c| hex::format(c)).collect()))
}

/// (position %, "rrggbb") per stop of a gradient preset or a custom `POS:RRGGBB,...` gradient, as JSON.
pub fn gradient_stops_with(sessions: &Sessions, device: &str, gradient: Option<&str>) -> Result<String, Error> {
    to_json(&lighting_of(sessions, device)?.gradient_stops(gradient)?)
}

/// The built-in key presets of `device` for the layout, as `[[name, {key id: "#rrggbb"}], ...]`.
pub fn builtin_key_presets_with(sessions: &Sessions, device: &str, iso: Option<bool>) -> Result<String, Error> {
    to_json(&presets::builtin_key_presets(per_key_of(sessions, device)?, iso))
}

/// Settings filled from replies the way a read fills them, without a device (`--demo` with protocol.json's
/// captures): `replies` is JSON `[[read name, payload hex], ...]`, each payload from the echoed command on.
pub fn parse_settings_with(
    sessions: &Sessions,
    device: &str,
    connection: &str,
    replies: &str,
) -> Result<String, Error> {
    let model = sessions
        .registry()
        .by_id(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let caps = caps_of(sessions, device)?;
    let replies: Vec<(String, String)> = serde_json::from_str(replies).map_err(failed)?;
    let mut settings = Settings::new(model.kind(), model.name(), connection);
    for (read, payload) in &replies {
        caps.parse(
            &mut settings,
            read,
            &hex::parse(payload).ok_or_else(|| failed(format!("not hex: {payload}")))?,
        );
    }
    to_json(&settings_json(&settings)?)
}

/// `command` as it goes out to `device` over `connection` (report ID, padded to the route's first report length),
/// built through the allowlist gate like every packet sent: Show bytes. Hex.
pub fn packet_with(sessions: &Sessions, device: &str, connection: &str, command: &str) -> Result<String, Error> {
    let connection: Connection = serde_json::from_value(Value::String(connection.into())).map_err(failed)?;
    let target = sessions
        .target(device, connection)
        .ok_or_else(|| failed(format!("{device} has no {} route", connection.as_str())))?;
    let length = *target
        .report_lengths
        .first()
        .ok_or_else(|| failed("a route without a length"))?;
    let command = hex::parse(command).ok_or_else(|| Error::Refused(format!("not hex: {command}")))?;
    Ok(hex::format(&sessions.packet(
        target.report_id,
        &command,
        length,
        true,
        device,
    )?))
}

/// A lighting value checked and normalised the way it is written (`value` holds the LightingValue fields; missing
/// options take the effect's defaults). Refused like the write would refuse it.
pub fn lighting_value_with(sessions: &Sessions, device: &str, value: &str) -> Result<String, Error> {
    let value: Value = serde_json::from_str(value).map_err(failed)?;
    let effect = value["effect"]
        .as_str()
        .ok_or_else(|| Error::Refused("a lighting value needs an effect".into()))?;
    let brightness = value["brightness"]
        .as_i64()
        .ok_or_else(|| Error::Refused("a lighting value needs a brightness".into()))?;
    let options: LightingOptions = serde_json::from_value(value.clone()).map_err(failed)?;
    to_json(&lighting_of(sessions, device)?.value(effect, brightness, &options)?)
}

/// The key presets of `device` as `[[name, {key id: "#rrggbb"}], ...]`: the saved ones, then the built-in ones
/// (a built-in name cannot be saved over, so it wins).
pub fn key_presets_with(
    sessions: &Sessions,
    device: &str,
    iso: Option<bool>,
    file: Option<&str>,
) -> Result<String, Error> {
    let per_key = per_key_of(sessions, device)?;
    let builtin = presets::builtin_key_presets(per_key, iso);
    let mut all: Vec<(String, presets::KeyPreset)> = presets::key_presets(file, per_key)
        .into_iter()
        .filter(|(name, _)| !builtin.iter().any(|(b, _)| b == name))
        .collect();
    all.extend(builtin);
    to_json(&all)
}

/// The presets file after saving `keys` (JSON `{key id: "#rrggbb"}`) as `name`.
pub fn save_key_preset_with(
    sessions: &Sessions,
    device: &str,
    name: &str,
    keys: &str,
    file: Option<&str>,
) -> Result<String, Error> {
    let keys: BTreeMap<String, String> = serde_json::from_str(keys).map_err(failed)?;
    let keys: BTreeMap<u8, String> = keys
        .into_iter()
        .map(|(k, c)| {
            k.parse::<u8>()
                .map(|k| (k, c))
                .map_err(|_| Error::Refused(format!("key id {k}")))
        })
        .collect::<Result<_, _>>()?;
    Ok(presets::save_key_preset(
        file,
        name,
        &keys,
        per_key_of(sessions, device)?,
    )?)
}

/// The remembered lighting of `profile` if the keyboard still runs `effect`, as JSON (`null`: none or stale).
pub fn remembered_lighting_with(
    sessions: &Sessions,
    device: &str,
    profile: Option<i64>,
    effect: Option<&str>,
    file: Option<&str>,
) -> Result<String, Error> {
    to_json(&lighting_memory::remembered(
        file,
        profile,
        effect,
        lighting_of(sessions, device)?,
    ))
}

/// What a firmware check's row shows: (ok | newer | update | unknown, short text).
pub fn firmware_status(check: &str) -> Result<(String, String), Error> {
    let check: firmware::Check = serde_json::from_str(check).map_err(failed)?;
    let (status, text) = firmware::status(&check);
    let kind = match status {
        firmware::Status::Ok => "ok",
        firmware::Status::Newer => "newer",
        firmware::Status::Update => "update",
        firmware::Status::Unknown => "unknown",
    };
    Ok((kind.into(), text.into()))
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

/// The choices the window offers for each capability of `device`, as JSON.
#[cfg(feature = "python")]
#[pyfunction]
fn options(device: String) -> PyResult<String> {
    Ok(options_with(sessions()?, &device)?)
}

/// Settings filled from `replies` (JSON `[[read, payload hex], ...]`) without a device: `--demo`.
#[cfg(feature = "python")]
#[pyfunction]
fn parse_settings(device: String, connection: String, replies: String) -> PyResult<String> {
    Ok(parse_settings_with(sessions()?, &device, &connection, &replies)?)
}

/// `command` (hex) framed for `device`'s route over `connection`, through the allowlist gate: Show bytes.
#[cfg(feature = "python")]
#[pyfunction]
fn packet(device: String, connection: String, command: String) -> PyResult<String> {
    Ok(packet_with(sessions()?, &device, &connection, &command)?)
}

/// A lighting value (JSON) checked and normalised as it would be written; a ValueError if it would be refused.
#[cfg(feature = "python")]
#[pyfunction]
fn lighting_value(device: String, value: String) -> PyResult<String> {
    Ok(lighting_value_with(sessions()?, &device, &value)?)
}

/// The key presets (saved, then built-in) as JSON `[[name, {key id: colour}], ...]`.
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, iso=None))]
fn key_presets(device: String, iso: Option<bool>) -> PyResult<String> {
    let file = squire_io::state::read_state_file(squire_io::state::KEY_PRESETS);
    Ok(key_presets_with(sessions()?, &device, iso, file.as_deref())?)
}

/// Save `keys` (JSON `{key id: colour}`) as preset `name`; a ValueError for a missing or built-in name.
#[cfg(feature = "python")]
#[pyfunction]
fn save_key_preset(device: String, name: String, keys: String) -> PyResult<()> {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let text = save_key_preset_with(
        sessions()?,
        &device,
        &name,
        &keys,
        read_state_file(KEY_PRESETS).as_deref(),
    )?;
    write_state_file(KEY_PRESETS, &text).map_err(|e| PyErr::from(failed(e)))
}

/// Delete preset `name`; False if there was none.
#[cfg(feature = "python")]
#[pyfunction]
fn delete_key_preset(device: String, name: String) -> PyResult<bool> {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let per_key = per_key_of(sessions()?, &device)?;
    match presets::delete_key_preset(read_state_file(KEY_PRESETS).as_deref(), &name, per_key) {
        Some(text) => write_state_file(KEY_PRESETS, &text)
            .map(|()| true)
            .map_err(|e| PyErr::from(failed(e))),
        None => Ok(false),
    }
}

/// The lighting Squire last saved to `profile` if the keyboard still runs `effect` (JSON, `null` if none).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, profile, effect))]
fn remembered_lighting(device: String, profile: Option<i64>, effect: Option<String>) -> PyResult<String> {
    let file = squire_io::state::read_state_file(squire_io::state::KEYBOARD_LIGHTING);
    Ok(remembered_lighting_with(
        sessions()?,
        &device,
        profile,
        effect.as_deref(),
        file.as_deref(),
    )?)
}

/// Remember `value` (a lighting value, JSON) as what `profile` was saved with.
#[cfg(feature = "python")]
#[pyfunction]
fn remember_lighting(device: String, profile: i64, value: String) -> PyResult<()> {
    use squire_io::state::{read_state_file, write_state_file, KEYBOARD_LIGHTING};
    let value: squire_core::capabilities::kb_lighting::LightingValue =
        serde_json::from_str(&lighting_value_with(sessions()?, &device, &value)?)
            .map_err(|e| PyErr::from(failed(e)))?;
    let text = lighting_memory::remember(read_state_file(KEYBOARD_LIGHTING).as_deref(), profile, &value);
    write_state_file(KEYBOARD_LIGHTING, &text).map_err(|e| PyErr::from(failed(e)))
}

/// The low-battery rule on one poll (JSON list of Battery fields): `[(device, title, body), ...]` to show now,
/// with notified.json updated (the tray shows them through its own notifier).
#[cfg(feature = "python")]
#[pyfunction]
fn low_battery(batteries: String) -> PyResult<Vec<(String, String, String)>> {
    let batteries: Vec<Battery> = serde_json::from_str(&batteries).map_err(|e| PyErr::from(failed(e)))?;
    Ok(squire_io::notify::low_battery(&batteries)
        .into_iter()
        .map(|n| (n.device, n.title, n.body))
        .collect())
}

/// The device models (JSON, see `devices_with`).
#[cfg(feature = "python")]
#[pyfunction]
fn devices() -> PyResult<String> {
    Ok(devices_with(sessions()?)?)
}

/// The packets an edit sends when the device holds `settings` (JSON); None for an edit built on a read when no
/// settings are given. Show bytes, and the check of a change's values when it is built.
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, edit, settings=None))]
fn planned(device: String, edit: String, settings: Option<String>) -> PyResult<Option<Vec<String>>> {
    Ok(planned_with(sessions()?, &device, &edit, settings.as_deref())?)
}

/// A gradient's stops (JSON `[[position, "rrggbb"], ...]`).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, gradient=None))]
fn gradient_stops(device: String, gradient: Option<String>) -> PyResult<String> {
    Ok(gradient_stops_with(sessions()?, &device, gradient.as_deref())?)
}

/// The built-in key presets for a layout (JSON).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, iso=None))]
fn builtin_key_presets(device: String, iso: Option<bool>) -> PyResult<String> {
    Ok(builtin_key_presets_with(sessions()?, &device, iso)?)
}

/// A desktop notification (notify-send).
#[cfg(feature = "python")]
#[pyfunction]
fn send_notification(title: String, body: String) {
    squire_io::notify::send_notification(&title, &body);
}

/// One firmware check, recorded in firmware.json: JSON `{"checks": [...], "notices": [[device, title, body], ...]}`
/// (the updates to notify now). A RuntimeError if the request failed (the attempt is recorded).
#[cfg(feature = "python")]
#[pyfunction]
fn firmware_run(py: Python<'_>) -> PyResult<String> {
    py.detach(|| {
        let sessions = sessions()?;
        let transport = squire_io::system().map_err(failed)?;
        let (checks, fresh) = squire_io::firmware::run(
            sessions,
            transport.as_ref(),
            squire_io::firmware::now(),
            &squire_io::net::fetch_gearlink,
        )
        .map_err(failed)?;
        let notices: Vec<(String, String, String)> = fresh
            .iter()
            .map(|c| {
                let (title, body) = firmware::notice(c);
                (c.device.clone(), title, body)
            })
            .collect();
        to_json(&serde_json::json!({"checks": checks, "notices": notices}))
    })
    .map_err(PyErr::from)
}

/// firmware.json's data as JSON (`{}` without a file).
#[cfg(feature = "python")]
#[pyfunction]
fn firmware_state() -> PyResult<String> {
    Ok(to_json(&squire_io::firmware::load_state())?)
}

/// Turn the daily firmware check on or off.
#[cfg(feature = "python")]
#[pyfunction]
fn set_firmware_daily(enabled: bool) {
    squire_io::firmware::set_daily(enabled);
}

/// Whether the daily check is due at `now` (seconds since 1970) by firmware.json's times.
#[cfg(feature = "python")]
#[pyfunction]
fn firmware_due(now: f64) -> bool {
    let state = squire_io::firmware::load_state();
    firmware::is_due(
        state.get("checked").and_then(Value::as_f64),
        state.get("attempted").and_then(Value::as_f64),
        now,
    )
}

/// What a firmware row shows for one check (JSON): (ok | newer | update | unknown, short text).
#[cfg(feature = "python")]
#[pyfunction(name = "firmware_status")]
fn firmware_status_py(check: String) -> PyResult<(String, String)> {
    Ok(firmware_status(&check)?)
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
    m.add_function(wrap_pyfunction!(options, m)?)?;
    m.add_function(wrap_pyfunction!(parse_settings, m)?)?;
    m.add_function(wrap_pyfunction!(packet, m)?)?;
    m.add_function(wrap_pyfunction!(lighting_value, m)?)?;
    m.add_function(wrap_pyfunction!(key_presets, m)?)?;
    m.add_function(wrap_pyfunction!(save_key_preset, m)?)?;
    m.add_function(wrap_pyfunction!(delete_key_preset, m)?)?;
    m.add_function(wrap_pyfunction!(remembered_lighting, m)?)?;
    m.add_function(wrap_pyfunction!(remember_lighting, m)?)?;
    m.add_function(wrap_pyfunction!(low_battery, m)?)?;
    m.add_function(wrap_pyfunction!(devices, m)?)?;
    m.add_function(wrap_pyfunction!(planned, m)?)?;
    m.add_function(wrap_pyfunction!(gradient_stops, m)?)?;
    m.add_function(wrap_pyfunction!(builtin_key_presets, m)?)?;
    m.add_function(wrap_pyfunction!(send_notification, m)?)?;
    m.add_function(wrap_pyfunction!(firmware_run, m)?)?;
    m.add_function(wrap_pyfunction!(firmware_state, m)?)?;
    m.add_function(wrap_pyfunction!(set_firmware_daily, m)?)?;
    m.add_function(wrap_pyfunction!(firmware_due, m)?)?;
    m.add_function(wrap_pyfunction!(firmware_status_py, m)?)?;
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

    /// The demo parse fills the settings exactly as a read of the same replies does (apart from `raw`).
    #[test]
    fn parse_settings_equals_a_read() {
        let s = sessions().unwrap();
        for (device, kind, section) in [
            (MOUSE, "mouse", "mouse_settings"),
            (KEYBOARD, "keyboard", "keyboard_settings"),
        ] {
            let mut read: Value =
                serde_json::from_str(&read_settings_with(s, &omni(kind, section), device).unwrap()).unwrap();
            let replies: Vec<(String, String)> = read["raw"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, hex)| (name.clone(), hex.as_str().unwrap().to_owned()))
                .collect();
            let replies = serde_json::to_string(&replies).unwrap();
            let mut parsed: Value =
                serde_json::from_str(&parse_settings_with(s, device, "omni", &replies).unwrap()).unwrap();
            read["raw"] = json!({});
            parsed["raw"] = json!({});
            assert_eq!(parsed, read, "{device}");
        }
    }

    /// Show bytes frames through the allowlist gate: the route's report ID and length; a refused command is refused.
    #[test]
    fn packet_is_framed_for_the_route() {
        let s = sessions().unwrap();
        let omni_packet = packet_with(s, MOUSE, "omni", "51 31 04 00 03").unwrap();
        assert!(omni_packet.starts_with("03 51 31 04 00 03 00"), "{omni_packet}");
        assert_eq!(omni_packet.split(' ').count(), 64);
        let wired = packet_with(s, MOUSE, "wired", "51 31 04 00 03").unwrap();
        assert!(wired.starts_with("00 51 31 04 00 03"), "{wired}");
        assert!(matches!(packet_with(s, MOUSE, "omni", "50 02"), Err(Error::Refused(_))));
    }

    /// The lighting check normalises like the write and refuses what the write refuses.
    #[test]
    fn lighting_values() {
        let s = sessions().unwrap();
        let value: Value = serde_json::from_str(
            &lighting_value_with(
                s,
                KEYBOARD,
                r##"{"effect": "breathing", "brightness": 60, "color": "#00FF00"}"##,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(value["color"], "#00ff00");
        assert_eq!(value["speed"], "normal", "the effect's default speed");
        assert!(matches!(
            lighting_value_with(s, KEYBOARD, r#"{"effect": "lava", "brightness": 60}"#),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            lighting_value_with(s, MOUSE, r#"{"effect": "static", "brightness": 60}"#),
            Err(Error::Refused(_))
        ));
    }

    /// Saved presets come first, the built-in ones after; a saved preset can be read back.
    #[test]
    fn presets_saved_then_builtin() {
        let s = sessions().unwrap();
        let file = save_key_preset_with(s, KEYBOARD, "mine", r##"{"9": "#ff0000"}"##, None).unwrap();
        let all: Vec<(String, Value)> =
            serde_json::from_str(&key_presets_with(s, KEYBOARD, Some(true), Some(&file)).unwrap()).unwrap();
        assert_eq!(all[0].0, "mine");
        assert_eq!(all[0].1, json!({"9": "#ff0000"}));
        assert!(all.len() > 1, "the built-in presets follow");
        assert!(matches!(
            save_key_preset_with(s, KEYBOARD, &all[1].0, r##"{"9": "#ff0000"}"##, None),
            Err(Error::Refused(_))
        ));
    }

    /// The models in devices.json's order with their capability names; the firmware source only where known.
    #[test]
    fn devices_are_the_models() {
        let models: Vec<Value> = serde_json::from_str(&devices_with(sessions().unwrap()).unwrap()).unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, [KEYBOARD, MOUSE]);
        assert_eq!(models[1]["kind"], "mouse");
        assert!(models[1]["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("led_zones")));
        assert_eq!(
            (
                models[0]["firmware_source"].clone(),
                models[1]["firmware_source"].clone()
            ),
            (json!(false), json!(true))
        );
    }

    /// Show bytes: a fixed edit has its packets without settings; one built on a read needs them and takes the
    /// surface it finds there; a refused value is refused when the change is built.
    #[test]
    fn planned_packets() {
        let s = sessions().unwrap();
        assert_eq!(
            planned_with(s, MOUSE, r#"{"kind": "polling", "hz": 500}"#, None).unwrap(),
            Some(vec!["51 31 04 00 02".to_owned()])
        );
        let liftoff = r#"{"kind": "liftoff", "liftoff": "high"}"#;
        assert_eq!(planned_with(s, MOUSE, liftoff, None).unwrap(), None);
        let mut on_balteus: Value =
            serde_json::from_str(&parse_settings_with(s, MOUSE, "omni", "[]").unwrap()).unwrap();
        on_balteus["surface_id"] = json!(11);
        on_balteus["surface_params"] = json!("1a 32 20");
        on_balteus["liftoff"] = json!("low");
        let on_balteus = on_balteus.to_string();
        assert_eq!(
            planned_with(s, MOUSE, liftoff, Some(&on_balteus)).unwrap(),
            Some(vec!["51 35 00 00 0b 01 00 1a 32 20".to_owned()])
        );
        assert!(matches!(
            planned_with(s, MOUSE, r#"{"kind": "polling", "hz": 333}"#, None),
            Err(Error::Refused(_))
        ));
    }

    /// A preset's stops and a custom gradient's; a malformed one is refused.
    #[test]
    fn gradient_stops_of_presets_and_custom() {
        let s = sessions().unwrap();
        assert_eq!(
            gradient_stops_with(s, KEYBOARD, Some("red")).unwrap(),
            r#"[[14,"ff0029"],[100,"ff0029"]]"#
        );
        assert_eq!(
            gradient_stops_with(s, KEYBOARD, Some("10:FF0000,100:00ff00")).unwrap(),
            r#"[[10,"ff0000"],[100,"00ff00"]]"#
        );
        assert!(matches!(
            gradient_stops_with(s, KEYBOARD, Some("10:ff0000")),
            Err(Error::Refused(_))
        ));
    }

    /// The built-in presets alone: the same names key_presets lists after the saved ones.
    #[test]
    fn builtin_presets_alone() {
        let s = sessions().unwrap();
        let builtin: Vec<(String, Value)> =
            serde_json::from_str(&builtin_key_presets_with(s, KEYBOARD, Some(true)).unwrap()).unwrap();
        let all: Vec<(String, Value)> =
            serde_json::from_str(&key_presets_with(s, KEYBOARD, Some(true), None).unwrap()).unwrap();
        assert_eq!(builtin, all);
        assert!(builtin.iter().any(|(name, _)| name == "Fixed rainbow"));
    }

    /// The module's version is the product version.
    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    // --- a fake Omni answering with protocol.json's captures (squire-core's testing feature) ---------------------

    use squire_core::testing::FakeOmni;

    /// The Omni with `device` (keyboard | mouse) on it: its battery capture and every capture of `section`.
    fn omni(device: &str, section: &str) -> FakeOmni {
        FakeOmni::with(&[(device, section)])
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
        let sent = device.sent();
        assert_eq!(sent.last().unwrap()[..3], [0x03, 0x50, 0x03], "the save goes last");
    }

    /// A refused edit sends nothing.
    #[test]
    fn refused_write_sends_nothing() {
        let s = sessions().unwrap();
        let device = omni("mouse", "mouse_settings");
        let result = write_with(s, &device, MOUSE, r#"{"kind": "polling", "hz": 999}"#, true);
        assert!(matches!(result, Err(Error::Refused(_))));
        assert!(device.sent().is_empty());
    }
}
