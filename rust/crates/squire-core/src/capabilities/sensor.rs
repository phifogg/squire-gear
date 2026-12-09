//! Sensor settings of a mouse: angle snapping (on / off) and angle tuning (signed degrees); the same reply holds
//! the debounce (read only).
//!
//! Both writes share a two-byte prefix and differ in their field byte, taken from the devices.json commands
//! `angle_snapping` and `angle_tuning`:
//! - snapping: `<prefix> <field> 00 <0|1>`, 5 bytes;
//! - tuning: `<prefix> <field> 00 <lo> <hi>`, 6 bytes, a signed little-endian value from min to max in steps.

use serde::Deserialize;
use serde_json::json;

use super::{equals, field_byte, of_mouse, one_prefix, prefixes_of, u16_at, Capability, Change, Confirmed, Refused};
use crate::registry::Device;
use crate::settings::Settings;

/// The read that shows the values.
const READ: &str = "settings";
/// The devices.json commands this capability sends.
const SNAPPING: &str = "angle_snapping";
const TUNING: &str = "angle_tuning";

/// devices.json `capabilities.sensor`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SensorParams {
    offsets: SensorOffsets,
    angle_tuning: Tuning,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// The sensor capability of one model.
pub struct Sensor {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    snapping_field: u8,
    tuning_field: u8,
    tuning_degrees: Vec<i32>,
    offsets: SensorOffsets,
    confirmed: Confirmed,
}

impl Sensor {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &SensorParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        let t = &params.angle_tuning;
        let step = usize::try_from(t.step).map_err(|_| Refused("sensor: angle tuning step below 1".into()))?;
        Ok(Sensor {
            prefixes: prefixes_of(device, &[SNAPPING, TUNING])?,
            write_prefix: one_prefix(device, SNAPPING)?[..2].to_vec(),
            snapping_field: field_byte(device, SNAPPING)?,
            tuning_field: field_byte(device, TUNING)?,
            tuning_degrees: (t.min..=t.max).step_by(step.max(1)).collect(),
            offsets: params.offsets.clone(),
            confirmed,
        })
    }

    /// The angle tuning values the model offers, in degrees.
    pub fn tuning_degrees(&self) -> &[i32] {
        &self.tuning_degrees
    }

    /// Angle snapping on or off.
    pub fn snapping_command(&self, on: bool) -> Result<Vec<u8>, Refused> {
        let mut command = self.write_prefix.clone();
        command.extend([self.snapping_field, 0x00, u8::from(on)]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Angle tuning in degrees.
    pub fn tuning_command(&self, degrees: i64) -> Result<Vec<u8>, Refused> {
        let value = i32::try_from(degrees)
            .ok()
            .filter(|d| self.tuning_degrees.contains(d))
            .ok_or_else(|| Refused(format!("angle tuning {degrees}° is not one of -20..20 in steps of 5")))?;
        let mut command = self.write_prefix.clone();
        command.extend([self.tuning_field, 0x00]);
        command.extend((value as i16).to_le_bytes());
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// Set angle snapping; the read-back must show it.
    pub fn snapping_change(&self, on: bool) -> Result<Change, Refused> {
        Ok(Change::fixed(
            vec![self.snapping_command(on)?],
            &[READ],
            of_mouse(|s| json!({"angle_snapping": s.angle_snapping})),
            equals(json!({"angle_snapping": on})),
        ))
    }

    /// Set angle tuning; the read-back must show it.
    pub fn tuning_change(&self, degrees: i64) -> Result<Change, Refused> {
        Ok(Change::fixed(
            vec![self.tuning_command(degrees)?],
            &[READ],
            of_mouse(|s| json!({"angle_tuning": s.angle_tuning})),
            equals(json!({"angle_tuning": degrees})),
        ))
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

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Mouse(m) = s else { return };
        if read != READ {
            return;
        }
        let o = &self.offsets;
        let debounce = p[o.debounce];
        m.debounce_index = Some(debounce);
        m.debounce_ms = (1..=7).contains(&debounce).then(|| 4 + 4 * debounce);
        m.angle_snapping = Some(p[o.angle_snapping] == 1);
        m.angle_tuning = Some(i32::from(u16_at(p, o.angle_tuning) as i16));
    }
}
