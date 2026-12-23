//! A fake Omni receiver answering with protocol.json's captures, for the tests of the crates built on squire-core
//! (feature `testing`: squire-cli turns it on for its tests only).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroU32;

use serde_json::Value;

use crate::hex;
use crate::transport::{DeviceInfo, HidDevice, OpenError, Transport, DRAIN_TIMEOUT_MS};

/// protocol.json, the captures every test reads.
pub fn protocol() -> Value {
    serde_json::from_str(include_str!("../../../../protocol.json")).expect("protocol.json parses")
}

/// The Omni's vendor interface (pid 1ace, interface 2): a packet gets the first reply echoing its report ID and
/// first three command bytes; a write (51) or save (50) without one is echoed. The receiver's pair list read
/// (`01 a0`) gets the owner's capture (both devices paired). Every packet sent is kept.
pub struct FakeOmni {
    replies: Vec<Vec<u8>>,
    pair_list: Vec<u8>,
    sent: RefCell<Vec<Vec<u8>>>,
}

/// protocol.json's capture of the owner's Omni pair list (report ID first).
pub fn pair_list_reply() -> Vec<u8> {
    let protocol = protocol();
    let reply = protocol["receiver"]["pair_list"][0]["reply"]
        .as_str()
        .expect("pair list reply");
    hex::parse(reply).expect("pair list reply is hex")
}

impl FakeOmni {
    /// A receiver answering with these replies (report ID first).
    pub fn new(replies: Vec<Vec<u8>>) -> Self {
        FakeOmni {
            replies,
            pair_list: pair_list_reply(),
            sent: RefCell::new(Vec::new()),
        }
    }

    /// The receiver with these devices on it: for each (`"mouse"` | `"keyboard"`, protocol.json settings section)
    /// the device's first Omni battery capture and every capture of the section.
    pub fn with(devices: &[(&str, &str)]) -> Self {
        let protocol = protocol();
        let reply = |v: &Value| hex::parse(v["reply"].as_str().expect("reply")).expect("reply is hex");
        let mut replies = Vec::new();
        for (device, section) in devices {
            let vectors = protocol["vectors"].as_array().expect("vectors");
            if let Some(v) = vectors
                .iter()
                .find(|v| v["device"] == *device && v["connection"] == "omni")
            {
                replies.push(reply(v));
            }
            for capture in protocol[*section]["captures"].as_array().expect("captures") {
                replies.push(reply(capture));
            }
        }
        FakeOmni::new(replies)
    }

    /// Every packet written so far, report ID first.
    pub fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.borrow().clone()
    }
}

struct FakeOmniDevice<'a> {
    omni: &'a FakeOmni,
    pending: VecDeque<Vec<u8>>,
}

impl HidDevice for FakeOmniDevice<'_> {
    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        self.omni.sent.borrow_mut().push(data.to_vec());
        if data.len() > 2 && data[..3] == [0x01, 0xa0, 0x00] {
            self.pending = VecDeque::from([self.omni.pair_list.clone()]);
            return Ok(data.len());
        }
        self.pending = self
            .omni
            .replies
            .iter()
            .find(|r| r.len() >= 4 && data.len() >= 4 && r[..4] == data[..4])
            .cloned()
            .or_else(|| (data.len() > 1 && [0x51, 0x50].contains(&data[1])).then(|| data.to_vec()))
            .into_iter()
            .collect();
        Ok(data.len())
    }

    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
        if timeout_ms == DRAIN_TIMEOUT_MS {
            return Ok(Vec::new());
        }
        Ok(self.pending.pop_front().unwrap_or_default())
    }
}

impl Transport for FakeOmni {
    fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo> {
        if product_id != 0x1ace {
            return Vec::new();
        }
        vec![DeviceInfo {
            path: "omni".into(),
            vendor_id,
            product_id,
            usage_page: 0xff00,
            interface: Some(2),
        }]
    }

    fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
        Ok(Box::new(FakeOmniDevice {
            omni: self,
            pending: VecDeque::new(),
        }))
    }
}
