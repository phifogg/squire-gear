//! Keyboard low-battery warning: `<prefix> 00 00 <%>`, 5 bytes, with only the levels devices.json lists (0 =
//! never warn). Read back from the battery reply.

use serde::Deserialize;
use serde_json::json;

use super::{equals, of_keyboard, one_prefix, Capability, Change, Confirmed, Refused};
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.kb_warning`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbWarningParams {
    write: String,
    read: String,
    offset: usize,
    levels: Vec<u8>,
}

/// The warning capability of one keyboard model.
pub struct KbWarning {
    prefixes: Vec<Vec<u8>>,
    read: String,
    offset: usize,
    levels: Vec<u8>,
    confirmed: Confirmed,
}

impl KbWarning {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &KbWarningParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        Ok(KbWarning {
            prefixes: vec![one_prefix(device, &params.write)?],
            read: params.read.clone(),
            offset: params.offset,
            levels: params.levels.clone(),
            confirmed,
        })
    }

    /// The levels the model offers in %, 0 = never.
    pub fn levels(&self) -> &[u8] {
        &self.levels
    }

    /// Warn at `percent` (0 = never).
    pub fn command(&self, percent: i64) -> Result<Vec<u8>, Refused> {
        let level = u8::try_from(percent)
            .ok()
            .filter(|l| self.levels.contains(l))
            .ok_or_else(|| {
                let mut offered: Vec<u8> = self.levels.iter().copied().filter(|&l| l != 0).collect();
                offered.sort_unstable();
                Refused(format!(
                    "low-battery warning {percent} % is not one of {} or never",
                    text::tuple(&offered)
                ))
            })?;
        let mut command = self.prefixes[0].clone();
        command.extend([0x00, 0x00, level]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Set the level; the read-back must show it.
    pub fn change(&self, percent: i64) -> Result<Change, Refused> {
        Ok(Change::fixed(
            vec![self.command(percent)?],
            &[&self.read],
            of_keyboard(|s| json!({"low_warning": s.low_warning})),
            equals(json!({"low_warning": percent})),
        ))
    }
}

impl Capability for KbWarning {
    fn name(&self) -> &'static str {
        "kb_warning"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        matches!(command, [_, _, 0x00, 0x00, level] if self.levels.contains(level))
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        if let Settings::Keyboard(k) = s {
            if read == self.read {
                let warning = p[self.offset];
                k.low_warning = (warning <= 100).then_some(warning);
            }
        }
    }
}
