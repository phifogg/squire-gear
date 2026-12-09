//! Sensor settings of a mouse: angle snapping (on / off) and angle tuning (signed degrees).
//!
//! Both writes share a two-byte prefix and differ in their field byte, taken from the devices.json commands
//! `angle_snapping` and `angle_tuning`:
//! - snapping: `<prefix> <field> 00 <0|1>`, 5 bytes;
//! - tuning: `<prefix> <field> 00 <lo> <hi>`, 6 bytes, a signed little-endian value from min to max in steps.

use serde::Deserialize;

use super::{one_prefix, prefixes_of, Capability, Refused};
use crate::registry::Device;

/// devices.json `capabilities.sensor`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // offsets are read by the reply parser (phase 2)
pub struct SensorParams {
    offsets: SensorOffsets,
    angle_tuning: Tuning,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
struct SensorOffsets {
    debounce: usize,
    angle_snapping: usize,
    angle_tuning: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tuning {
    min: i32,
    max: i32,
    step: i32,
}

/// The devices.json commands this capability sends.
const SNAPPING: &str = "angle_snapping";
const TUNING: &str = "angle_tuning";

/// The sensor capability of one model.
pub struct Sensor {
    prefixes: Vec<Vec<u8>>,
    snapping_field: u8,
    tuning_field: u8,
    tuning_degrees: Vec<i32>,
}

impl Sensor {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &SensorParams, device: &Device) -> Result<Self, Refused> {
        let field = |name: &str| -> Result<u8, Refused> {
            one_prefix(device, name)?
                .get(2)
                .copied()
                .ok_or_else(|| Refused(format!("sensor: the {name} prefix has no field byte")))
        };
        let t = &params.angle_tuning;
        let step = usize::try_from(t.step).map_err(|_| Refused("sensor: angle tuning step below 1".into()))?;
        Ok(Sensor {
            prefixes: prefixes_of(device, &[SNAPPING, TUNING])?,
            snapping_field: field(SNAPPING)?,
            tuning_field: field(TUNING)?,
            tuning_degrees: (t.min..=t.max).step_by(step.max(1)).collect(),
        })
    }
}

impl Capability for Sensor {
    fn name(&self) -> &'static str {
        "sensor"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        match command {
            [_, _, field, 0x00, on] if *field == self.snapping_field => *on <= 1,
            [_, _, field, 0x00, lo, hi] if *field == self.tuning_field => {
                self.tuning_degrees.contains(&i32::from(i16::from_le_bytes([*lo, *hi])))
            }
            _ => false,
        }
    }
}
