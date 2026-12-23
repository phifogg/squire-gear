//! Where Squire keeps its own files (notification state, remembered lighting, key presets, accepted untested
//! models, the device lock fallback): the same folder as the Python and Swift apps.

use std::path::PathBuf;

/// Squire's own files. `SQUIRE_STATE_DIR` overrides it (tests set it to a temporary folder). Linux:
/// `$XDG_STATE_HOME/squire-gear` (default `~/.local/state/squire-gear`); macOS:
/// `~/Library/Application Support/squire-gear`; Windows: `%LOCALAPPDATA%\squire-gear` (Windows sets no `HOME`).
pub fn state_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("SQUIRE_STATE_DIR") {
        return dir;
    }
    if cfg!(windows) {
        return var("LOCALAPPDATA").unwrap_or_default().join("squire-gear");
    }
    let home = var("HOME").unwrap_or_default();
    if cfg!(target_os = "linux") {
        var("XDG_STATE_HOME")
            .unwrap_or_else(|| home.join(".local").join("state"))
            .join("squire-gear")
    } else {
        home.join("Library").join("Application Support").join("squire-gear")
    }
}

/// The text of a file in the state folder; `None` if it is missing or unreadable (callers treat both as "no file").
pub fn read_state_file(name: &str) -> Option<String> {
    std::fs::read_to_string(state_dir().join(name)).ok()
}

/// Write a file in the state folder, creating the folder first. Written to a temporary file and renamed, so a
/// reader (the tray, the window) never sees half a file.
pub fn write_state_file(name: &str, text: &str) -> std::io::Result<()> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, dir.join(name))
}

/// The notification state: `{"model id": true}` for each device told about its low battery.
pub const NOTIFIED: &str = "notified.json";
/// The firmware check: the daily switch, the last attempt and result, the updates already notified.
pub const FIRMWARE: &str = "firmware.json";
/// The keyboard lighting Squire last saved, per profile (the keyboard cannot report its colour).
pub const KEYBOARD_LIGHTING: &str = "keyboard-lighting.json";
/// The key presets people saved.
pub const KEY_PRESETS: &str = "keyboard-keys.json";
/// The models whose untested writes the user accepted (squire_core::acceptance).
pub const UNTESTED: &str = "untested.json";
/// The device report's write log (squire_core::report).
pub const DEVICE_REPORT: &str = "device-report.json";

/// Accept, in `sessions`, every model the state folder's `untested.json` accepts.
pub fn load_accepted(sessions: &squire_core::session::Sessions) {
    for id in squire_core::acceptance::accepted(read_state_file(UNTESTED).as_deref()) {
        sessions.accept_untested(&id);
    }
}

/// The user accepted untested writes for `device`: in `sessions` now, and in `untested.json` for the next runs.
pub fn remember_accepted(sessions: &squire_core::session::Sessions, device: &str) -> std::io::Result<()> {
    sessions.accept_untested(device);
    let text = squire_core::acceptance::accept(read_state_file(UNTESTED).as_deref(), device);
    write_state_file(UNTESTED, &text)
}

/// The device report's log keeper for `Sessions::with_write_note`: adds each write to `device-report.json`. A file
/// that cannot be written loses the note, never the write.
pub fn write_note() -> squire_core::session::WriteNote {
    std::sync::Arc::new(|device: &str, result: &squire_core::session::WriteResult| {
        let Some(feature) = result.feature.as_deref() else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let log = read_state_file(DEVICE_REPORT);
        let text = squire_core::report::note_write(
            log.as_deref(),
            device,
            feature,
            result,
            &squire_core::report::date_of(now),
        );
        let _ = write_state_file(DEVICE_REPORT, &text);
    })
}
