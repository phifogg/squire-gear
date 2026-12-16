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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[cfg(feature = "python")]
use pyo3::exceptions::{PyRuntimeError, PyValueError};
#[cfg(feature = "python")]
use pyo3::prelude::*;
#[cfg(feature = "python")]
use serde_json::Value;
pub use squire_core::api::*;
use squire_core::battery::Battery;
use squire_core::bluez::parse_bluez_objects;
use squire_core::registry::Registry;
use squire_core::session::Sessions;
#[cfg(feature = "python")]
use squire_core::{firmware, lighting_memory, presets};

/// `set_debug(True)`: the sessions' log lines (paths, packets, replies) go to stderr, like squirelib's `debug=True`.
static DEBUG: AtomicBool = AtomicBool::new(false);

/// A core error as Python sees it: `ValueError` for a refusal, `RuntimeError` for anything else.
#[cfg(feature = "python")]
fn py_err(e: Error) -> PyErr {
    match e {
        Error::Refused(m) => PyValueError::new_err(m),
        Error::Failed(m) => PyRuntimeError::new_err(m),
    }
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

/// The sessions, a Python exception if they could not be made.
#[cfg(feature = "python")]
fn py_sessions() -> PyResult<&'static Sessions> {
    sessions().map_err(py_err)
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
    Ok(py_sessions()?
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
    .map_err(py_err)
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
    .map_err(py_err)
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
    .map_err(py_err)
}

/// The packets `edit` sends to `device`, without a device (tests compare them with squirelib's).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, edit, before=None))]
fn commands(device: String, edit: String, before: Option<String>) -> PyResult<Vec<String>> {
    commands_with(py_sessions()?, &device, &edit, before.as_deref()).map_err(py_err)
}

/// Gear Link's answer for these cable pids, as JSON text (squirelib.firmware parses it).
#[cfg(feature = "python")]
#[pyfunction]
fn fetch_gearlink(py: Python<'_>, pids: Vec<u16>) -> PyResult<String> {
    py.detach(|| {
        let body = squire_io::net::fetch_gearlink(&pids).map_err(failed)?;
        to_json(&body)
    })
    .map_err(py_err)
}

/// The choices the window offers for each capability of `device`, as JSON.
#[cfg(feature = "python")]
#[pyfunction]
fn options(device: String) -> PyResult<String> {
    options_with(py_sessions()?, &device).map_err(py_err)
}

/// Settings filled from `replies` (JSON `[[read, payload hex], ...]`) without a device: `--demo`.
#[cfg(feature = "python")]
#[pyfunction]
fn parse_settings(device: String, connection: String, replies: String) -> PyResult<String> {
    parse_settings_with(py_sessions()?, &device, &connection, &replies).map_err(py_err)
}

/// `command` (hex) framed for `device`'s route over `connection`, through the allowlist gate: Show bytes.
#[cfg(feature = "python")]
#[pyfunction]
fn packet(device: String, connection: String, command: String) -> PyResult<String> {
    packet_with(py_sessions()?, &device, &connection, &command).map_err(py_err)
}

/// A lighting value (JSON) checked and normalised as it would be written; a ValueError if it would be refused.
#[cfg(feature = "python")]
#[pyfunction]
fn lighting_value(device: String, value: String) -> PyResult<String> {
    lighting_value_with(py_sessions()?, &device, &value).map_err(py_err)
}

/// The key presets (saved, then built-in) as JSON `[[name, {key id: colour}], ...]`.
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, iso=None))]
fn key_presets(device: String, iso: Option<bool>) -> PyResult<String> {
    let file = squire_io::state::read_state_file(squire_io::state::KEY_PRESETS);
    key_presets_with(py_sessions()?, &device, iso, file.as_deref()).map_err(py_err)
}

/// Save `keys` (JSON `{key id: colour}`) as preset `name`; a ValueError for a missing or built-in name.
#[cfg(feature = "python")]
#[pyfunction]
fn save_key_preset(device: String, name: String, keys: String) -> PyResult<()> {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let text = save_key_preset_with(
        py_sessions()?,
        &device,
        &name,
        &keys,
        read_state_file(KEY_PRESETS).as_deref(),
    )
    .map_err(py_err)?;
    write_state_file(KEY_PRESETS, &text).map_err(|e| py_err(failed(e)))
}

/// Delete preset `name`; False if there was none.
#[cfg(feature = "python")]
#[pyfunction]
fn delete_key_preset(device: String, name: String) -> PyResult<bool> {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let per_key = per_key_of(py_sessions()?, &device).map_err(py_err)?;
    match presets::delete_key_preset(read_state_file(KEY_PRESETS).as_deref(), &name, per_key) {
        Some(text) => write_state_file(KEY_PRESETS, &text)
            .map(|()| true)
            .map_err(|e| py_err(failed(e))),
        None => Ok(false),
    }
}

/// The lighting Squire last saved to `profile` if the keyboard still runs `effect` (JSON, `null` if none).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, profile, effect))]
fn remembered_lighting(device: String, profile: Option<i64>, effect: Option<String>) -> PyResult<String> {
    let file = squire_io::state::read_state_file(squire_io::state::KEYBOARD_LIGHTING);
    remembered_lighting_with(py_sessions()?, &device, profile, effect.as_deref(), file.as_deref()).map_err(py_err)
}

/// Remember `value` (a lighting value, JSON) as what `profile` was saved with.
#[cfg(feature = "python")]
#[pyfunction]
fn remember_lighting(device: String, profile: i64, value: String) -> PyResult<()> {
    use squire_io::state::{read_state_file, write_state_file, KEYBOARD_LIGHTING};
    let value: squire_core::capabilities::kb_lighting::LightingValue =
        serde_json::from_str(&lighting_value_with(py_sessions()?, &device, &value).map_err(py_err)?)
            .map_err(|e| py_err(failed(e)))?;
    let text = lighting_memory::remember(read_state_file(KEYBOARD_LIGHTING).as_deref(), profile, &value);
    write_state_file(KEYBOARD_LIGHTING, &text).map_err(|e| py_err(failed(e)))
}

/// The low-battery rule on one poll (JSON list of Battery fields): `[(device, title, body), ...]` to show now,
/// with notified.json updated (the tray shows them through its own notifier).
#[cfg(feature = "python")]
#[pyfunction]
fn low_battery(batteries: String) -> PyResult<Vec<(String, String, String)>> {
    let batteries: Vec<Battery> = serde_json::from_str(&batteries).map_err(|e| py_err(failed(e)))?;
    Ok(squire_io::notify::low_battery(&batteries)
        .into_iter()
        .map(|n| (n.device, n.title, n.body))
        .collect())
}

/// The device models (JSON, see `devices_with`).
#[cfg(feature = "python")]
#[pyfunction]
fn devices() -> PyResult<String> {
    devices_with(py_sessions()?).map_err(py_err)
}

/// The packets an edit sends when the device holds `settings` (JSON); None for an edit built on a read when no
/// settings are given. Show bytes, and the check of a change's values when it is built.
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, edit, settings=None))]
fn planned(device: String, edit: String, settings: Option<String>) -> PyResult<Option<Vec<String>>> {
    planned_with(py_sessions()?, &device, &edit, settings.as_deref()).map_err(py_err)
}

/// A gradient's stops (JSON `[[position, "rrggbb"], ...]`).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, gradient=None))]
fn gradient_stops(device: String, gradient: Option<String>) -> PyResult<String> {
    gradient_stops_with(py_sessions()?, &device, gradient.as_deref()).map_err(py_err)
}

/// The built-in key presets for a layout (JSON).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (device, iso=None))]
fn builtin_key_presets(device: String, iso: Option<bool>) -> PyResult<String> {
    builtin_key_presets_with(py_sessions()?, &device, iso).map_err(py_err)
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
    .map_err(py_err)
}

/// firmware.json's data as JSON (`{}` without a file).
#[cfg(feature = "python")]
#[pyfunction]
fn firmware_state() -> PyResult<String> {
    to_json(&squire_io::firmware::load_state()).map_err(py_err)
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
    firmware_status(&check).map_err(py_err)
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
    use super::*;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
