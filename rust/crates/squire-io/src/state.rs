//! Where Squire keeps its own files (notification state, remembered lighting, key presets, the device lock
//! fallback): the same folder as the Python and Swift apps.

use std::path::PathBuf;

/// Squire's own files. `SQUIRE_STATE_DIR` overrides it (tests set it to a temporary folder). Linux:
/// `$XDG_STATE_HOME/squire-gear` (default `~/.local/state/squire-gear`); macOS:
/// `~/Library/Application Support/squire-gear`.
pub fn state_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("SQUIRE_STATE_DIR") {
        return dir;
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
