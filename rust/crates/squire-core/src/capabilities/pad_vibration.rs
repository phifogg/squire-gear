//! A controller's vibration motors (the Raikiri II's bottom left / right and top left / right): a strength of
//! 0-100 % each.
//!
//! The read shows every motor at its own offset; the write sets one motor: `<prefix> <motor> 00 <level %>` (ASUS
//! Gear Link's `getVibrationLevels` / `setVibrationLevel`). An edit sends one write per motor it changes and reads
//! every motor back: the ones written must show the new level, the others what they showed before. Saved with the
//! model's save command, which another capability names (the power's `52 01`). Gear Link's test buzz (`51 09`) is
//! not part of it.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{of_keyboard, one_prefix, truthy, with, Capability, Change, Confirmed, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// The name that sets every motor at once.
pub const ALL: &str = "all";

/// devices.json `capabilities.pad_vibration`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadVibrationParams {
    read: String,
    write: String,
    motors: Vec<Motor>,
}

/// One motor: its name, its index in the write, and its offset in the read reply.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Motor {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    index: u8,
    offset: usize,
}

/// The vibration motors of one controller.
pub struct PadVibration {
    prefixes: Vec<Vec<u8>>,
    params: PadVibrationParams,
    confirmed: Confirmed,
}

impl PadVibration {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &PadVibrationParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        if params.motors.iter().any(|m| m.name == ALL) {
            return Err(Refused(format!("pad_vibration: {ALL:?} is not a motor name")));
        }
        Ok(PadVibration {
            prefixes: vec![one_prefix(device, &params.write)?],
            params: params.clone(),
            confirmed,
        })
    }

    /// Motor names in devices.json's order.
    pub fn motors(&self) -> Vec<&str> {
        self.params.motors.iter().map(|m| m.name.as_str()).collect()
    }

    /// The read that shows every motor.
    pub fn read(&self) -> &str {
        &self.params.read
    }

    fn motor(&self, name: &str) -> Result<&Motor, Refused> {
        self.params.motors.iter().find(|m| m.name == name).ok_or_else(|| {
            Refused(format!(
                "unknown vibration motor {}; one of {}, {ALL}",
                text::quote(name),
                self.motors().join(", ")
            ))
        })
    }

    /// One motor's write: `level` in % (0-100).
    pub fn command(&self, motor: &str, level: i64) -> Result<Vec<u8>, Refused> {
        let m = self.motor(motor)?;
        if !(0..=100).contains(&level) {
            return Err(Refused("vibration strength must be 0-100 %".into()));
        }
        let mut command = self.prefixes[0].clone();
        command.extend([m.index, 0x00, level as u8]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// `MOTOR=PCT[,MOTOR=PCT...]` (`all=PCT`: every motor) as (motor, level) pairs in devices.json's motor order;
    /// a motor named twice is refused.
    pub fn levels(&self, spec: &str) -> Result<Vec<(String, i64)>, Refused> {
        let mut levels: Vec<(String, i64)> = Vec::new();
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, value) = part.split_once('=').ok_or_else(|| {
                Refused(format!(
                    "{} is not MOTOR=PCT (motors: {}, {ALL})",
                    text::quote(part),
                    self.motors().join(", ")
                ))
            })?;
            let (name, value) = (name.trim(), value.trim().trim_end_matches('%'));
            let level = if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
                value.parse().unwrap_or(-1)
            } else {
                -1
            };
            let names: Vec<String> = if name == ALL {
                self.motors().into_iter().map(str::to_owned).collect()
            } else {
                vec![self.motor(name)?.name.clone()]
            };
            for name in names {
                if levels.iter().any(|(n, _)| *n == name) {
                    return Err(Refused(format!("vibration motor {} named twice", text::quote(&name))));
                }
                levels.push((name, level));
            }
        }
        if levels.is_empty() {
            return Err(Refused(format!(
                "no vibration motor given; MOTOR=PCT, motors: {}, {ALL}",
                self.motors().join(", ")
            )));
        }
        let order = self.motors();
        levels.sort_by_key(|(name, _)| order.iter().position(|m| m == name));
        Ok(levels)
    }

    /// An edit of one or more motors: one write each, in devices.json's motor order; the read-back must show them
    /// at their new level and every other motor as before.
    pub fn change(&self, levels: &[(String, i64)]) -> Result<Change, Refused> {
        if levels.is_empty() {
            return Err(Refused("no vibration motor given".into()));
        }
        let order = self.motors();
        let mut levels = levels.to_vec();
        levels.sort_by_key(|(name, _)| order.iter().position(|m| m == name));
        let commands = levels
            .iter()
            .map(|(motor, level)| self.command(motor, *level))
            .collect::<Result<Vec<_>, _>>()?;
        let wanted: Vec<(String, Value)> = levels.iter().map(|(m, l)| (m.clone(), json!(l))).collect();
        Ok(Change::fixed(
            commands,
            &[self.read()],
            of_keyboard(|k| {
                if k.vibration.is_empty() {
                    Value::Null
                } else {
                    json!(k.vibration)
                }
            }),
            Arc::new(move |after, before| {
                let fields: Vec<(&str, Value)> = wanted.iter().map(|(m, l)| (m.as_str(), l.clone())).collect();
                truthy(after) && truthy(before) && *after == with(before, &fields)
            }),
        ))
    }
}

impl Capability for PadVibration {
    fn name(&self) -> &'static str {
        "pad_vibration"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        let prefix = &self.prefixes[0];
        if command.len() != prefix.len() + 3 || !command.starts_with(prefix) {
            return false;
        }
        let c = &command[prefix.len()..];
        self.params.motors.iter().any(|m| m.index == c[0]) && c[1] == 0 && c[2] <= 100
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Keyboard(k) = s else { return };
        if read != self.params.read {
            return;
        }
        for m in &self.params.motors {
            if let Some(&level) = p.get(m.offset) {
                k.vibration.insert(m.name.clone(), level);
            }
        }
    }
}
