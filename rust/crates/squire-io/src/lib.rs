//! What touches the operating system, kept out of `squire-core`: the HID transports (hidraw on Linux, the hidapi
//! crate on macOS and Windows), the device lock shared with the Python and Swift apps, BlueZ's battery levels via busctl, the
//! motherboard from DMI, Squire's state folder, desktop notifications and the firmware check's one web request.
//!
//! The transports keep the rules of every transport: only vendor-defined collections are opened (a path whose
//! collections are not all vendor-defined is listed with its lowest usage page, so `enumerate_paths` skips it),
//! and reads always wait a bounded time.
#![warn(missing_docs)]

pub mod bluez;
pub mod board;
pub mod descriptor;
pub mod firmware;
#[cfg(any(target_os = "macos", windows))]
pub mod hidapi_backend;
#[cfg(target_os = "linux")]
pub mod hidraw;
pub mod lock;
pub mod net;
pub mod notify;
pub mod state;
pub mod windows_bt;

use squire_core::transport::Transport;

/// One HID collection (macOS) or node (Linux) as `--list` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// USB product id.
    pub product_id: u16,
    /// USB interface number (-1 when unknown).
    pub interface: i32,
    /// Linux: (usage page, usage) of every top-level collection of the node.
    pub collections: Option<Vec<(u16, u16)>>,
    /// macOS: the collection's usage page.
    pub usage_page: u16,
    /// macOS: the collection's usage.
    pub usage: u16,
    /// The product string.
    pub name: String,
    /// The path the transport opens.
    pub path: String,
}

/// A transport of this system that can also list what it sees (`--list`).
pub trait SystemTransport: Transport {
    /// Every HID collection or node of `vendor_id`, any product. Sends nothing.
    fn list(&self, vendor_id: u16) -> Vec<Listed>;
}

/// The HID transport of this system: hidraw on Linux, hidapi on macOS.
#[cfg(target_os = "linux")]
pub fn system() -> Result<Box<dyn SystemTransport>, String> {
    Ok(Box::new(hidraw::Hidraw::system()))
}

/// The HID transport of this system: hidraw on Linux, hidapi on macOS and Windows.
#[cfg(any(target_os = "macos", windows))]
pub fn system() -> Result<Box<dyn SystemTransport>, String> {
    Ok(Box::new(hidapi_backend::HidApiTransport::new()?))
}

/// The HID transport of this system: none here (Squire runs on Linux, macOS and Windows).
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn system() -> Result<Box<dyn SystemTransport>, String> {
    Err("no HID transport on this system (Linux, macOS and Windows only)".into())
}

/// Python's `str(OSError)` for an I/O error on `path`: `[Errno 13] Permission denied: '/dev/hidraw9'`, so
/// `--json` (the `raw` of a no-access battery) and `--debug` read as before.
pub fn os_error_text(error: &std::io::Error, path: &str) -> String {
    match error.raw_os_error() {
        Some(code) => {
            let text = std::io::Error::from_raw_os_error(code).to_string();
            let text = text.split(" (os error").next().unwrap_or(&text).to_owned();
            format!("[Errno {code}] {text}: {}", squire_core::text::quote(path))
        }
        None => error.to_string(),
    }
}
