//! DPI of a mouse: the value and colour of each stage, the active stage and the number of stages.
//!
//! Writes share one two-byte prefix and differ in their third byte, the field:
//! - a stage (0-based field = stage): `<prefix> <stage> 00 <lo> <hi> <r g b>`, 9 bytes; the value is
//!   (DPI - 50) / 50 little-endian, the DPI within min..=max and a multiple of step;
//! - the active stage: `<prefix> <field> 00 <1..=stages>`;
//! - the stage count: `<prefix> <field> 00 <1..=stages>`.
//!
//! The fields of the active stage and the count come from the prefixes of their devices.json commands.

use serde::Deserialize;

use super::{one_prefix, prefixes_of, Capability, Refused};
use crate::registry::Device;

/// devices.json `capabilities.dpi`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // offsets are read by the reply parser (phase 2)
pub struct DpiParams {
    offsets: DpiOffsets,
    write: String,
    stages: u8,
    min: u32,
    max: u32,
    step: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
struct DpiOffsets {
    active_stage: usize,
    stage_count: usize,
    dpi: usize,
    dpi_xy: usize,
    dpi_colors: usize,
}

/// The devices.json commands besides `write` that this capability sends.
const ACTIVE_STAGE: &str = "active_stage";
const STAGE_COUNT: &str = "stage_count";

/// The DPI capability of one model.
pub struct Dpi {
    prefixes: Vec<Vec<u8>>,
    active_stage_field: u8,
    stage_count_field: u8,
    stages: u8,
    min: u32,
    max: u32,
    step: u32,
}

impl Dpi {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &DpiParams, device: &Device) -> Result<Self, Refused> {
        let field = |name: &str| -> Result<u8, Refused> {
            one_prefix(device, name)?
                .get(2)
                .copied()
                .ok_or_else(|| Refused(format!("dpi: the {name} prefix has no field byte")))
        };
        Ok(Dpi {
            prefixes: prefixes_of(device, &[&params.write, ACTIVE_STAGE, STAGE_COUNT])?,
            active_stage_field: field(ACTIVE_STAGE)?,
            stage_count_field: field(STAGE_COUNT)?,
            stages: params.stages,
            min: params.min,
            max: params.max,
            step: params.step,
        })
    }
}

impl Capability for Dpi {
    fn name(&self) -> &'static str {
        "dpi"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        if command.len() < 4 || command[3] != 0 {
            return false;
        }
        let field = command[2];
        if field == self.active_stage_field || field == self.stage_count_field {
            return command.len() == 5 && (1..=self.stages).contains(&command[4]);
        }
        if field < self.stages {
            if command.len() != 9 {
                return false;
            }
            let dpi = u32::from(u16::from_le_bytes([command[4], command[5]])) * 50 + 50;
            return (self.min..=self.max).contains(&dpi) && dpi % self.step == 0;
        }
        false
    }
}
