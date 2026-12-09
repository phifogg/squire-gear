//! LED zones of a mouse (logo, wheel, side): mode, brightness and colour per zone, stored with the save command.
//!
//! The write is `<prefix> <zone> 00 <mode> <brightness %> <r g b> 00 00 00`, 12 bytes. Only zones, and only modes
//! marked writable, that devices.json lists are accepted; brightness is a percentage. The save command (stores
//! the settings in flash) belongs to this capability too and is accepted as it is. No speed byte: the Keris
//! stores it but shows no difference.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{of_mouse, one_prefix, unnamed, Capability, Change, Confirmed, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::{Led, Settings};
use crate::text;

/// devices.json `capabilities.led_zones`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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
struct LedOffsets {
    mode: usize,
    brightness: usize,
    color: usize,
    speed: usize,
}

/// One zone: its name, its index in the write, and the read that shows it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    index: u8,
    read: String,
}

/// One mode the device reports; only writable ones are sent.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mode {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
    writable: bool,
}

/// Modes whose colour the read-back must show (the others ignore it).
const COLOUR_CHECKED: &[&str] = &["static", "breathing", "react"];

/// The LED zones of one model.
pub struct LedZones {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    save: Vec<u8>,
    params: LedZonesParams,
    confirmed: Confirmed,
}

impl LedZones {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &LedZonesParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        let write_prefix = one_prefix(device, &params.write)?;
        let save = one_prefix(device, &params.save)?;
        Ok(LedZones {
            prefixes: vec![write_prefix.clone(), save.clone()],
            write_prefix,
            save,
            params: params.clone(),
            confirmed,
        })
    }

    /// Zone names in devices.json's order.
    pub fn zones(&self) -> Vec<&str> {
        self.params.zones.iter().map(|z| z.name.as_str()).collect()
    }

    /// Every mode name the device reports, in devices.json's order.
    pub fn modes(&self) -> Vec<&str> {
        self.params.modes.iter().map(|m| m.name.as_str()).collect()
    }

    /// The modes Squire writes.
    pub fn write_modes(&self) -> Vec<&str> {
        self.params
            .modes
            .iter()
            .filter(|m| m.writable)
            .map(|m| m.name.as_str())
            .collect()
    }

    fn write_mode(&self, name: &str) -> Option<u8> {
        self.params
            .modes
            .iter()
            .find(|m| m.writable && m.name == name)
            .map(|m| m.value)
    }

    /// One zone's write; `color` is `#rrggbb` (the `#` may be left out).
    pub fn command(&self, zone: &str, mode: &str, brightness: i64, color: &str) -> Result<Vec<u8>, Refused> {
        let index = self
            .params
            .zones
            .iter()
            .find(|z| z.name == zone)
            .map(|z| z.index)
            .ok_or_else(|| Refused(format!("unknown LED zone {}", text::quote(zone))))?;
        let mode_byte = self
            .write_mode(mode)
            .ok_or_else(|| Refused(format!("LED effect {} is not supported", text::quote(mode))))?;
        if !(0..=100).contains(&brightness) {
            return Err(Refused("brightness must be 0-100 %".into()));
        }
        let rgb = text::rgb_bytes(&text::rgb(Some(color), "colour")?);
        let mut command = self.write_prefix.clone();
        command.extend([index, 0x00, mode_byte, brightness as u8]);
        command.extend(rgb);
        command.extend([0x00, 0x00, 0x00]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// One zone's edit; the read-back must show the mode, and the brightness and colour where they count.
    pub fn change(&self, zone: &str, mode: &str, brightness: i64, color: &str) -> Result<Change, Refused> {
        let command = self.command(zone, mode, brightness, color)?;
        let wanted = Led {
            mode: mode.to_owned(),
            brightness: brightness as u8,
            color: format!("#{}", hex::format(&command[6..9]).replace(' ', "")),
        };
        let read = format!("led_{zone}");
        let zone = zone.to_owned();
        Ok(Change::fixed(
            vec![command],
            &[&read],
            of_mouse(move |s| s.leds.get(&zone).map_or(Value::Null, |led| json!(led))),
            Arc::new(move |after, _| led_matches(&wanted, after)),
        ))
    }
}

/// Whether a zone read back shows `wanted`: off ignores the rest; the colour counts only where the mode shows it.
fn led_matches(wanted: &Led, after: &Value) -> bool {
    let Ok(actual) = serde_json::from_value::<Led>(after.clone()) else {
        return false;
    };
    if actual.mode != wanted.mode {
        return false;
    }
    if wanted.mode == "off" {
        return true;
    }
    actual.brightness == wanted.brightness
        && (!COLOUR_CHECKED.contains(&wanted.mode.as_str()) || actual.color == wanted.color)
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
            && self.params.zones.iter().any(|z| z.index == command[2])
            && command[3] == 0
            && self.params.modes.iter().any(|m| m.writable && m.value == command[4])
            && command[5] <= 100 // brightness %
            && command[9..] == [0, 0, 0]
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Mouse(m) = s else { return };
        let Some(zone) = self.params.zones.iter().find(|z| z.read == read) else {
            return;
        };
        let o = &self.params.offsets;
        let mode = p[o.mode];
        let name = self
            .params
            .modes
            .iter()
            .find(|x| x.value == mode)
            .map_or_else(|| unnamed(mode), |x| x.name.clone());
        m.leds.insert(
            zone.name.clone(),
            Led {
                mode: name,
                brightness: p[o.brightness],
                color: format!("#{:02x}{:02x}{:02x}", p[o.color], p[o.color + 1], p[o.color + 2]),
            },
        );
        m.led_speed_raw.insert(zone.name.clone(), p[o.speed]);
    }
}
