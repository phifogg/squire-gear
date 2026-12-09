//! Surface calibration and lift-off distance of a mouse, written together.
//!
//! - With a surface: `<prefix> 00 00 <surface id> <lift-off> 00 <p1 p2 p3>`, 10 bytes; only surface ids from
//!   devices.json's preset list (an unknown id could be a custom calibration). The parameters are the ones read
//!   just before, so they are not checked here.
//! - Without one: `<prefix> <none> 00 <none> <lift-off>`, 6 bytes, `<none>` being `no_surface`.

use serde::Deserialize;

use super::{one_prefix, Capability, NamedValue, Refused};
use crate::hex;
use crate::registry::Device;

/// devices.json `capabilities.surface`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // offsets and read are used by the reply parser (phase 2)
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
#[allow(dead_code)] // read by the reply parser (phase 2)
struct SurfaceOffsets {
    surface: usize,
    liftoff: usize,
    params: usize,
}

/// One preset surface and the parameters written with it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // name and params are used by the builder (phase 2)
struct SurfacePreset {
    #[serde(deserialize_with = "hex::de_byte")]
    id: u8,
    name: String,
    #[serde(deserialize_with = "hex::de_bytes")]
    params: Vec<u8>,
}

/// The surface capability of one model.
pub struct Surface {
    prefixes: Vec<Vec<u8>>,
    no_surface: u8,
    liftoff_codes: Vec<u8>,
    surface_ids: Vec<u8>,
}

impl Surface {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &SurfaceParams, device: &Device) -> Result<Self, Refused> {
        Ok(Surface {
            prefixes: vec![one_prefix(device, &params.write)?],
            no_surface: params.no_surface,
            liftoff_codes: params.liftoff.iter().map(NamedValue::value).collect(),
            surface_ids: params.surfaces.iter().map(|s| s.id).collect(),
        })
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
        let none = self.no_surface;
        match command {
            [_, _, a, 0x00, b, liftoff] => *a == none && *b == none && self.liftoff_codes.contains(liftoff),
            [_, _, 0x00, 0x00, surface, liftoff, 0x00, _, _, _] => {
                self.surface_ids.contains(surface) && self.liftoff_codes.contains(liftoff)
            }
            _ => false,
        }
    }
}
