//! A controller's light zones (the Raikiri II's left, right and logo): effect, brightness, colour, direction,
//! random colours and speed per zone, or one setting for every zone at once.
//!
//! The write is `<prefix> <zone> 00 <effect> <brightness %> <r g b> <direction> <random> <speed>` (ASUS Gear
//! Link's `setLighting`). Zone `all` (index 00) sets every zone and has no read of its own: its read-back is every
//! other zone's. Only zones, effects (an `all_only` one only on the shared zone), speeds and directions that
//! devices.json lists are accepted; random colours are not written (always 00). Each zone's read shows the same
//! fields (Gear Link's read of zone 00, whether the zones share one setting, is not used: the zones' own reads show
//! it). Saved with the model's save command, which another capability names (the power's `52 01`).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{of_keyboard, one_prefix, unnamed, Capability, Change, Confirmed, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::{PadLight, Settings};
use crate::text;

/// devices.json `capabilities.pad_lighting`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadLightingParams {
    write: String,
    /// Offsets in a zone's read reply.
    offsets: Offsets,
    zones: Vec<Zone>,
    effects: Vec<Effect>,
    speeds: Vec<Named>,
    /// The speed sent when none is asked for.
    default_speed: String,
    directions: Vec<Named>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Offsets {
    effect: usize,
    brightness: usize,
    color: usize,
    direction: usize,
    random: usize,
    speed: usize,
}

/// One zone: its name, its index in the write, and the read that shows it (none for the shared zone).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    index: u8,
    #[serde(default)]
    read: Option<String>,
}

/// One effect the controller reports; only writable ones are sent, an `all_only` one only to the shared zone, and
/// a direction only with an effect that has one. `color` and `speed`: whether the effect shows the colour / the
/// speed written (Gear Link offers them only then); the bytes are sent either way.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
    writable: bool,
    #[serde(default)]
    all_only: bool,
    #[serde(default)]
    direction: bool,
    #[serde(default)]
    color: bool,
    #[serde(default)]
    speed: bool,
}

/// What a window offers for one effect.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PadEffect {
    /// devices.json name.
    pub name: String,
    /// Squire writes it.
    pub writable: bool,
    /// Only for every zone at once.
    pub all_only: bool,
    /// Has a direction.
    pub direction: bool,
    /// Shows a colour.
    pub color: bool,
    /// Has a speed.
    pub speed: bool,
}

/// A name and its byte (a speed, a direction).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
}

/// The light zones of one controller.
pub struct PadLighting {
    prefixes: Vec<Vec<u8>>,
    params: PadLightingParams,
    confirmed: Confirmed,
}

impl PadLighting {
    /// Builds the capability from its parameters and the device's commands.
    pub(crate) fn new(params: &PadLightingParams, device: &Device, confirmed: Confirmed) -> Result<Self, Refused> {
        let p = params;
        let refused = |why: String| Refused(format!("pad_lighting: {why}"));
        if !p.speeds.iter().any(|s| s.name == p.default_speed) {
            return Err(refused(format!("default speed {:?} is not a speed", p.default_speed)));
        }
        if p.zones.iter().filter(|z| z.read.is_none()).count() != 1 {
            return Err(refused("exactly one zone (the shared one) has no read".into()));
        }
        Ok(PadLighting {
            prefixes: vec![one_prefix(device, &p.write)?],
            params: params.clone(),
            confirmed,
        })
    }

    /// Zone names in devices.json's order, the shared one included.
    pub fn zones(&self) -> Vec<&str> {
        self.params.zones.iter().map(|z| z.name.as_str()).collect()
    }

    /// The zones that have a read of their own (left, right, logo).
    pub fn read_zones(&self) -> Vec<&str> {
        self.params
            .zones
            .iter()
            .filter(|z| z.read.is_some())
            .map(|z| z.name.as_str())
            .collect()
    }

    /// Its reads: each zone's.
    pub fn reads(&self) -> Vec<&str> {
        self.params.zones.iter().filter_map(|z| z.read.as_deref()).collect()
    }

    /// The zone that sets every zone at once (the one without a read).
    pub fn shared_zone(&self) -> &str {
        self.params
            .zones
            .iter()
            .find(|z| z.read.is_none())
            .map_or("", |z| z.name.as_str())
    }

    /// Every effect the controller reports, in devices.json's order.
    pub fn effects(&self) -> Vec<PadEffect> {
        self.params
            .effects
            .iter()
            .map(|e| PadEffect {
                name: e.name.clone(),
                writable: e.writable,
                all_only: e.all_only,
                direction: e.direction,
                color: e.color,
                speed: e.speed,
            })
            .collect()
    }

    /// Speed names, slowest first as devices.json lists them.
    pub fn speeds(&self) -> Vec<&str> {
        self.params.speeds.iter().map(|s| s.name.as_str()).collect()
    }

    /// The speed sent when none is asked for.
    pub fn default_speed(&self) -> &str {
        &self.params.default_speed
    }

    /// Direction names; the first is sent for an effect without one.
    pub fn directions(&self) -> Vec<&str> {
        self.params.directions.iter().map(|d| d.name.as_str()).collect()
    }

    /// The effects Squire writes.
    pub fn write_effects(&self) -> Vec<&str> {
        self.params
            .effects
            .iter()
            .filter(|e| e.writable)
            .map(|e| e.name.as_str())
            .collect()
    }

    fn zone(&self, name: &str) -> Result<&Zone, Refused> {
        self.params.zones.iter().find(|z| z.name == name).ok_or_else(|| {
            Refused(format!(
                "unknown light zone {}; one of {}",
                text::quote(name),
                self.zones().join(", ")
            ))
        })
    }

    fn named(list: &[Named], name: &str, what: &str) -> Result<u8, Refused> {
        list.iter().find(|n| n.name == name).map(|n| n.value).ok_or_else(|| {
            let names: Vec<&str> = list.iter().map(|n| n.name.as_str()).collect();
            Refused(format!(
                "{what} {} is not one of {}",
                text::quote(name),
                names.join(", ")
            ))
        })
    }

    /// One zone's write. `color` is `#rrggbb` (the `#` may be left out); `speed` defaults to devices.json's
    /// `default_speed`; `direction` is only for an effect that has one (default: the first).
    pub fn command(
        &self,
        zone: &str,
        effect: &str,
        brightness: i64,
        color: &str,
        speed: Option<&str>,
        direction: Option<&str>,
    ) -> Result<Vec<u8>, Refused> {
        let z = self.zone(zone)?;
        let shared = z.read.is_none();
        let e = self
            .params
            .effects
            .iter()
            .find(|e| e.writable && e.name == effect)
            .ok_or_else(|| {
                Refused(format!(
                    "light effect {} is not one of {}",
                    text::quote(effect),
                    self.write_effects().join(", ")
                ))
            })?;
        if e.all_only && !shared {
            let all = self
                .params
                .zones
                .iter()
                .find(|z| z.read.is_none())
                .map_or("", |z| &z.name);
            return Err(Refused(format!("{effect} is set for every zone at once: zone {all}")));
        }
        if !(0..=100).contains(&brightness) {
            return Err(Refused("brightness must be 0-100 %".into()));
        }
        let direction_byte = match direction {
            Some(_) if !e.direction => return Err(Refused(format!("{effect} has no direction"))),
            Some(d) => Self::named(&self.params.directions, d, "direction")?,
            None => self.params.directions.first().map_or(0, |d| d.value),
        };
        let speed_byte = Self::named(
            &self.params.speeds,
            speed.unwrap_or(&self.params.default_speed),
            "speed",
        )?;
        let mut command = self.prefixes[0].clone();
        if effect == "off" {
            // as Gear Link turns the light off: no brightness, black
            command.extend([z.index, 0x00, e.value, 0, 0, 0, 0]);
        } else {
            command.extend([z.index, 0x00, e.value, brightness as u8]);
            command.extend(text::rgb_bytes(&text::rgb(Some(color), "colour")?));
        }
        command.extend([direction_byte, 0x00, speed_byte]);
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// One zone's edit (`all`: every zone); the read-back must show the effect in each zone it set, and the
    /// brightness and colour where they count.
    pub fn change(
        &self,
        zone: &str,
        effect: &str,
        brightness: i64,
        color: &str,
        speed: Option<&str>,
        direction: Option<&str>,
    ) -> Result<Change, Refused> {
        let command = self.command(zone, effect, brightness, color, speed, direction)?;
        let z = self.zone(zone)?;
        let zones: Vec<Zone> = if z.read.is_some() {
            vec![z.clone()]
        } else {
            self.params.zones.iter().filter(|z| z.read.is_some()).cloned().collect()
        };
        let reads: Vec<&str> = zones.iter().filter_map(|z| z.read.as_deref()).collect();
        let names: Vec<String> = zones.iter().map(|z| z.name.clone()).collect();
        let colour_shown = self.params.effects.iter().any(|e| e.name == effect && e.color);
        let wanted = json!({
            "effect": effect,
            "brightness": brightness,
            "color": colour_shown.then(|| format!("#{}", hex::format(&command[6..9]).replace(' ', ""))),
        });
        let keys = names.clone();
        Ok(Change::fixed(
            vec![command],
            &reads,
            of_keyboard(move |k| {
                let mut value = json!({});
                for zone in &keys {
                    value[zone.as_str()] = k.lights.get(zone).map_or(Value::Null, |l| json!(l));
                }
                value
            }),
            Arc::new(move |after, _| names.iter().all(|zone| light_matches(&wanted, &after[zone.as_str()]))),
        ))
    }
}

/// Whether a zone read back shows `wanted`: off ignores the rest; the colour counts only where the effect shows it
/// (`wanted["color"]` is null otherwise).
fn light_matches(wanted: &Value, after: &Value) -> bool {
    let Ok(actual) = serde_json::from_value::<PadLight>(after.clone()) else {
        return false;
    };
    let effect = wanted["effect"].as_str().unwrap_or_default();
    if actual.effect != effect {
        return false;
    }
    if effect == "off" {
        return true;
    }
    json!(actual.brightness) == wanted["brightness"]
        && (wanted["color"].is_null() || json!(actual.color) == wanted["color"])
}

impl Capability for PadLighting {
    fn name(&self) -> &'static str {
        "pad_lighting"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        let p = &self.params;
        let prefix = &self.prefixes[0];
        if command.len() != prefix.len() + 10 || !command.starts_with(prefix) {
            return false;
        }
        let c = &command[prefix.len()..];
        let Some(zone) = p.zones.iter().find(|z| z.index == c[0]) else {
            return false;
        };
        let Some(effect) = p.effects.iter().find(|e| e.writable && e.value == c[2]) else {
            return false;
        };
        let first_direction = p.directions.first().map(|d| d.value);
        c[1] == 0
            && (!effect.all_only || zone.read.is_none())
            && c[3] <= 100 // brightness %
            && (effect.name != "off" || c[3..7] == [0, 0, 0, 0])
            && if effect.direction {
                p.directions.iter().any(|d| d.value == c[7])
            } else {
                Some(c[7]) == first_direction
            }
            && c[8] == 0 // random colours are not written
            && p.speeds.iter().any(|s| s.value == c[9])
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Keyboard(k) = s else { return };
        let params = &self.params;
        let Some(zone) = params.zones.iter().find(|z| z.read.as_deref() == Some(read)) else {
            return;
        };
        let o = &params.offsets;
        let at = |i: usize| p.get(i).copied();
        let (Some(effect), Some(brightness), Some(direction), Some(random), Some(speed)) = (
            at(o.effect),
            at(o.brightness),
            at(o.direction),
            at(o.random),
            at(o.speed),
        ) else {
            return;
        };
        let Some(color) = p.get(o.color..o.color + 3) else {
            return;
        };
        let name_of = |list: &[Named], byte: u8| {
            list.iter()
                .find(|n| n.value == byte)
                .map_or_else(|| unnamed(byte), |n| n.name.clone())
        };
        let effect = params
            .effects
            .iter()
            .find(|e| e.value == effect)
            .map_or_else(|| unnamed(effect), |e| e.name.clone());
        k.lights.insert(
            zone.name.clone(),
            PadLight {
                effect,
                brightness,
                color: format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
                direction: name_of(&params.directions, direction),
                random: random == 1,
                speed: name_of(&params.speeds, speed),
            },
        );
    }
}
