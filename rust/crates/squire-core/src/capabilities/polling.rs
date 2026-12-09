//! Polling rate of a mouse: `<prefix> 00 <code>`, 5 bytes, with only the codes of the rates devices.json lists as
//! writable. The read side reports the rate as an index into `read_rates_hz` (low 3 bits of a reply byte).

use serde::Deserialize;

use super::{one_prefix, Capability, Refused};
use crate::hex;
use crate::registry::Device;

/// devices.json `capabilities.polling`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // offsets and read rates are read by the reply parser (phase 2)
pub struct PollingParams {
    offsets: PollingOffsets,
    write: String,
    read_rates_hz: Vec<u32>,
    rates: Vec<Rate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
struct PollingOffsets {
    polling: usize,
}

/// A rate that can be written, with its code.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // hz is used by the builder (phase 2)
struct Rate {
    hz: u32,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
}

/// The polling capability of one model.
pub struct Polling {
    prefixes: Vec<Vec<u8>>,
    codes: Vec<u8>,
}

impl Polling {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &PollingParams, device: &Device) -> Result<Self, Refused> {
        Ok(Polling {
            prefixes: vec![one_prefix(device, &params.write)?],
            codes: params.rates.iter().map(|r| r.value).collect(),
        })
    }
}

impl Capability for Polling {
    fn name(&self) -> &'static str {
        "polling"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        // the field byte [2] is part of the prefix, which the owner lookup has matched
        matches!(command, [_, _, _, 0x00, code] if self.codes.contains(code))
    }
}
