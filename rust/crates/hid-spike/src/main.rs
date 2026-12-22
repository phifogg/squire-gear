//! Spike B (docs/rust-core.md): reads the battery of the keyboard and the mouse through two macOS HID backends,
//! to choose the one the Rust core uses on the Mac. Spike W-B (docs/windows.md): the hidapi backend on Windows.
//!
//! - `iokit`: own calls into IOKit (objc2-io-kit), structured so that the device list comes
//!   from an IOHIDManager that is never opened, and every query creates, opens, uses and releases its own
//!   IOHIDDevice, so no input-report callback can outlive the query.
//! - `hidapi`: the hidapi crate (bundled C hidapi, shared instead of exclusive access).
//!
//! Only the two battery reads of the bundled models are sent, only to vendor-defined collections, every wait is
//! bounded and each read cycle holds the shared device lock file.
//!
//! Usage: `hid-spike [--backend iokit|hidapi] [--repeat N] [--pause MS] [--debug]`, or `hid-spike --list` (every
//! HID entry of the vendor, nothing opened or sent). Default backend: iokit on macOS, hidapi on Windows.

#[cfg(any(target_os = "macos", windows))]
mod common;
#[cfg(any(target_os = "macos", windows))]
mod hidapi_backend;
#[cfg(target_os = "macos")]
mod iokit;

#[cfg(any(target_os = "macos", windows))]
fn main() {
    common::run(std::env::args().skip(1).collect());
}

#[cfg(not(any(target_os = "macos", windows)))]
fn main() {
    eprintln!("hid-spike compares HID backends of macOS and Windows; nothing to do on this platform.");
}
