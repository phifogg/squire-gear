//! Polling rate of a mouse: `<prefix> 00 <code>`, 5 bytes, with only the codes of the rates devices.json lists as
//! writable. The read side reports the rate as an index into `read_rates_hz` (low 3 bits of a byte of the
//! `settings` reply).

use serde::Deserialize;
use serde_json::json;

use super::{equals, of_mouse, one_prefix, Capability, Change, Confirmed, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// The read that shows the rate.
const READ: &str = "settings";

/// devices.json `capabilities.polling`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PollingParams {
    offsets: PollingOffsets,
    write: String,
    read_rates_hz: Vec<u32>,
    rates: Vec<Rate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct PollingOffsets {
    polling: usize,
}

/// A rate that can be written, with its code.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rate {
    hz: u32,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
}

/// The polling capability of one model.
pub struct Polling {
    prefixes: Vec<Vec<u8>>,
    params: PollingParams,
    confirmed: Confirmed,
}

impl Polling {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &PollingParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        Ok(Polling {
            prefixes: vec![one_prefix(device, &params.write)?],
            params: params.clone(),
            confirmed,
        })
    }

    /// The rates that can be written, in Hz, in devices.json's order.
    pub fn write_hz(&self) -> Vec<u32> {
        self.params.rates.iter().map(|r| r.hz).collect()
    }

    /// The code written for each of `write_hz()`, in the same order (the low 3 bits of the read).
    pub fn write_codes(&self) -> Vec<u8> {
        self.params.rates.iter().map(|r| r.value).collect()
    }

    /// Poll at `hz`.
    pub fn command(&self, hz: i64) -> Result<Vec<u8>, Refused> {
        let rate = self
            .params
            .rates
            .iter()
            .find(|r| i64::from(r.hz) == hz)
            .ok_or_else(|| {
                let mut offered = self.write_hz();
                offered.sort_unstable();
                Refused(format!("polling rate {hz} Hz is not one of {}", text::list(&offered)))
            })?;
        let mut command = self.prefixes[0].clone();
        command.extend([0x00, rate.value]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Set the rate; the read-back must show it.
    pub fn change(&self, hz: i64) -> Result<Change, Refused> {
        Ok(Change::fixed(
            vec![self.command(hz)?],
            &[READ],
            of_mouse(|s| json!({"polling_hz": s.polling_hz})),
            equals(json!({"polling_hz": hz})),
        ))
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
        matches!(command, [_, _, _, 0x00, code] if self.params.rates.iter().any(|r| r.value == *code))
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        if let Settings::Mouse(m) = s {
            if read == READ {
                let raw = p[self.params.offsets.polling];
                m.polling_raw = Some(raw);
                m.polling_hz = self.params.read_rates_hz.get(usize::from(raw & 0x07)).copied();
            }
        }
    }
}
