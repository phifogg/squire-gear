//! Power capability: a mouse's auto power-off delay and low-battery warning level.
//!
//! The write is `<prefix> 00 00 <power-off code> 00 <warning %>`, 7 bytes. It carries both values and has no
//! "leave unchanged" marker, so every write sets both: the caller passes the current value of the one it keeps.
//! Both are read back from the reply of the read named in devices.json (the battery read); the warning offset is
//! the battery capability's, so one number in devices.json cannot get out of step with another.

use serde::Deserialize;
use serde_json::json;

use super::{equals, of_mouse, one_prefix, Capability, Change, Confirmed, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.power`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerParams {
    write: String,
    read: String,
    /// Position of the power-off code in the `read` reply.
    offset: usize,
    power_off: Vec<Delay>,
    warning_levels: Vec<u8>,
}

/// One delay with its code; `"minutes": null` = never.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Delay {
    pub(crate) minutes: Option<u8>,
    #[serde(deserialize_with = "hex::de_byte")]
    pub(crate) value: u8,
}

/// The code of a delay (`None` = never) among `delays`.
pub(crate) fn code_of(delays: &[Delay], minutes: Option<i64>) -> Option<u8> {
    delays
        .iter()
        .find(|d| d.minutes.map(i64::from) == minutes)
        .map(|d| d.value)
}

/// The delay a code stands for: `Some(None)` = never, `None` = a code the model does not define.
pub(crate) fn delay_of(delays: &[Delay], code: u8) -> Option<Option<u8>> {
    delays.iter().find(|d| d.value == code).map(|d| d.minutes)
}

/// The power capability of one model.
pub struct Power {
    prefixes: Vec<Vec<u8>>,
    read: String,
    offset: usize,
    warning_offset: usize,
    delays: Vec<Delay>,
    warning_levels: Vec<u8>,
    confirmed: Confirmed,
}

impl Power {
    /// Builds the capability; `warning_offset` is the battery capability's `warning` position.
    pub(crate) fn new(
        params: &PowerParams,
        device: &Device,
        warning_offset: usize,
        confirmed: Confirmed,
    ) -> Result<Self, Refused> {
        Ok(Power {
            prefixes: vec![one_prefix(device, &params.write)?],
            read: params.read.clone(),
            offset: params.offset,
            warning_offset,
            delays: params.power_off.clone(),
            warning_levels: params.warning_levels.clone(),
            confirmed,
        })
    }

    /// The minutes the model offers (`None` = never), in devices.json's order.
    pub fn power_off_minutes(&self) -> Vec<Option<u8>> {
        self.delays.iter().map(|d| d.minutes).collect()
    }

    /// The warning levels the model offers, in %.
    pub fn warning_levels(&self) -> &[u8] {
        &self.warning_levels
    }

    /// The write for a delay (`None` = never) and a warning level; refused for values the model does not offer.
    pub fn command(&self, minutes: Option<i64>, low_warning: i64) -> Result<Vec<u8>, Refused> {
        let code = code_of(&self.delays, minutes).ok_or_else(|| {
            Refused(format!(
                "power-off {} min is not one of 1, 2, 3, 5, 10 or never",
                text::opt(minutes)
            ))
        })?;
        let level = u8::try_from(low_warning)
            .ok()
            .filter(|l| self.warning_levels.contains(l))
            .ok_or_else(|| {
                Refused(format!(
                    "low-battery warning {low_warning} % is not one of {}",
                    text::tuple(&self.warning_levels)
                ))
            })?;
        let mut command = self.prefixes[0].clone();
        command.extend([0x00, 0x00, code, 0x00, level]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Set both values; the read-back must show both.
    pub fn change(&self, minutes: Option<i64>, low_warning: i64) -> Result<Change, Refused> {
        let command = self.command(minutes, low_warning)?;
        Ok(Change::fixed(
            vec![command],
            &[&self.read],
            of_mouse(|s| json!({"power_off_minutes": s.power_off_minutes, "low_warning": s.low_warning})),
            equals(json!({"power_off_minutes": minutes, "low_warning": low_warning})),
        ))
    }
}

impl Capability for Power {
    fn name(&self) -> &'static str {
        "power"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        match command {
            [_, _, 0x00, 0x00, code, 0x00, warning] => {
                delay_of(&self.delays, *code).is_some() && self.warning_levels.contains(warning)
            }
            _ => false,
        }
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Mouse(m) = s else { return };
        if read == self.read {
            m.power_off_minutes = delay_of(&self.delays, p[self.offset]).flatten();
            let warning = p[self.warning_offset];
            m.low_warning = (1..=100).contains(&warning).then_some(warning);
        }
    }
}
