//! The hidapi crate (bundled C hidapi). Opens shared, not exclusive (`macos-shared-device`): another Squire process may hold the same device.
//! hidapi's macOS backend creates its own IOHIDDevice in every `open_path` and releases it in close, so the
//! "fresh device per query" rule holds as long as each query opens and drops its own `HidDevice`.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::time::Instant;

use hidapi::HidApi;

use crate::common::{Backend, Candidate, Target, MIN_VENDOR_PAGE, TIMEOUT, VENDOR_ID};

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
        // hidapi lists one entry per top-level collection; collections of one interface share the path.
        let mut by_path: BTreeMap<CString, (u16, Vec<u16>)> = BTreeMap::new();
        for d in self.api.device_list().filter(|d| d.vendor_id() == VENDOR_ID) {
            log.push(format!(
                "device pid={:04x} name={} page={:04x} path={}",
                d.product_id(),
                d.product_string().unwrap_or(""),
                d.usage_page(),
                d.path().to_string_lossy()
            ));
            by_path
                .entry(d.path().to_owned())
                .or_insert((d.product_id(), Vec::new()))
                .1
                .push(d.usage_page());
        }
        by_path
            .into_iter()
            // Every collection vendor-defined: one input collection in the interface rules it out, even next to
            // vendor pages.
            .filter(|(_, (_, pages))| pages.iter().all(|p| u32::from(*p) >= MIN_VENDOR_PAGE))
            .map(|(path, (pid, pages))| Candidate {
                pid,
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
