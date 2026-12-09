//! Surface calibration and lift-off distance of a mouse, written together.
//!
//! - With a surface: `<prefix> 00 00 <surface id> <lift-off> 00 <p1 p2 p3>`, 10 bytes; only surface ids from
//!   devices.json's preset list (an unknown id could be a custom calibration, never overwritten). A lift-off
//!   write carries the surface id and parameters read just before in the same session, so the surface stays.
//! - Without one: `<prefix> <none> 00 <none> <lift-off>`, 6 bytes, `<none>` being `no_surface`.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{of_mouse, one_prefix, truthy, unnamed, with, Capability, Change, Confirmed, NamedValue, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.surface`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceParams {
    offsets: SurfaceOffsets,
    write: String,
    read: String,
    liftoff: Vec<NamedValue>,
    #[serde(deserialize_with = "hex::de_byte")]
    no_surface: u8,
    surfaces: Vec<SurfacePreset>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceOffsets {
    surface: usize,
    liftoff: usize,
    params: usize,
}

/// One preset surface and the parameters written with it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfacePreset {
    #[serde(deserialize_with = "hex::de_byte")]
    id: u8,
    name: String,
    #[serde(deserialize_with = "hex::de_bytes")]
    params: Vec<u8>,
}

/// The surface capability of one model.
#[derive(Clone)]
pub struct Surface {
    prefixes: Vec<Vec<u8>>,
    params: SurfaceParams,
    confirmed: Confirmed,
}

impl Surface {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &SurfaceParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        Ok(Surface {
            prefixes: vec![one_prefix(device, &params.write)?],
            params: params.clone(),
            confirmed,
        })
    }

    /// The id the mouse reports without a surface.
    pub fn no_surface(&self) -> u8 {
        self.params.no_surface
    }

    /// The preset ids with their names, in devices.json's order.
    pub fn surfaces(&self) -> Vec<(u8, &str)> {
        self.params.surfaces.iter().map(|s| (s.id, s.name.as_str())).collect()
    }

    /// The lift-off names, in devices.json's order.
    pub fn liftoff_names(&self) -> Vec<&str> {
        self.params.liftoff.iter().map(NamedValue::name).collect()
    }

    fn preset(&self, id: i64) -> Option<&SurfacePreset> {
        self.params.surfaces.iter().find(|s| i64::from(s.id) == id)
    }

    /// The parameters written with a preset as hex (`None` for no surface); the outer `None`: not a preset.
    pub fn surface_params(&self, id: i64) -> Option<Option<String>> {
        if id == i64::from(self.params.no_surface) {
            return Some(None);
        }
        self.preset(id).map(|s| Some(hex::format(&s.params)))
    }

    /// A surface for people: its preset name, "None (no calibration)" or "unknown (0x..)".
    pub fn surface_name(&self, id: Option<i64>) -> Option<String> {
        let id = id?;
        if id == i64::from(self.params.no_surface) {
            return Some("None (no calibration)".into());
        }
        Some(
            self.preset(id)
                .map_or_else(|| format!("unknown (0x{id:02x})"), |s| s.name.clone()),
        )
    }

    fn liftoff_code(&self, liftoff: Option<&str>) -> Result<u8, Refused> {
        self.params
            .liftoff
            .iter()
            .find(|l| Some(l.name()) == liftoff)
            .map(NamedValue::value)
            .ok_or_else(|| Refused(format!("lift-off {} is not low or high", text::quote_opt(liftoff))))
    }

    /// Lift-off, keeping the surface as read (id and parameters as hex). Refused for a surface Squire does not
    /// know, so a custom calibration is never overwritten.
    pub fn liftoff_command(
        &self,
        liftoff: Option<&str>,
        surface_id: Option<i64>,
        surface_params: Option<&str>,
    ) -> Result<Vec<u8>, Refused> {
        let code = self.liftoff_code(liftoff)?;
        let none = self.params.no_surface;
        let mut command = self.prefixes[0].clone();
        let params = surface_params.and_then(text::from_hex).filter(|p| p.len() == 3);
        match (surface_id, params) {
            (Some(id), _) if id == i64::from(none) => command.extend([none, 0x00, none, code]),
            (Some(id), Some(params)) if self.preset(id).is_some() => {
                command.extend([0x00, 0x00, id as u8, code, 0x00]);
                command.extend(params);
            }
            _ => {
                return Err(Refused(format!(
                    "surface {}: lift-off not written, so the surface setting is kept",
                    self.surface_name(surface_id).unwrap_or_else(|| "not read".into())
                )))
            }
        }
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// A preset surface (or none) with its parameters, keeping `liftoff`.
    pub fn surface_command(&self, surface_id: i64, liftoff: Option<&str>) -> Result<Vec<u8>, Refused> {
        let params = self
            .surface_params(surface_id)
            .ok_or_else(|| Refused(format!("surface {surface_id} is not one of Armoury Crate's presets")))?;
        self.liftoff_command(liftoff, Some(surface_id), params.as_deref())
    }

    fn extract() -> super::Extract {
        of_mouse(|s| json!({"liftoff": s.liftoff, "surface_id": s.surface_id, "surface_params": s.surface_params}))
    }

    /// Lift-off low / high: the surface read just before is written back unchanged; the read-back must show the
    /// new lift-off and the same surface.
    pub fn liftoff_change(&self, liftoff: &str) -> Result<Change, Refused> {
        self.liftoff_code(Some(liftoff))?;
        let me = self.clone();
        let wanted = liftoff.to_owned();
        let build = Arc::new(move |before: &Value| {
            Ok(vec![me.liftoff_command(
                Some(&wanted),
                before["surface_id"].as_i64(),
                before["surface_params"].as_str(),
            )?])
        });
        let wanted = json!(liftoff);
        let matches = Arc::new(move |after: &Value, before: &Value| {
            truthy(after) && truthy(before) && *after == with(before, &[("liftoff", wanted.clone())])
        });
        Ok(Change::new(build, &[&self.params.read], Self::extract(), matches))
    }

    /// Pick a preset surface or none, keeping the lift-off read just before. Refused while the mouse has a
    /// surface Squire does not know: it may be a calibration.
    pub fn surface_change(&self, surface_id: i64) -> Result<Change, Refused> {
        let params = self
            .surface_params(surface_id)
            .ok_or_else(|| Refused(format!("surface {surface_id} is not one of Armoury Crate's presets")))?;
        let me = self.clone();
        let build = Arc::new(move |before: &Value| {
            let current = before["surface_id"].as_i64();
            if current.and_then(|id| me.surface_params(id)).is_none() {
                return Err(Refused(format!(
                    "the mouse has surface {}: not replaced, it may be a calibration",
                    text::opt(me.surface_name(current))
                )));
            }
            Ok(vec![me.surface_command(surface_id, before["liftoff"].as_str())?])
        });
        let matches = Arc::new(move |after: &Value, before: &Value| {
            truthy(after)
                && truthy(before)
                && *after == json!({"liftoff": before["liftoff"], "surface_id": surface_id, "surface_params": params})
        });
        Ok(Change::new(build, &[&self.params.read], Self::extract(), matches))
    }
}

impl Capability for Surface {
    fn name(&self) -> &'static str {
        "surface"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        let none = self.params.no_surface;
        let liftoff_ok = |code: &u8| self.params.liftoff.iter().any(|l| l.value() == *code);
        match command {
            [_, _, a, 0x00, b, liftoff] => *a == none && *b == none && liftoff_ok(liftoff),
            [_, _, 0x00, 0x00, surface, liftoff, 0x00, _, _, _] => {
                self.params.surfaces.iter().any(|s| s.id == *surface) && liftoff_ok(liftoff)
            }
            _ => false,
        }
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Mouse(m) = s else { return };
        if read != self.params.read {
            return;
        }
        let o = &self.params.offsets;
        let (surface, liftoff) = (p[o.surface], p[o.liftoff]);
        m.liftoff = Some(
            self.params
                .liftoff
                .iter()
                .find(|l| l.value() == liftoff)
                .map_or_else(|| unnamed(liftoff), |l| l.name().to_owned()),
        );
        m.surface_id = Some(surface);
        m.surface_params = (surface != self.params.no_surface).then(|| hex::format(&p[o.params..o.params + 3]));
    }
}
