//! The transport layer as the core sees it: something that lists HID devices and moves bytes. It knows nothing
//! about ASUS commands; the real ones (hidraw, hidapi) come in phase 4, the tests use a fake.
//!
//! The rules every transport keeps live here: only vendor-defined collections are opened (`enumerate_paths`), and
//! a read always has a timeout above zero (hidapi treats 0 as "block forever"), which the type of the timeout
//! guarantees.

use std::num::NonZeroU32;

/// How long a read waits for a reply.
pub const READ_TIMEOUT_MS: NonZeroU32 = NonZeroU32::new(400).unwrap();
/// How long a read waits while stale input is drained before a command.
pub const DRAIN_TIMEOUT_MS: NonZeroU32 = NonZeroU32::new(5).unwrap();
/// The first vendor-defined usage page: collections below it (keyboard, mouse, consumer) are never opened.
pub const VENDOR_USAGE_PAGE: u16 = 0xff00;

/// One HID collection as the operating system lists it (hidapi lists one entry per collection on macOS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// What `open` takes.
    pub path: String,
    /// USB vendor id.
    pub vendor_id: u16,
    /// USB product id.
    pub product_id: u16,
    /// The collection's usage page.
    pub usage_page: u16,
    /// USB interface number; `None` or -1 where the system does not say.
    pub interface: Option<i32>,
}

/// Why a device could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// No permission (Linux without the udev rule): reported as "no-access".
    PermissionDenied(String),
    /// Anything else.
    Other(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::PermissionDenied(e) | OpenError::Other(e) => f.write_str(e),
        }
    }
}

/// An opened HID collection. Dropping it closes it.
pub trait HidDevice {
    /// Write one report (report ID first); the number of bytes written, or why it failed.
    fn write(&mut self, data: &[u8]) -> Result<usize, String>;
    /// One input report, or empty after `timeout_ms` without one.
    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String>;
}

/// Lists and opens HID devices.
pub trait Transport {
    /// Every collection of a product (`vendor_id`, `product_id`).
    fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo>;
    /// Open one path.
    fn open(&self, path: &str) -> Result<Box<dyn HidDevice + '_>, OpenError>;
    /// Hold this while a session talks to a device, so sessions of several processes do not interleave (the real
    /// transports take the device lock file). The default holds nothing.
    fn lock(&self) -> Box<dyn std::any::Any> {
        Box::new(())
    }
}

/// The paths of a product's vendor-defined collections, once each, on the route's interface (`None` = any).
pub fn enumerate_paths(
    transport: &dyn Transport,
    vendor_id: u16,
    product_id: u16,
    interface: Option<u8>,
) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for info in transport.enumerate(vendor_id, product_id) {
        if info.usage_page < VENDOR_USAGE_PAGE {
            continue; // standard keyboard / mouse / consumer collections: never touch typing input
        }
        if let (Some(want), Some(have)) = (interface, info.interface) {
            if have != i32::from(want) && have != -1 {
                continue;
            }
        }
        if !paths.contains(&info.path) {
            paths.push(info.path);
        }
    }
    paths
}

/// Waits between tries; tests pass one that does not wait. `Send + Sync`, so sessions can be shared between
/// threads (the Mac app reads from a background queue).
pub trait Clock: Send + Sync {
    /// Wait this long.
    fn sleep(&self, duration: std::time::Duration);
}

/// The real clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn sleep(&self, duration: std::time::Duration) {
        std::thread::sleep(duration);
    }
}
