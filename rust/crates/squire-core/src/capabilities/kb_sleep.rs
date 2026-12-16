//! Keyboard sleep delay: `<prefix> 00 00 <code>`, 5 bytes, with only the codes devices.json lists (minutes, or
//! never). Read back from the battery reply.

use serde::Deserialize;
use serde_json::json;

use super::power::{code_of, delay_of, Delay};
use super::{equals, of_keyboard, one_prefix, Capability, Change, Confirmed, Refused};
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.kb_sleep`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbSleepParams {
    write: String,
    read: String,
    offset: usize,
    power_off: Vec<Delay>,
}

/// The sleep capability of one keyboard model.
pub struct KbSleep {
    prefixes: Vec<Vec<u8>>,
    read: String,
    offset: usize,
    delays: Vec<Delay>,
    confirmed: Confirmed,
}

impl KbSleep {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &KbSleepParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        Ok(KbSleep {
            prefixes: vec![one_prefix(device, &params.write)?],
            read: params.read.clone(),
            offset: params.offset,
            delays: params.power_off.clone(),
            confirmed,
        })
    }

    /// The minutes the model offers (`None` = never), in devices.json's order.
    pub fn minutes(&self) -> Vec<Option<u8>> {
        self.delays.iter().map(|d| d.minutes).collect()
    }

    /// The code written for each of `minutes()`, in the same order (what the battery read reports).
    pub fn codes(&self) -> Vec<u8> {
        self.delays.iter().map(|d| d.value).collect()
    }

    /// Where the code is in the battery reply, from the echoed command on.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Sleep after `minutes` (`None` = never).
    pub fn command(&self, minutes: Option<i64>) -> Result<Vec<u8>, Refused> {
        let code = code_of(&self.delays, minutes).ok_or_else(|| {
            Refused(format!(
                "sleep {} min is not one of 1, 2, 3, 5, 10 or never",
                text::opt(minutes)
            ))
        })?;
        let mut command = self.prefixes[0].clone();
        command.extend([0x00, 0x00, code]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Set the delay; the read-back must show it.
    pub fn change(&self, minutes: Option<i64>) -> Result<Change, Refused> {
        Ok(Change::fixed(
            vec![self.command(minutes)?],
            &[&self.read],
            of_keyboard(|s| json!({"sleep_minutes": s.sleep_minutes})),
            equals(json!({"sleep_minutes": minutes})),
        ))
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
        matches!(command, [_, _, 0x00, 0x00, code] if delay_of(&self.delays, *code).is_some())
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        if let Settings::Keyboard(k) = s {
            if read == self.read {
                k.sleep_minutes = delay_of(&self.delays, p[self.offset]).flatten();
            }
        }
    }
}
