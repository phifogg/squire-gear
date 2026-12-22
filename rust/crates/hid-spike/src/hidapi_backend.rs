//! The hidapi crate (bundled C hidapi). Opens shared, not exclusive: on macOS through `macos-shared-device`, on
//! Windows always (FILE_SHARE_READ | FILE_SHARE_WRITE), so another Squire process may hold the same device.
//! hidapi's macOS backend creates its own IOHIDDevice in every `open_path` and releases it in close, so the
//! "fresh device per query" rule holds as long as each query opens and drops its own `HidDevice`.
//! On macOS the collections of one interface share a path; on Windows each top-level collection has its own.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::time::Instant;

use hidapi::{DeviceInfo, HidApi};

use crate::common::{Backend, Candidate, Target, MIN_VENDOR_PAGE, TARGETS, TIMEOUT, VENDOR_ID};

pub struct HidApiBackend {
    api: HidApi,
}

impl HidApiBackend {
    pub fn new() -> Self {
        Self {
            api: HidApi::new().expect("hidapi init"),
        }
    }
}

impl Backend for HidApiBackend {
    type Device = CString;

    fn name(&self) -> &'static str {
        "hidapi"
    }

    fn list(&mut self, log: &mut Vec<String>) -> Vec<Candidate<Self::Device>> {
        if let Err(e) = self.api.refresh_devices() {
            log.push(format!("refresh: {e}"));
        }
        // hidapi lists one entry per top-level collection; on macOS collections of one interface share the path.
        let mut by_path: BTreeMap<CString, (u16, i32, Vec<u16>)> = BTreeMap::new();
        for d in self.api.device_list().filter(|d| d.vendor_id() == VENDOR_ID) {
            log.push(describe(d));
            by_path
                .entry(d.path().to_owned())
                .or_insert((d.product_id(), d.interface_number(), Vec::new()))
                .2
                .push(d.usage_page());
        }
        by_path
            .into_iter()
            // Every collection vendor-defined: one input collection in the interface rules it out, even next to
            // vendor pages.
            .filter(|(_, (_, _, pages))| pages.iter().all(|p| u32::from(*p) >= MIN_VENDOR_PAGE))
            .map(|(path, (pid, usb_interface, pages))| Candidate {
                pid,
                usb_interface,
                interface: path.to_string_lossy().into_owned(),
                label: format!("{} {pages:x?}", path.to_string_lossy()),
                device: path,
            })
            .collect()
    }

    fn query(
        &mut self,
        path: &Self::Device,
        target: &Target,
        done: &dyn Fn(&[Vec<u8>]) -> bool,
    ) -> Result<Vec<Vec<u8>>, String> {
        let device = self.api.open_path(path).map_err(|e| format!("open failed: {e}"))?;
        // Drop stale input, then write; hidapi takes the report ID (0 = unnumbered) as the first byte.
        let mut buf = [0u8; 65];
        while device.read_timeout(&mut buf, 1).map_err(|e| e.to_string())? > 0 {}
        device
            .write(&target.packet())
            .map_err(|e| format!("write failed: {e}"))?;
        let mut replies = Vec::new();
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline && !done(&replies) {
            // Never 0 or -1: a read without a timeout blocks forever.
            let n = device.read_timeout(&mut buf, 20).map_err(|e| e.to_string())?;
            if n > 0 {
                // hidapi drops the report ID of unnumbered reports and keeps it for numbered ones, like IOKit.
                replies.push(buf[..n].to_vec());
            }
        }
        Ok(replies)
    }
}

/// One line per HID entry: pid, USB interface, usage page and usage of its top-level collection, name, path.
fn describe(d: &DeviceInfo) -> String {
    format!(
        "device pid={:04x} iface={} page={:04x} usage={:04x} name={} path={}",
        d.product_id(),
        d.interface_number(),
        d.usage_page(),
        d.usage(),
        d.product_string().unwrap_or(""),
        d.path().to_string_lossy()
    )
}

/// `--list`: every HID entry of the vendor and whether a battery read would open it. Nothing is opened or sent.
pub fn list_all() {
    let api = HidApi::new().expect("hidapi init");
    let mut found = false;
    for d in api.device_list().filter(|d| d.vendor_id() == VENDOR_ID) {
        found = true;
        let vendor = u32::from(d.usage_page()) >= MIN_VENDOR_PAGE;
        let used = TARGETS
            .iter()
            .any(|t| t.pid == d.product_id() && (!cfg!(windows) || t.interface == d.interface_number()));
        let note = match (vendor, used) {
            (true, true) => "vendor, used",
            (true, false) => "vendor, other interface: never opened",
            (false, _) => "not vendor-defined: never opened",
        };
        println!("{}  [{note}]", describe(d));
    }
    if !found {
        println!("no HID device of vendor {VENDOR_ID:04x}");
    }
}
