//! One device session at a time across Squire processes (tray, settings window, CLI; Python, Swift and Rust):
//! an exclusive `flock` on the same file the Python `device_lock` and the Swift `DeviceLock` take.
//!
//! Each process gets its own copy of every reply, so this keeps request / reply pairs together; it is not about
//! safety. Best effort: if the lock file cannot be created, the session runs without it.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// The lock file: `$XDG_RUNTIME_DIR/squire-gear-device.lock`, else in the state folder.
pub fn default_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(crate::state::state_dir, PathBuf::from);
    dir.join("squire-gear-device.lock")
}

/// Held while a session talks to a device; dropping it releases the lock.
#[derive(Debug)]
pub struct DeviceLock {
    _file: Option<File>,
}

impl DeviceLock {
    /// Wait for the lock (a session takes about a second at most). Never fails: without a usable lock file the
    /// guard holds nothing.
    pub fn acquire(path: &Path) -> Self {
        let file = (|| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).ok()?;
            }
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(path)
                .ok()?;
            file.lock().ok()?;
            Some(file)
        })();
        DeviceLock { _file: file }
    }

    /// Whether the lock is held (false: the lock file was not usable).
    pub fn is_held(&self) -> bool {
        self._file.is_some()
    }
}
