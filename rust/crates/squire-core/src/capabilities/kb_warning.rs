//! Keyboard low-battery warning: `<prefix> 00 00 <%>`, 5 bytes, with only the levels devices.json lists (0 =
//! never warn). Read back from the battery reply.

use serde::Deserialize;

use super::{one_prefix, Capability, Refused};
use crate::registry::Device;

/// devices.json `capabilities.kb_warning`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read and offset are used by the reply parser (phase 2)
pub struct KbWarningParams {
    write: String,
    read: String,
    offset: usize,
    levels: Vec<u8>,
}

/// The warning capability of one keyboard model.
pub struct KbWarning {
    prefixes: Vec<Vec<u8>>,
    levels: Vec<u8>,
}

impl KbWarning {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &KbWarningParams, device: &Device) -> Result<Self, Refused> {
        Ok(KbWarning {
            prefixes: vec![one_prefix(device, &params.write)?],
            levels: params.levels.clone(),
        })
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
}
