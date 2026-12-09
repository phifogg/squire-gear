//! LED zones of a mouse (logo, wheel, side): mode, brightness and colour per zone, stored with the save command.
//!
//! The write is `<prefix> <zone> 00 <mode> <brightness %> <r g b> 00 00 00`, 12 bytes. Only zones, and only modes
//! marked writable, that devices.json lists are accepted; brightness is a percentage. The save command (stores
//! the settings in flash) belongs to this capability too and is accepted as it is.

use serde::Deserialize;

use super::{one_prefix, Capability, Refused};
use crate::hex;
use crate::registry::Device;

/// devices.json `capabilities.led_zones`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // offsets are read by the reply parser (phase 2)
pub struct LedZonesParams {
    /// Offsets in a zone's read reply: mode, brightness, colour (3 bytes), speed.
    offsets: LedOffsets,
    write: String,
    save: String,
    zones: Vec<Zone>,
    modes: Vec<Mode>,
}

impl LedZonesParams {
    /// Name of the save command.
    pub fn save(&self) -> &str {
        &self.save
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
struct LedOffsets {
    mode: usize,
    brightness: usize,
    color: usize,
    speed: usize,
}

/// One zone: its name, its index in the write, and the read that shows it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // name and read are used by the builder and parser (phase 2)
struct Zone {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    index: u8,
    read: String,
}

/// One mode the device reports; only writable ones are sent.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // the name is used by the builder (phase 2)
struct Mode {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
    writable: bool,
}

/// The LED zones of one model.
pub struct LedZones {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    save: Vec<u8>,
    zone_indexes: Vec<u8>,
    writable_modes: Vec<u8>,
}

impl LedZones {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &LedZonesParams, device: &Device) -> Result<Self, Refused> {
        let write_prefix = one_prefix(device, &params.write)?;
        let save = one_prefix(device, &params.save)?;
        Ok(LedZones {
            prefixes: vec![write_prefix.clone(), save.clone()],
            write_prefix,
            save,
            zone_indexes: params.zones.iter().map(|z| z.index).collect(),
            writable_modes: params.modes.iter().filter(|m| m.writable).map(|m| m.value).collect(),
        })
    }
}

impl Capability for LedZones {
    fn name(&self) -> &'static str {
        "led_zones"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        if command == self.save {
            return true;
        }
        command.len() == 12
            && command[..2] == self.write_prefix[..]
            && self.zone_indexes.contains(&command[2])
            && command[3] == 0
            && self.writable_modes.contains(&command[4])
            && command[5] <= 100 // brightness %
            && command[9..] == [0, 0, 0]
    }
}
