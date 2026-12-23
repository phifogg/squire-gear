//! One firmware check with its state (docs: CLAUDE.md, Network): the installed versions read from the devices
//! (settings reads, read-only), one request to Gear Link, the result recorded in the state folder's firmware.json.
//! Shared by the CLI (`--check-firmware`), the Linux tray's daily check and the settings window's button.

use serde_json::{Map, Value};
use squire_core::firmware::{self, Check, Installed};
use squire_core::session::Sessions;
use squire_core::transport::Transport;

use crate::state::{read_state_file, write_state_file, FIRMWARE};

/// firmware.json's data; empty if the file is missing or not an object.
pub fn load_state() -> Map<String, Value> {
    read_state_file(FIRMWARE)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(state: &Map<String, Value>) {
    let _ = write_state_file(FIRMWARE, &serde_json::to_string_pretty(state).unwrap_or_default());
}

/// Turn the daily check on or off (the window writes it, the tray reads it before each tick).
pub fn set_daily(enabled: bool) {
    let mut state = load_state();
    state.insert("daily".into(), Value::Bool(enabled));
    save_state(&state);
}

/// Whether the daily check is switched on and due at `now` (read from firmware.json, for the trays' every tick).
pub fn daily_due(now: f64) -> bool {
    let state = load_state();
    let time = |key: &str| state.get(key).and_then(Value::as_f64);
    firmware::daily(&state) && firmware::is_due(time("checked"), time("attempted"), now)
}

/// Seconds since 1970, as the state file keeps its times.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// One check at `now`: returns (every check, the updates to notify now). The attempt is recorded either way, the
/// result only when an installed version was read; a failed request is an error after recording the attempt (the
/// next daily try then waits an hour). `fetch` is the request (`net::fetch_gearlink`; tests pass a stand-in).
pub fn run(
    sessions: &Sessions,
    transport: &dyn Transport,
    now: f64,
    fetch: &dyn Fn(&[u16]) -> Result<Value, String>,
) -> Result<(Vec<Check>, Vec<Check>), String> {
    let mut read_installed = |model: &str| {
        sessions
            .read_settings(transport, model)
            .map(|s| Installed::from(&s))
            .unwrap_or_default()
    };
    let result = firmware::check(sessions.registry(), &mut read_installed, fetch);
    let mut state = load_state();
    let fresh = firmware::record(&mut state, now, result.as_ref().ok().map(Vec::as_slice));
    // the window may have switched the daily check while this one ran
    state.insert("daily".into(), Value::Bool(firmware::daily(&load_state())));
    save_state(&state);
    result.map(|checks| (checks, fresh))
}
