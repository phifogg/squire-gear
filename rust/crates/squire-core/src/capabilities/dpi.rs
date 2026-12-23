//! DPI of a mouse: the value and colour of each stage, the active stage and the number of stages.
//!
//! Writes share one two-byte prefix and differ in their third byte, the field:
//! - a stage (0-based field = stage): `<prefix> <stage> 00 <lo> <hi> <r g b>`, 9 bytes; the value is
//!   (DPI - 50) / 50 little-endian, the DPI within min..=max and a multiple of step; X and Y alike;
//! - the active stage: `<prefix> <field> 00 <1..=stages>`;
//! - the stage count: `<prefix> <field> 00 <1..=stages>`.
//!
//! The fields of the active stage and the count come from the prefixes of their devices.json commands. Squire
//! writes only the changed field, never the whole block.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{before_with, field_byte, of_mouse, prefixes_of, truthy, u16_at, Capability, Change, Confirmed, Refused};
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.dpi`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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
struct DpiOffsets {
    active_stage: usize,
    /// absent on a model whose stage count cannot be changed: it then uses every stage
    stage_count: Option<usize>,
    dpi: usize,
    dpi_xy: usize,
    dpi_colors: usize,
}

/// The devices.json commands besides `write` that this capability sends.
const ACTIVE_STAGE: &str = "active_stage";
const STAGE_COUNT: &str = "stage_count";

/// DPI as shown from the value a device stores, (DPI - 50) / 50.
fn dpi_value(raw: u16) -> u32 {
    u32::from(raw) * 50 + 50
}

/// The DPI capability of one model.
#[derive(Clone)]
pub struct Dpi {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    active_stage_field: u8,
    /// `None`: the model has no stage count write (devices.json has no `stage_count` command)
    stage_count_field: Option<u8>,
    params: DpiParams,
    confirmed: Confirmed,
}

impl Dpi {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &DpiParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        // one prefix per stage; they share the first two bytes
        let stage_prefixes = prefixes_of(device, &[&params.write])?;
        let write_prefix = match stage_prefixes.first() {
            Some(p) if p.len() >= 2 => p[..2].to_vec(),
            _ => return Err(Refused(format!("{}: no DPI write prefix", device.id()))),
        };
        Ok(Dpi {
            prefixes: match device.command(STAGE_COUNT) {
                Some(_) => prefixes_of(device, &[&params.write, ACTIVE_STAGE, STAGE_COUNT])?,
                None => prefixes_of(device, &[&params.write, ACTIVE_STAGE])?,
            },
            write_prefix,
            active_stage_field: field_byte(device, ACTIVE_STAGE)?,
            stage_count_field: device
                .command(STAGE_COUNT)
                .map(|_| field_byte(device, STAGE_COUNT))
                .transpose()?,
            params: params.clone(),
            confirmed,
        })
    }

    /// Number of stages.
    pub fn stages(&self) -> u8 {
        self.params.stages
    }

    /// Whether the model can change how many stages the DPI button cycles through.
    pub fn has_stage_count(&self) -> bool {
        self.stage_count_field.is_some()
    }

    /// (min, max, step) in DPI.
    pub fn range(&self) -> (u32, u32, u32) {
        (self.params.min, self.params.max, self.params.step)
    }

    fn stage_ok(&self, stage: i64) -> bool {
        (1..=i64::from(self.params.stages)).contains(&stage)
    }

    /// One stage (1-based): DPI for X and Y alike, plus the stage colour.
    pub fn command(&self, stage: i64, dpi: i64, color: &str) -> Result<Vec<u8>, Refused> {
        let p = &self.params;
        if !self.stage_ok(stage) {
            return Err(Refused(format!("DPI stage {stage} is not 1-{}", p.stages)));
        }
        if !((i64::from(p.min)..=i64::from(p.max)).contains(&dpi) && dpi.rem_euclid(i64::from(p.step)) == 0) {
            return Err(Refused(format!(
                "{dpi} DPI is not {}-{} in steps of {}",
                p.min, p.max, p.step
            )));
        }
        let rgb = text::rgb_bytes(&text::rgb(Some(color), "colour")?);
        let mut command = self.write_prefix.clone();
        command.extend([(stage - 1) as u8, 0x00]);
        command.extend((((dpi - 50) / 50) as u16).to_le_bytes());
        command.extend(rgb);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// The stage in use (1-based).
    pub fn active_stage_command(&self, stage: i64) -> Result<Vec<u8>, Refused> {
        if !self.stage_ok(stage) {
            return Err(Refused(format!("DPI stage {stage} is not 1-{}", self.params.stages)));
        }
        self.field_command(self.active_stage_field, stage as u8)
    }

    /// How many stages the DPI button cycles through.
    pub fn stage_count_command(&self, count: i64) -> Result<Vec<u8>, Refused> {
        let Some(field) = self.stage_count_field else {
            return Err(Refused("this model's DPI stage count cannot be changed".into()));
        };
        if !self.stage_ok(count) {
            return Err(Refused(format!(
                "DPI stage count {count} is not 1-{}",
                self.params.stages
            )));
        }
        self.field_command(field, count as u8)
    }

    fn field_command(&self, field: u8, value: u8) -> Result<Vec<u8>, Refused> {
        let mut command = self.write_prefix.clone();
        command.extend([field, 0x00, value]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// One stage (1-based), X and Y alike. The colour travels in the same command: without `color` the one read
    /// just before is written back. Refused for a stage with separate X / Y values.
    pub fn change(&self, stage: i64, dpi: i64, color: Option<&str>) -> Result<Change, Refused> {
        self.command(stage, dpi, color.unwrap_or("#000000"))?;
        let color = color.map(|c| text::rgb(Some(c), "colour")).transpose()?;
        let i = (stage - 1) as usize;
        let extract = of_mouse(move |s| {
            json!({
                "dpi_xy": s.dpi_xy.get(i),
                "color": s.dpi_colors.get(i),
            })
        });
        let me = self.clone();
        let chosen = color.clone();
        let build = Arc::new(move |before: &Value| {
            let xy = &before["dpi_xy"];
            if !truthy(xy) || !truthy(&before["color"]) {
                return Err(Refused("DPI stage not read: nothing written".into()));
            }
            if xy[0] != xy[1] {
                return Err(Refused(format!(
                    "stage {stage} has X {} / Y {}: Squire would set both alike, so it is not written",
                    xy[0], xy[1]
                )));
            }
            let colour = chosen
                .clone()
                .unwrap_or_else(|| before["color"].as_str().unwrap_or("").to_owned());
            Ok(vec![me.command(stage, dpi, &colour)?])
        });
        let matches = Arc::new(move |after: &Value, before: &Value| {
            let colour = color
                .clone()
                .unwrap_or_else(|| before["color"].as_str().unwrap_or("").to_lowercase());
            truthy(after) && truthy(before) && *after == json!({"dpi_xy": [dpi, dpi], "color": colour})
        });
        Ok(Change::new(build, &["dpi_xy", "dpi_colors"], extract, matches))
    }

    fn stages_extract() -> super::Extract {
        of_mouse(|s| json!({"dpi_stage": s.dpi_stage, "dpi_stage_count": s.dpi_stage_count}))
    }

    /// The stage in use (1-based); only a stage the DPI button cycles through.
    pub fn active_stage_change(&self, stage: i64) -> Result<Change, Refused> {
        self.active_stage_command(stage)?;
        let me = self.clone();
        let build = Arc::new(move |before: &Value| {
            let count = &before["dpi_stage_count"];
            if count.as_i64().is_none_or(|c| stage > c) {
                return Err(Refused(format!(
                    "stage {stage} is not one of the {} on the DPI button",
                    text::repr(count)
                )));
            }
            Ok(vec![me.active_stage_command(stage)?])
        });
        Ok(Change::new(
            build,
            &["profile"],
            Self::stages_extract(),
            before_with("dpi_stage", json!(stage)),
        ))
    }

    /// How many stages the DPI button cycles through; never fewer than the active stage.
    pub fn stage_count_change(&self, count: i64) -> Result<Change, Refused> {
        self.stage_count_command(count)?;
        let me = self.clone();
        let build = Arc::new(move |before: &Value| {
            let active = &before["dpi_stage"];
            if active.as_i64().is_none_or(|a| count < a) {
                return Err(Refused(format!(
                    "stage {} is active: choose it or a lower one first",
                    text::repr(active)
                )));
            }
            Ok(vec![me.stage_count_command(count)?])
        });
        Ok(Change::new(
            build,
            &["profile"],
            Self::stages_extract(),
            before_with("dpi_stage_count", json!(count)),
        ))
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
        let p = &self.params;
        let field = command[2];
        if field == self.active_stage_field || Some(field) == self.stage_count_field {
            return command.len() == 5 && (1..=p.stages).contains(&command[4]);
        }
        if field < p.stages {
            if command.len() != 9 {
                return false;
            }
            let dpi = dpi_value(u16::from_le_bytes([command[4], command[5]]));
            return (p.min..=p.max).contains(&dpi) && dpi.is_multiple_of(p.step);
        }
        false
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Mouse(m) = s else { return };
        let o = &self.params.offsets;
        let n = usize::from(self.params.stages);
        match read {
            "profile" => {
                let stage = p[o.active_stage];
                m.dpi_stage = (stage != 0).then_some(stage);
                m.dpi_stage_count = match o.stage_count {
                    Some(i) => Some(p[i]).filter(|count| (1..=self.params.stages).contains(count)),
                    None => Some(self.params.stages),
                };
            }
            "settings" => {
                // ff ff = not in this reply: mice with separate X / Y DPI report it only in dpi_xy
                m.dpi = (0..n)
                    .map(|i| match u16_at(p, o.dpi + 2 * i) {
                        0xffff => None,
                        raw => Some(dpi_value(raw)),
                    })
                    .collect();
            }
            "dpi_xy" => {
                m.dpi_xy = (0..n)
                    .map(|i| {
                        [
                            dpi_value(u16_at(p, o.dpi_xy + 4 * i)),
                            dpi_value(u16_at(p, o.dpi_xy + 2 + 4 * i)),
                        ]
                    })
                    .collect();
                if m.dpi.is_empty() || m.dpi.contains(&None) {
                    m.dpi = m.dpi_xy.iter().map(|xy| Some(xy[0])).collect();
                }
            }
            "dpi_colors" => {
                m.dpi_colors = (0..n)
                    .map(|i| {
                        let c = &p[o.dpi_colors + 3 * i..o.dpi_colors + 3 * i + 3];
                        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
                    })
                    .collect();
            }
            _ => {}
        }
    }
}
