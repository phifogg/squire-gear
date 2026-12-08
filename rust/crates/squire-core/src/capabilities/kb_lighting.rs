//! Keyboard lighting: the effect with its options, stored with the save command. Only the effect can be read back;
//! colour and brightness are not readable on the keyboards known so far.
//!
//! Writes start with `<prefix> <effect id>`; the effect decides the layout (effect names below are devices.json's):
//! - single colour (static, breathing, color-cycle, reactive): `<prefix> <id> 00 <speed> <brightness %> 00 ff ff
//!   <r g b>`, 12 bytes; color-cycle has no colour to pick, so its RGB is zero.
//! - with colour options (starry-night, current, raindrop): `<prefix> <id> 00 <speed> <brightness %> <colour mode>
//!   ff ff <r g b> <r g b second> <r g b background>`, 18 bytes; the second colour is zero in single-colour mode.
//! - gradients (rainbow, ripple): up to three chunks, byte `[3]` = 02, 01, 00. The first is `<speed> <brightness %> 00
//!   <direction> <thickness> <stop count>` plus 2 stops, the others up to 4 stops each; a stop is `<position %>
//!   <r g b>` with the position 1..=100.
//! - quicksand: chunk 01 `<speed> <brightness %> <mode> <direction> ff` + 3 RGB triples (18 bytes), chunk 00 3 more
//!   triples (13 bytes).
//!
//! Speeds, colour modes, directions and thickness are the byte values devices.json lists for the effect; an effect
//! marked `"writable": false` is never written. The save command belongs to this capability and is accepted as it is.

use serde::Deserialize;

use super::{one_prefix, Capability, MinMax, NamedValue, Refused};
use crate::hex;
use crate::registry::Device;

/// Effects with one colour (or none) in a single 12-byte packet.
const SINGLE_COLOUR: &[&str] = &[
    "static",
    "breathing",
    "color-cycle",
    "reactive",
    "starry-night",
    "current",
    "raindrop",
];
/// Single-colour effects that also take a colour mode, a second colour and a background (18 bytes).
const OPTION_EFFECTS: &[&str] = &["starry-night", "current", "raindrop"];
/// Effects without a colour to pick.
const COLOURLESS: &[&str] = &["color-cycle", "rainbow", "ripple", "quicksand", "off"];
/// The colour mode in which the second colour stays zero.
const SINGLE_MODE: &str = "single";
const QUICKSAND: &str = "quicksand";

/// devices.json `capabilities.kb_lighting`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // presets, scale and off brightness are used by the builders (phase 2)
pub struct KbLightingParams {
    write: String,
    save: String,
    effects: Vec<Effect>,
    off_brightness: u8,
    colour_modes: Vec<NamedValue>,
    gradient_stops: MinMax<u8>,
    gradients: Vec<Gradient>,
    directions: Vec<Directions>,
    thickness: Vec<NamedValue>,
    quicksand_scale: Vec<String>,
    quicksand_modes: Vec<NamedValue>,
}

impl KbLightingParams {
    /// Name of the save command.
    pub fn save(&self) -> &str {
        &self.save
    }
}

/// One effect as the keyboard reports it; speeds only for writable ones.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    id: u8,
    writable: Option<bool>,
    speeds: Option<Vec<NamedValue>>,
}

/// A gradient preset: stops of (position %, "rrggbb").
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // used by the builders (phase 2)
struct Gradient {
    name: String,
    stops: Vec<(u8, String)>,
}

/// The direction bytes one effect takes.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Directions {
    effect: String,
    values: Vec<NamedValue>,
}

/// An effect that can be written: its name and the speed bytes it takes.
struct WritableEffect {
    name: String,
    id: u8,
    speeds: Vec<u8>,
}

/// The lighting capability of one keyboard model.
pub struct KbLighting {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    save: Vec<u8>,
    effects: Vec<WritableEffect>,
    colour_modes: Vec<u8>,
    single_mode: Option<u8>,
    stop_count: MinMax<u8>,
    /// Direction bytes per effect name.
    directions: Vec<(String, Vec<u8>)>,
    thickness: Vec<u8>,
    quicksand_modes: Vec<u8>,
}

impl KbLighting {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &KbLightingParams, device: &Device) -> Result<Self, Refused> {
        let write_prefix = one_prefix(device, &params.write)?;
        let save = one_prefix(device, &params.save)?;
        let values = |list: &[NamedValue]| list.iter().map(NamedValue::value).collect::<Vec<u8>>();
        Ok(KbLighting {
            prefixes: vec![write_prefix.clone(), save.clone()],
            write_prefix,
            save,
            effects: params
                .effects
                .iter()
                .filter(|e| e.writable != Some(false))
                .map(|e| WritableEffect {
                    name: e.name.clone(),
                    id: e.id,
                    speeds: e.speeds.as_deref().map(values).unwrap_or_default(),
                })
                .collect(),
            colour_modes: values(&params.colour_modes),
            single_mode: params
                .colour_modes
                .iter()
                .find(|m| m.name() == SINGLE_MODE)
                .map(NamedValue::value),
            stop_count: params.gradient_stops,
            directions: params
                .directions
                .iter()
                .map(|d| (d.effect.clone(), values(&d.values)))
                .collect(),
            thickness: values(&params.thickness),
            quicksand_modes: values(&params.quicksand_modes),
        })
    }

    fn directions_of(&self, effect: &str) -> &[u8] {
        self.directions
            .iter()
            .find(|(name, _)| name == effect)
            .map_or(&[], |(_, values)| values)
    }
}

/// Stops of 4 bytes each, every position 1..=100 %.
fn stops_ok(stops: &[u8]) -> bool {
    stops.len().is_multiple_of(4) && stops.chunks(4).all(|stop| (1..=100).contains(&stop[0]))
}

impl Capability for KbLighting {
    fn name(&self) -> &'static str {
        "kb_lighting"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        if command == self.save {
            return true;
        }
        if command.len() < 4 || command[..2] != self.write_prefix[..] {
            return false;
        }
        // the first writable effect with this id, as the keyboard numbers them
        let Some(effect) = self.effects.iter().find(|e| e.id == command[2]) else {
            return false;
        };
        let name = effect.name.as_str();
        let speed_ok = |b: u8| effect.speeds.contains(&b);
        if OPTION_EFFECTS.contains(&name) {
            return command.len() == 18
                && command[3] == 0
                && speed_ok(command[4])
                && command[5] <= 100
                && self.colour_modes.contains(&command[6])
                && command[7..9] == [0xff, 0xff]
                // single colour mode: no second colour; a model without that mode gets none of these writes
                && match self.single_mode {
                    Some(single) => command[6] != single || command[12..15] == [0, 0, 0],
                    None => false,
                };
        }
        if SINGLE_COLOUR.contains(&name) {
            return command.len() == 12
                && command[3] == 0
                && speed_ok(command[4])
                && command[5] <= 100
                && command[6..9] == [0x00, 0xff, 0xff]
                && (!COLOURLESS.contains(&name) || command[9..] == [0, 0, 0]);
        }
        if name == QUICKSAND {
            if command[3] == 0x01 {
                return command.len() == 18
                    && speed_ok(command[4])
                    && command[5] <= 100
                    && self.quicksand_modes.contains(&command[6])
                    && self.directions_of(QUICKSAND).contains(&command[7])
                    && command[8] == 0xff;
            }
            return command[3] == 0x00 && command.len() == 13;
        }
        // a gradient chunk: 02 = header + 2 stops, 01 / 00 = up to 4 stops each
        match command[3] {
            0x02 => {
                let [speed, brightness, 0x00, direction, thickness, count, stops @ ..] = &command[4..] else {
                    return false;
                };
                speed_ok(*speed)
                    && *brightness <= 100
                    && self.directions_of(name).contains(direction)
                    && self.thickness.contains(thickness)
                    && (self.stop_count.min..=self.stop_count.max).contains(count)
                    && stops.len() == 8
                    && stops_ok(stops)
            }
            0x01 | 0x00 => command.len() - 4 <= 16 && stops_ok(&command[4..]),
            _ => false,
        }
    }
}
