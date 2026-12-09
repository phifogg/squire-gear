//! macOS: the hidapi crate (decided in spike B), opened shared (`macos-shared-device`) so another Squire process
//! may hold the same device. hidapi creates its own IOHIDDevice in every `open_path` and releases it when the
//! device is dropped, so the "fresh device per query" rule holds: each session opens and drops its own.
//!
//! hidapi lists one entry per top-level collection; the collections of one interface share a path. Every entry is
//! given the lowest usage page of its path, so a path that is not vendor-defined throughout is never opened.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CString;
use std::num::NonZeroU32;

use hidapi::HidApi;
use squire_core::transport::{DeviceInfo, HidDevice, OpenError, Transport};

use crate::lock::{default_path, DeviceLock};
use crate::{Listed, SystemTransport};

/// hidapi with the device lock.
pub struct HidApiTransport {
    api: RefCell<HidApi>,
}

impl HidApiTransport {
    /// Start hidapi.
    pub fn new() -> Result<Self, String> {
        // every lookup enumerates one vendor/product pair itself, so the full scan at start is skipped
        HidApi::disable_device_discovery();
        let api = HidApi::new().map_err(|e| format!("hidapi: {e}"))?;
        Ok(HidApiTransport { api: RefCell::new(api) })
    }

    /// (vendor id, product id, interface, usage page, usage, product string, path) of every collection.
    fn collections(&self, vendor_id: u16, product_id: u16) -> Vec<(u16, u16, i32, u16, u16, String, String)> {
        let mut api = self.api.borrow_mut();
        let _ = api.reset_devices();
        let _ = api.add_devices(vendor_id, product_id);
        api.device_list()
            .filter(|d| d.vendor_id() == vendor_id && (product_id == 0 || d.product_id() == product_id))
            .map(|d| {
                (
                    d.vendor_id(),
                    d.product_id(),
                    d.interface_number(),
                    d.usage_page(),
                    d.usage(),
                    d.product_string().unwrap_or("").to_owned(),
                    d.path().to_string_lossy().into_owned(),
                )
            })
            .collect()
    }
}

impl Transport for HidApiTransport {
    fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo> {
        let entries = self.collections(vendor_id, product_id);
        let mut lowest: HashMap<&str, u16> = HashMap::new();
        for e in &entries {
            let page = lowest.entry(e.6.as_str()).or_insert(e.3);
            *page = (*page).min(e.3);
        }
        entries
            .iter()
            .map(|e| DeviceInfo {
                path: e.6.clone(),
                vendor_id: e.0,
                product_id: e.1,
                usage_page: lowest[e.6.as_str()],
                interface: Some(e.2),
            })
            .collect()
    }

    fn open(&self, path: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
        let c_path = CString::new(path).map_err(|e| OpenError::Other(e.to_string()))?;
        self.api
            .borrow()
            .open_path(&c_path)
            .map(|device| Box::new(HidApiDevice { device }) as Box<dyn HidDevice>)
            .map_err(|e| OpenError::Other(e.to_string()))
    }

    fn lock(&self) -> Box<dyn std::any::Any> {
        Box::new(DeviceLock::acquire(&default_path()))
    }
}

impl SystemTransport for HidApiTransport {
    fn list(&self, vendor_id: u16) -> Vec<Listed> {
        self.collections(vendor_id, 0)
            .into_iter()
            .map(|e| Listed {
                product_id: e.1,
                interface: e.2,
                collections: None,
                usage_page: e.3,
                usage: e.4,
                name: e.5,
                path: e.6,
            })
            .collect()
    }
}

/// One open hidapi device; released when dropped.
struct HidApiDevice {
    device: hidapi::HidDevice,
}

impl HidDevice for HidApiDevice {
    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        // the report ID first, 0 for unnumbered reports (hidapi drops it then)
        self.device.write(data).map_err(|e| e.to_string())
    }

    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
        let mut buf = [0u8; 65];
        // never 0 or -1: hidapi treats those as "do not wait" and "block forever"
        let timeout = i32::try_from(timeout_ms.get()).unwrap_or(i32::MAX);
        let n = self.device.read_timeout(&mut buf, timeout).map_err(|e| e.to_string())?;
        Ok(buf[..n].to_vec())
    }
}
