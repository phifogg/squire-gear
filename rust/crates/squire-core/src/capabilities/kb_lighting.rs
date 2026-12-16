//! Keyboard lighting: the effect with its options, stored with the save command. Only the effect can be read back;
//! colour and brightness are not readable on the keyboards known so far.
//!
//! Writes start with `<prefix> <effect id>`; the effect decides the layout (effect names below are devices.json's):
//! - single colour (static, breathing, color-cycle, reactive): `<prefix> <id> 00 <speed> <brightness %> 00 ff ff
//!   <r g b>`, 12 bytes; color-cycle has no colour to pick, so its RGB is zero.
//! - with colour options (starry-night, current, raindrop): `<prefix> <id> 00 <speed> <brightness %> <colour mode>
//!   ff ff <r g b> <r g b second> <r g b background>`, 18 bytes; the second colour is zero in single-colour mode.
//! - gradients (rainbow, ripple): three chunks, byte `[3]` = 02, 01, 00. The first is `<speed> <brightness %> 00
//!   <direction> <thickness> <stop count>` plus 2 stops, the others up to 4 stops each; a stop is `<position %>
//!   <r g b>` with the position 1..=100.
//! - quicksand: chunk 01 `<speed> <brightness %> <mode> <direction> ff` + 3 RGB triples (18 bytes), chunk 00 3 more
//!   triples (13 bytes).
//!
//! "off" is not an effect of its own: Armoury Crate's lighting switch sends a black static at a low brightness, and
//! the keyboard then reads static. Speeds, colour modes, directions and thickness are the byte values devices.json
//! lists for the effect; an effect marked `"writable": false` is never written. The save command belongs to this
//! capability and is accepted as it is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{before_with, of_keyboard, one_prefix, Capability, Change, Confirmed, MinMax, NamedValue, Refused};
use crate::hex;
use crate::registry::Device;
use crate::text;

/// What Squire calls the black static that switches the lighting off.
pub const OFF: &str = "off";
/// Effects with one colour (or none) in a single packet.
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
/// Effects drawn from gradient stops.
const GRADIENT_EFFECTS: &[&str] = &["rainbow", "ripple"];
/// Effects without a colour to pick.
const COLOURLESS: &[&str] = &["color-cycle", "rainbow", "ripple", "quicksand", OFF];
/// The colour mode in which the second colour stays zero.
const SINGLE_MODE: &str = "single";
const QUICKSAND: &str = "quicksand";
/// Armoury Crate's second colour when switching to double.
const SECOND_COLOUR: &str = "#ff00ff";
/// The gradient used when none is given.
const DEFAULT_GRADIENT: &str = "spectrum";

/// devices.json `capabilities.kb_lighting`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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

    /// Effect id -> name, for every effect the keyboard reports.
    pub fn modes(&self) -> BTreeMap<u8, String> {
        self.effects.iter().map(|e| (e.id, e.name.clone())).collect()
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

/// The options of a lighting edit as people give them; `None` = the effect's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightingOptions {
    /// `#rrggbb` (white when not given).
    pub color: Option<String>,
    /// A speed name of the effect.
    pub speed: Option<String>,
    /// A preset name or `POS:RRGGBB,...` (rainbow, ripple).
    pub gradient: Option<String>,
    /// A direction name of the effect (rainbow, ripple, quicksand).
    pub direction: Option<String>,
    /// A thickness name (rainbow, ripple).
    pub thickness: Option<String>,
    /// Colour mode: single / double / random (starry night, current, raindrop) or scale / random (quicksand).
    pub mode: Option<String>,
    /// Second colour (double and random modes).
    pub color2: Option<String>,
    /// Background colour; `#000000` = off.
    pub background: Option<String>,
}

/// The lighting as Squire writes it, validated and normalised: colours `#rrggbb` lower case (`#000000` for an
/// effect without one), the speed actually sent, and `None` for every field the effect does not use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingValue {
    /// Effect name, or "off".
    pub effect: String,
    /// Brightness in %.
    pub brightness: u8,
    /// The colour.
    pub color: Option<String>,
    /// The speed name.
    pub speed: Option<String>,
    /// Gradient preset name or custom stops, canonical.
    pub gradient: Option<String>,
    /// Direction name.
    pub direction: Option<String>,
    /// Thickness name.
    pub thickness: Option<String>,
    /// Colour mode.
    pub mode: Option<String>,
    /// Second colour.
    pub color2: Option<String>,
    /// Background colour; `None` = off.
    pub background: Option<String>,
}

impl LightingValue {
    /// The options this value was made from, for `KbLighting::value` again (a remembered or pending value).
    pub fn options(&self) -> LightingOptions {
        LightingOptions {
            color: self.color.clone(),
            speed: self.speed.clone(),
            gradient: self.gradient.clone(),
            direction: self.direction.clone(),
            thickness: self.thickness.clone(),
            mode: self.mode.clone(),
            color2: self.color2.clone(),
            background: self.background.clone(),
        }
    }
}

/// The byte of a name among named values.
fn byte_of(values: &[NamedValue], name: &str) -> Option<u8> {
    values.iter().find(|v| v.name() == name).map(NamedValue::value)
}

fn names(values: &[NamedValue]) -> String {
    values.iter().map(NamedValue::name).collect::<Vec<_>>().join(", ")
}

/// `value`, or the first choice when not given; refused if it is not one of `choices`.
fn pick(what: &str, value: Option<&str>, choices: &[NamedValue]) -> Result<String, Refused> {
    let value = value
        .filter(|v| !v.is_empty())
        .or_else(|| choices.first().map(NamedValue::name))
        .unwrap_or_default();
    if byte_of(choices, value).is_none() {
        return Err(Refused(format!(
            "{what} {}: only {}",
            text::quote(value),
            names(choices)
        )));
    }
    Ok(value.to_owned())
}

/// Stops of 4 bytes each, every position 1..=100 %.
fn stops_ok(stops: &[u8]) -> bool {
    stops.len().is_multiple_of(4) && stops.chunks(4).all(|stop| (1..=100).contains(&stop[0]))
}

/// A colour that went through `text::rgb` as bytes; zero for none.
fn colour(c: Option<&str>) -> [u8; 3] {
    c.map_or([0; 3], text::rgb_bytes)
}

/// The lighting capability of one keyboard model.
pub struct KbLighting {
    prefixes: Vec<Vec<u8>>,
    write_prefix: Vec<u8>,
    save: Vec<u8>,
    params: KbLightingParams,
    confirmed: Confirmed,
}

impl KbLighting {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &KbLightingParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        let write_prefix = one_prefix(device, &params.write)?;
        let save = one_prefix(device, &params.save)?;
        Ok(KbLighting {
            prefixes: vec![write_prefix.clone(), save.clone()],
            write_prefix,
            save,
            params: params.clone(),
            confirmed,
        })
    }

    /// The writable effects with their speeds (name -> byte, devices.json's order).
    fn writable(&self) -> impl Iterator<Item = (&Effect, &[NamedValue])> {
        self.params
            .effects
            .iter()
            .filter(|e| e.writable != Some(false))
            .map(|e| (e, e.speeds.as_deref().unwrap_or_default()))
    }

    fn speeds_of(&self, effect: &str) -> Option<&[NamedValue]> {
        self.writable().find(|(e, _)| e.name == effect).map(|(_, s)| s)
    }

    /// The effect id Squire writes for a name: the last effect with that name, as the keyboard numbers them.
    fn id_of(&self, effect: &str) -> Option<u8> {
        let modes = self.params.modes();
        modes
            .iter()
            .filter(|(_, name)| *name == effect && self.speeds_of(name).is_some())
            .map(|(id, _)| *id)
            .next()
    }

    fn directions_of(&self, effect: &str) -> &[NamedValue] {
        self.params
            .directions
            .iter()
            .find(|d| d.effect == effect)
            .map_or(&[], |d| &d.values)
    }

    /// What Squire can set: the writable effects, then "off".
    pub fn effects(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.writable().map(|(e, _)| e.name.as_str()).collect();
        out.push(OFF);
        out
    }

    /// The speed names of an effect ("off" has static's).
    pub fn speeds(&self, effect: &str) -> Vec<&str> {
        self.speeds_of(effect_read(effect))
            .map(|s| s.iter().map(NamedValue::name).collect())
            .unwrap_or_default()
    }

    /// The direction names of an effect.
    pub fn directions(&self, effect: &str) -> Vec<&str> {
        self.directions_of(effect).iter().map(NamedValue::name).collect()
    }

    /// The thickness names.
    pub fn thickness(&self) -> Vec<&str> {
        self.params.thickness.iter().map(NamedValue::name).collect()
    }

    /// The colour mode names of starry night, current and raindrop.
    pub fn colour_modes(&self) -> Vec<&str> {
        self.params.colour_modes.iter().map(NamedValue::name).collect()
    }

    /// The colour mode names of quicksand.
    pub fn quicksand_modes(&self) -> Vec<&str> {
        self.params.quicksand_modes.iter().map(NamedValue::name).collect()
    }

    /// The gradient preset names.
    pub fn gradients(&self) -> Vec<&str> {
        self.params.gradients.iter().map(|g| g.name.as_str()).collect()
    }

    /// Quicksand's colour scale ("rrggbb" each), the one Armoury Crate sends.
    pub fn quicksand_scale(&self) -> &[String] {
        &self.params.quicksand_scale
    }

    /// The speed name for an effect: `speed`, or "normal" if it has one, else its only value.
    fn speed(&self, effect: &str, speed: Option<&str>) -> Result<String, Refused> {
        let speeds = self.speeds_of(effect_read(effect)).ok_or_else(|| {
            Refused(format!(
                "keyboard effect {} is not one Squire writes ({})",
                text::quote(effect),
                self.effects().join(", ")
            ))
        })?;
        let speed = match speed {
            Some(s) => s,
            None if byte_of(speeds, "normal").is_some() => "normal",
            None => speeds.first().map(NamedValue::name).unwrap_or_default(),
        };
        if byte_of(speeds, speed).is_none() {
            return Err(Refused(format!(
                "speed {} for {effect}: only {}",
                text::quote(speed),
                names(speeds)
            )));
        }
        Ok(speed.to_owned())
    }

    fn direction(&self, effect: &str, direction: Option<&str>) -> Result<String, Refused> {
        let directions = self.directions_of(effect);
        let direction = match direction {
            Some("left-to-right") => "right",
            Some("right-to-left") => "left",
            Some(d) if !d.is_empty() => d,
            _ => directions.first().map(NamedValue::name).unwrap_or_default(),
        };
        if byte_of(directions, direction).is_none() {
            return Err(Refused(format!(
                "direction {} for {effect}: only {}",
                text::quote(direction),
                names(directions)
            )));
        }
        Ok(direction.to_owned())
    }

    /// (position %, "rrggbb") per stop of a preset name or a custom gradient `POS:RRGGBB,POS:RRGGBB,...` (2..7
    /// stops, positions 1..=100 % ascending).
    pub fn gradient_stops(&self, gradient: Option<&str>) -> Result<Vec<(u8, String)>, Refused> {
        let gradient = gradient.filter(|g| !g.is_empty()).unwrap_or(DEFAULT_GRADIENT);
        if let Some(preset) = self.params.gradients.iter().find(|g| g.name == gradient) {
            return Ok(preset.stops.clone());
        }
        let shown = text::quote(gradient);
        if !gradient.contains(':') {
            return Err(Refused(format!(
                "gradient {shown}: one of {} or POS:RRGGBB,... ",
                self.gradients().join(", ")
            )));
        }
        let parse = |part: &str| -> Result<(i64, String), String> {
            let pieces: Vec<&str> = part.split(':').collect();
            let [pos, colour] = pieces[..] else {
                return Err(if pieces.len() < 2 {
                    format!("not enough values to unpack (expected 2, got {})", pieces.len())
                } else {
                    format!("too many values to unpack (expected 2, got {})", pieces.len())
                });
            };
            let pos = text::int(pos)
                .ok_or_else(|| format!("invalid literal for int() with base 10: {}", text::quote(pos)))?;
            Ok((pos, text::rgb(Some(colour), "gradient colour")?[1..].to_owned()))
        };
        let stops = gradient
            .split(',')
            .map(parse)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| Refused(format!("gradient {shown}: {e}")))?;
        let MinMax { min, max } = self.params.gradient_stops;
        if !(usize::from(min)..=usize::from(max)).contains(&stops.len()) {
            return Err(Refused(format!("gradient {shown}: {min} to {max} stops")));
        }
        let ascending = stops.windows(2).all(|w| w[0].0 < w[1].0);
        if !ascending || !stops.iter().all(|(p, _)| (1..=100).contains(p)) {
            return Err(Refused(format!("gradient {shown}: positions 1..100 %, ascending")));
        }
        Ok(stops.into_iter().map(|(p, c)| (p as u8, c)).collect())
    }

    /// A preset name, or the custom gradient written canonically (lower case, no spaces).
    pub fn gradient_name(&self, gradient: Option<&str>) -> Result<String, Refused> {
        let name = gradient.filter(|g| !g.is_empty()).unwrap_or(DEFAULT_GRADIENT);
        if self.params.gradients.iter().any(|g| g.name == name) {
            return Ok(name.to_owned());
        }
        let stops = self.gradient_stops(Some(name))?;
        Ok(stops
            .iter()
            .map(|(p, c)| format!("{p}:{c}"))
            .collect::<Vec<_>>()
            .join(","))
    }

    /// The lighting as Squire writes it, validated and normalised. Options the effect does not use are ignored
    /// (the window keeps them for a later effect).
    pub fn value(&self, effect: &str, brightness: i64, options: &LightingOptions) -> Result<LightingValue, Refused> {
        let o = options;
        let (brightness, color) = if effect == OFF {
            (i64::from(self.params.off_brightness), Some("#000000"))
        } else {
            (brightness, o.color.as_deref())
        };
        let speed = self.speed(effect, o.speed.as_deref())?;
        if !(0..=100).contains(&brightness) {
            return Err(Refused("brightness must be 0-100 %".into()));
        }
        let color = if COLOURLESS.contains(&effect) {
            "#000000".to_owned()
        } else {
            text::rgb(Some(color.filter(|c| !c.is_empty()).unwrap_or("#ffffff")), "colour")?
        };
        let mut value = LightingValue {
            effect: effect.to_owned(),
            brightness: brightness as u8,
            color: Some(color),
            speed: Some(speed),
            gradient: None,
            direction: None,
            thickness: None,
            mode: None,
            color2: None,
            background: None,
        };
        if GRADIENT_EFFECTS.contains(&effect) {
            value.gradient = Some(self.gradient_name(o.gradient.as_deref())?);
            value.direction = Some(self.direction(effect, o.direction.as_deref())?);
            value.thickness = Some(pick("thickness", o.thickness.as_deref(), &self.params.thickness)?);
        } else if effect == QUICKSAND {
            value.direction = Some(self.direction(effect, o.direction.as_deref())?);
            value.mode = Some(pick("colour mode", o.mode.as_deref(), &self.params.quicksand_modes)?);
        } else if OPTION_EFFECTS.contains(&effect) {
            let mode = pick("colour mode", o.mode.as_deref(), &self.params.colour_modes)?;
            if mode != SINGLE_MODE {
                let second = o.color2.as_deref().filter(|c| !c.is_empty()).unwrap_or(SECOND_COLOUR);
                value.color2 = Some(text::rgb(Some(second), "second colour")?);
            }
            value.mode = Some(mode);
            let background = match o.background.as_deref().filter(|c| !c.is_empty()) {
                Some(bg) => Some(text::rgb(Some(bg), "background")?),
                None => None,
            };
            value.background = background.filter(|bg| bg != "#000000");
        }
        Ok(value)
    }

    /// Every chunk for a normalised value, in sending order (one for a single-colour effect, three for a gradient,
    /// two for quicksand).
    pub fn packets(&self, value: &LightingValue) -> Result<Vec<Vec<u8>>, Refused> {
        let effect = effect_read(&value.effect);
        let unknown = || {
            Refused(format!(
                "keyboard effect {} is not one Squire writes",
                text::quote(effect)
            ))
        };
        let id = self.id_of(effect).ok_or_else(unknown)?;
        let speeds = self.speeds_of(effect).ok_or_else(unknown)?;
        let speed = byte_of(speeds, value.speed.as_deref().unwrap_or_default()).ok_or_else(|| {
            Refused(format!(
                "speed {} for {effect}",
                text::quote_opt(value.speed.as_deref())
            ))
        })?;
        let option = |what: &str, v: &Option<String>, values: &[NamedValue]| {
            byte_of(values, v.as_deref().unwrap_or_default())
                .ok_or_else(|| Refused(format!("{what} {} for {effect}", text::quote_opt(v.as_deref()))))
        };
        let brightness = value.brightness;
        let mut head = self.write_prefix.clone();
        head.push(id);
        let commands = if SINGLE_COLOUR.contains(&effect) {
            let mut command = head;
            let mode = if OPTION_EFFECTS.contains(&effect) {
                option("colour mode", &value.mode, &self.params.colour_modes)?
            } else {
                0x00
            };
            command.extend([0x00, speed, brightness, mode, 0xff, 0xff]);
            command.extend(colour(value.color.as_deref()));
            if OPTION_EFFECTS.contains(&effect) {
                command.extend(colour(value.color2.as_deref()));
                command.extend(colour(value.background.as_deref()));
            }
            vec![command]
        } else if effect == QUICKSAND {
            let scale = self
                .params
                .quicksand_scale
                .iter()
                .map(|c| text::from_hex(c).unwrap_or_default())
                .collect::<Vec<_>>();
            let mut first = head.clone();
            first.extend([
                0x01,
                speed,
                brightness,
                option("colour mode", &value.mode, &self.params.quicksand_modes)?,
                option("direction", &value.direction, self.directions_of(effect))?,
                0xff,
            ]);
            first.extend(scale.iter().take(3).flatten());
            let mut second = head;
            second.push(0x00);
            second.extend(scale.iter().skip(3).flatten());
            vec![first, second]
        } else {
            let stops = self.gradient_stops(value.gradient.as_deref())?;
            let packed: Vec<Vec<u8>> = stops
                .iter()
                .map(|(p, c)| {
                    let mut stop = vec![*p];
                    stop.extend(text::from_hex(c).unwrap_or_default());
                    stop
                })
                .collect();
            let chunk = |range: std::ops::Range<usize>| -> Vec<u8> {
                packed
                    .iter()
                    .take(range.end)
                    .skip(range.start)
                    .flatten()
                    .copied()
                    .collect()
            };
            let mut first = head.clone();
            first.extend([
                0x02,
                speed,
                brightness,
                0x00,
                option("direction", &value.direction, self.directions_of(effect))?,
                option("thickness", &value.thickness, &self.params.thickness)?,
                stops.len() as u8,
            ]);
            first.extend(chunk(0..2));
            let mut second = head.clone();
            second.push(0x01);
            second.extend(chunk(2..6));
            let mut third = head;
            third.push(0x00);
            third.extend(chunk(6..10));
            vec![first, second, third]
        };
        commands
            .into_iter()
            .map(|c| {
                let allowed = self.allows(&c);
                self.confirmed.checked(c, allowed)
            })
            .collect()
    }

    /// Write a normalised value; the read-back is the effect the keyboard reports (same profile, new effect).
    pub fn change(&self, value: &LightingValue) -> Result<Change, Refused> {
        let read = effect_read(&value.effect).to_owned();
        Ok(Change::fixed(
            self.packets(value)?,
            &["profile"],
            of_keyboard(|s| json!({"light_mode": s.light_mode, "profile": s.profile})),
            before_with("light_mode", Value::String(read)),
        ))
    }
}

/// The effect the keyboard reports after `effect` was written ("off" is a black static).
pub fn effect_read(effect: &str) -> &str {
    if effect == OFF {
        "static"
    } else {
        effect
    }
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
        // the effect the keyboard reports for this id (the last one listed), if Squire writes it
        let modes = self.params.modes();
        let Some(name) = modes.get(&command[2]) else {
            return false;
        };
        let name = name.as_str();
        let Some(speeds) = self.speeds_of(name) else {
            return false;
        };
        let speed_ok = |b: u8| speeds.iter().any(|s| s.value() == b);
        let in_list = |values: &[NamedValue], b: u8| values.iter().any(|v| v.value() == b);
        if OPTION_EFFECTS.contains(&name) {
            return command.len() == 18
                && command[3] == 0
                && speed_ok(command[4])
                && command[5] <= 100
                && in_list(&self.params.colour_modes, command[6])
                && command[7..9] == [0xff, 0xff]
                // single colour mode: no second colour; a model without that mode gets none of these writes
                && match byte_of(&self.params.colour_modes, SINGLE_MODE) {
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
                    && in_list(&self.params.quicksand_modes, command[6])
                    && in_list(self.directions_of(QUICKSAND), command[7])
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
                let MinMax { min, max } = self.params.gradient_stops;
                speed_ok(*speed)
                    && *brightness <= 100
                    && in_list(self.directions_of(name), *direction)
                    && in_list(&self.params.thickness, *thickness)
                    && (min..=max).contains(count)
                    && stops.len() == 8
                    && stops_ok(stops)
            }
            0x01 | 0x00 => command.len() - 4 <= 16 && stops_ok(&command[4..]),
            _ => false,
        }
    }
}
