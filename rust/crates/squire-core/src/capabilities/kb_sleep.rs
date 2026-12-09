//! Keyboard sleep delay: `<prefix> 00 00 <code>`, 5 bytes, with only the codes devices.json lists (minutes, or
//! never). Read back from the battery reply.

use serde::Deserialize;

use super::{one_prefix, Capability, Refused};
use crate::hex;
use crate::registry::Device;

/// devices.json `capabilities.kb_sleep`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read and offset are used by the reply parser (phase 2)
pub struct KbSleepParams {
    write: String,
    read: String,
    offset: usize,
    power_off: Vec<Delay>,
}

/// One delay; `"minutes": null` = never.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // minutes are used by the builder (phase 2)
struct Delay {
    minutes: Option<u8>,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
}

/// The sleep capability of one keyboard model.
pub struct KbSleep {
    prefixes: Vec<Vec<u8>>,
    codes: Vec<u8>,
}

impl KbSleep {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &KbSleepParams, device: &Device) -> Result<Self, Refused> {
        Ok(KbSleep {
            prefixes: vec![one_prefix(device, &params.write)?],
            codes: params.power_off.iter().map(|d| d.value).collect(),
        })
    }
}

impl Capability for KbSleep {
    fn name(&self) -> &'static str {
        "kb_sleep"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        matches!(command, [_, _, 0x00, 0x00, code] if self.codes.contains(code))
    }
}
