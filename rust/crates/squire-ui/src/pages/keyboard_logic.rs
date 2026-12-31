//! The keyboard page's logic, no GTK: pending sleep / warning / lighting / per-key colours, what Apply writes and
//! saves, the bytes it sends, the summaries on the cards. The model's capabilities (lighting, sleep, warning,
//! per-key) build every write.
//!
//! The keyboard reports only its lighting effect, never its colour or brightness: `known` is what Squire last saved
//! to the active profile (the remembered lighting), or `None`. Per-key colours are never saved (`50 55` stores
//! nothing of them): Apply sends the saved changes and the save first, then the key colours.

use std::collections::BTreeMap;

use squire_core::capabilities::kb_lighting::{effect_read, KbLighting, LightingOptions, LightingValue};
use squire_core::capabilities::pad_lighting::PadLighting;
use squire_core::capabilities::pad_vibration::PadVibration;
use squire_core::capabilities::per_key::PerKey;
use squire_core::capabilities::power::Power;
use squire_core::capabilities::DeviceCapabilities;
use squire_core::edit::{Edit, LightingEdit};
use squire_core::settings::KeyboardSettings;

use super::pad_logic::{self as pad, Lights};
use super::vib_logic::{self as vib, Levels};
use crate::core;

/// Effect "off": Armoury Crate's black static at 4 % (the keyboard then reads static).
pub const OFF: &str = "off";
/// The effect row's choice for per-key colours.
pub const PER_KEY: &str = "per-key";
/// Effects with a colour mode, a second colour and a background.
pub const OPTION_EFFECTS: &[&str] = &["starry-night", "current", "raindrop"];
/// Effects with a gradient, a thickness and a direction.
pub const GRADIENT_EFFECTS: &[&str] = &["rainbow", "ripple"];
/// Effects without a colour to pick.
pub const COLOURLESS: &[&str] = &["color-cycle", "rainbow", "ripple", "quicksand", OFF];
/// Armoury Crate's second colour when switching to two colours.
pub const SECOND_COLOUR: &str = "#ff00ff";
/// Per-key colours: key id -> `#rrggbb`.
pub type Keys = BTreeMap<u8, String>;

/// Shown while per-key colours are chosen.
pub const PER_KEY_NOTE: &str =
    "The keyboard cannot store per-key colors: they are lost when it is switched off, and its \
own profile switching is blocked until then. Save them as a preset in Squire to reuse them.";

/// The text above the lighting rows; `known`: Squire saved the lighting of this profile.
pub fn lighting_note(known: bool) -> String {
    format!(
        "The keyboard reports its effect but not its color or brightness. {}",
        if known {
            "Shown: what Squire last saved to this profile."
        } else {
            "Squire has not saved a color to this profile, so Apply sends exactly what you set here."
        }
    )
}

/// The settings cards: (zone, title).
pub const ZONE_TITLES: &[(&str, &str)] = &[
    ("kb_light", "Lighting"),
    (pad::CARD, "Lights"),
    ("kb_profile", "Profile"),
    ("kb_layout", "Layout"),
    ("kb_power", "Power"),
    (vib::CARD, "Vibration"),
];

/// A card's title.
pub fn zone_title(zone: &str) -> &str {
    ZONE_TITLES.iter().find(|(z, _)| *z == zone).map_or(zone, |(_, t)| t)
}

/// An effect for people.
pub fn effect_name(mode: Option<&str>) -> String {
    match mode {
        None => "–".into(),
        Some("host-driven") => "Controlled by an app".into(),
        Some("starry-night") => "Starry night".into(),
        Some("color-cycle") => "Color cycle".into(),
        Some("off") => "Off".into(),
        Some("per-key") => "Per-key colors".into(),
        Some(other) => capitalize(&other.replace('-', " ")),
    }
}

/// A gradient preset for people.
pub fn gradient_name(name: &str) -> &str {
    match name {
        "red" => "Red",
        "blue-red" => "Blue to red",
        "sunset" => "Sunset",
        "lime-cyan" => "Lime and cyan",
        "yellow-magenta" => "Yellow and magenta",
        "pink-purple" => "Pink and purple",
        "spectrum" => "Spectrum",
        _ => "Custom",
    }
}

/// A direction for people (rainbow: where the colours move; quicksand: down / up).
pub fn direction_name(name: &str) -> &str {
    match name {
        "right" => "Left to right",
        "left" => "Right to left",
        "down" => "Top to bottom",
        "up" => "Bottom to top",
        "down-right" => "To bottom right",
        "down-left" => "To bottom left",
        "up-left" => "To top left",
        "up-right" => "To top right",
        "outwards" => "From the center outwards",
        "none" => "None",
        other => other,
    }
}

/// A speed, thickness or colour mode for people.
pub fn choice_name(name: &str) -> String {
    match name {
        "single" => "One color".into(),
        "double" => "Two colors".into(),
        "random" => "Random".into(),
        "scale" => "Color scale".into(),
        other => capitalize(other),
    }
}

/// A warning level for people: "20 %", "never" (0) or "–".
pub fn warning_text(level: Option<u8>) -> String {
    match level {
        None => "–".into(),
        Some(0) => "never".into(),
        Some(w) => format!("{w} %"),
    }
}

/// Sleep minutes for people.
pub fn minutes_text(m: Option<u8>) -> String {
    m.map_or("Never".into(), |m| format!("{m} min"))
}

pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The capabilities of one keyboard model.
#[derive(Clone, Copy)]
pub struct KbCaps {
    caps: &'static DeviceCapabilities,
}

impl std::fmt::Debug for KbCaps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KbCaps").field("id", &self.id()).finish()
    }
}

impl KbCaps {
    /// The capabilities of keyboard model `id`.
    pub fn of(id: &str) -> Option<Self> {
        core::sessions().allowlist().capabilities(id).map(|caps| Self { caps })
    }

    /// devices.json id.
    pub fn id(&self) -> &'static str {
        self.caps.id()
    }

    /// Lighting effects.
    pub fn lighting(&self) -> Option<&'static KbLighting> {
        self.caps.kb_lighting()
    }

    /// Per-key colours.
    pub fn per_key(&self) -> Option<&'static PerKey> {
        self.caps.per_key()
    }

    /// A controller's power write: sleep and warning in one packet (a keyboard writes each on its own).
    pub fn power(&self) -> Option<&'static Power> {
        self.caps.power()
    }

    /// A controller's light zones.
    pub fn pad_lighting(&self) -> Option<&'static PadLighting> {
        self.caps.pad_lighting()
    }

    /// A controller's vibration motors.
    pub fn pad_vibration(&self) -> Option<&'static PadVibration> {
        self.caps.pad_vibration()
    }

    /// The cards the model has: lighting (effects or per-key colours, or a controller's lights), profile, layout,
    /// power (sleep, warning), a controller's vibration.
    pub fn zones(&self) -> Vec<&'static str> {
        let c = self.caps;
        [
            ("kb_light", c.kb_lighting().is_some() || c.per_key().is_some()),
            (pad::CARD, c.pad_lighting().is_some()),
            ("kb_profile", c.kb_profile().is_some()),
            ("kb_layout", c.kb_layout().is_some()),
            (
                "kb_power",
                c.kb_sleep().is_some() || c.kb_warning().is_some() || c.power().is_some(),
            ),
            (vib::CARD, c.pad_vibration().is_some()),
        ]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(z, _)| z)
        .collect()
    }

    /// Whether Squire writes `effect` (it has a speed list).
    pub fn writes(&self, effect: Option<&str>) -> bool {
        match (self.lighting(), effect) {
            (Some(l), Some(e)) => !l.speeds(e).is_empty(),
            _ => false,
        }
    }

    /// The effect row: the effects by name, then per-key colours (if the model has them), then off.
    pub fn effect_choices(&self) -> Vec<String> {
        let Some(lighting) = self.lighting() else {
            return Vec::new();
        };
        let mut named: Vec<String> = lighting
            .effects()
            .into_iter()
            .filter(|e| *e != OFF)
            .map(str::to_owned)
            .collect();
        named.sort_by_key(|e| effect_name(Some(e)).to_lowercase());
        if self.per_key().is_some() {
            named.push(PER_KEY.into());
        }
        if lighting.effects().contains(&OFF) {
            named.push(OFF.into());
        }
        named
    }

    /// The sleep choices (minutes, `None` = never).
    pub fn sleep_minutes(&self) -> Vec<Option<u8>> {
        match (self.caps.kb_sleep(), self.power()) {
            (Some(sleep), _) => sleep.minutes(),
            (None, Some(power)) => power.power_off_minutes(),
            _ => Vec::new(),
        }
    }

    /// The warning levels in Armoury Crate's order: 10..50 %, then never (0).
    pub fn warning_choices(&self) -> Vec<u8> {
        let levels = match (self.caps.kb_warning(), self.power()) {
            (Some(w), _) => w.levels().to_vec(),
            (None, Some(power)) => power.warning_levels().to_vec(),
            _ => Vec::new(),
        };
        let mut out: Vec<u8> = levels.iter().copied().filter(|l| *l > 0).collect();
        out.sort_unstable();
        if levels.contains(&0) {
            out.push(0);
        }
        out
    }

    /// Only a sleep code Squire can write back (`None` means "never" only for ff, not for an unknown code).
    pub fn can_edit_sleep(&self, k: &KeyboardSettings) -> bool {
        let Some(sleep) = self.caps.kb_sleep() else {
            return self.can_edit_power(k);
        };
        let code = k
            .raw
            .get("battery")
            .and_then(|r| squire_core::hex::parse(r))
            .and_then(|b| b.get(sleep.offset()).copied());
        match code {
            Some(code) => sleep.codes().contains(&code),
            None => sleep.minutes().contains(&k.sleep_minutes),
        }
    }

    /// Only a warning level Squire can write back.
    pub fn can_edit_warning(&self, k: &KeyboardSettings) -> bool {
        match self.caps.kb_warning() {
            Some(w) => k.low_warning.is_some_and(|l| w.levels().contains(&l)),
            None => self.can_edit_power(k),
        }
    }

    /// A controller's sleep and warning: one write carries both, so both must be values Squire can write back.
    fn can_edit_power(&self, k: &KeyboardSettings) -> bool {
        self.power().is_some_and(|power| {
            k.raw
                .get(power.read())
                .and_then(|r| squire_core::hex::parse(r))
                .is_some_and(|reply| power.writable(&reply))
        })
    }

    /// The save command, framed (Show bytes).
    fn save_line(&self, connection: &str) -> Option<String> {
        core::save_line(self.id(), connection)
    }

    /// Every key of the layout, in drawing order.
    pub fn key_ids(&self, iso: Option<bool>) -> Vec<u8> {
        self.per_key().map(|p| p.key_ids(iso)).unwrap_or_default()
    }
}

/// Whether a lighting value is what the keyboard reports as `mode` ("off" reads as static).
pub fn same_effect(light: Option<&LightingValue>, mode: Option<&str>) -> bool {
    match (light, mode) {
        (Some(l), Some(m)) => m == l.effect || m == effect_read(&l.effect),
        _ => false,
    }
}

/// The options of a lighting value (to normalise it again).
pub fn options_of(light: &LightingValue) -> LightingOptions {
    light.options()
}

/// The lighting as it is sent (an effect without a colour of its own carries none).
pub fn sent(caps: &KbCaps, light: &LightingValue) -> Result<LightingValue, String> {
    let lighting = caps.lighting().ok_or("no lighting")?;
    lighting
        .value(&light.effect, light.brightness.into(), &options_of(light))
        .map_err(|e| e.0)
}

/// What the lighting editor shows before any edit: what Squire saved, else the effect read with Armoury Crate's
/// defaults.
pub fn light_start(caps: &KbCaps, k: &KeyboardSettings, known: Option<&LightingValue>) -> Option<LightingValue> {
    if let Some(known) = known {
        return Some(known.clone());
    }
    let lighting = caps.lighting()?;
    let effect = match k.light_mode.as_deref() {
        Some(e) if caps.writes(Some(e)) => e,
        _ => "static",
    };
    let white = LightingOptions {
        color: Some("#ffffff".into()),
        ..Default::default()
    };
    lighting.value(effect, 100, &white).ok()
}

/// The edit Apply sends for a lighting value.
pub fn lighting_edit(v: &LightingValue) -> LightingEdit {
    LightingEdit {
        effect: v.effect.clone(),
        brightness: v.brightness.into(),
        color: v.color.clone(),
        speed: v.speed.clone(),
        gradient: v.gradient.clone(),
        direction: v.direction.clone(),
        thickness: v.thickness.clone(),
        mode: v.mode.clone(),
        color2: v.color2.clone(),
        background: v.background.clone(),
    }
}

/// The edits not sent yet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pending {
    /// A controller's sleep (`None` = never) and warning in %, written together.
    pub power: Option<(Option<u8>, u8)>,
    /// Sleep: `Some(None)` = never.
    pub sleep: Option<Option<u8>>,
    /// Warning in %, 0 = never.
    pub warning: Option<u8>,
    /// The lighting as edited (colours of other effects kept for later).
    pub light: Option<LightingValue>,
    /// Per-key colours of every key.
    pub keys: Option<Keys>,
    /// A controller's light zones (pad_logic).
    pub lights: Lights,
    /// A controller's vibration: the motors changed (vib_logic).
    pub vibration: Option<Levels>,
}

/// Apply's order: the saved ones first (the last of them carries the save; a controller's lights, one per zone,
/// after the lighting, then its vibration), per-key colours after them.
pub const KEYS: &[&str] = &["power", "kb_sleep", "kb_warning", "kb_light", "kb_keys"];

/// A change's title in the apply bar and the failure dialog.
pub fn change_title(key: &str) -> String {
    match key {
        "power" => "Sleep and low-battery warning".into(),
        "kb_sleep" => "Sleep".into(),
        "kb_warning" => "Low-battery warning".into(),
        "kb_light" => "Lighting".into(),
        "kb_keys" => "Per-key colors".into(),
        vib::KEY => "Vibration".into(),
        other => pad::zone_of(other).map_or_else(|| other.to_owned(), pad::change_title),
    }
}

impl Pending {
    /// The changes Apply writes, in order.
    pub fn changes(&self) -> Vec<String> {
        let mut out: Vec<String> = KEYS
            .iter()
            .copied()
            .filter(|k| match *k {
                "power" => self.power.is_some(),
                "kb_sleep" => self.sleep.is_some(),
                "kb_warning" => self.warning.is_some(),
                "kb_light" => self.light.is_some(),
                _ => false,
            })
            .map(str::to_owned)
            .collect();
        out.extend(self.lights.iter().map(|(zone, _)| pad::key(zone)));
        if self.vibration.is_some() {
            out.push(vib::KEY.into());
        }
        if self.keys.is_some() {
            out.push("kb_keys".into());
        }
        out
    }

    /// The changes Apply saves (`50 55` once, with the last of them): not the per-key colours.
    pub fn saved_changes(&self) -> Vec<String> {
        self.changes().into_iter().filter(|k| k != "kb_keys").collect()
    }

    /// The edit the core writes for one change.
    pub fn edit_of(&self, caps: &KbCaps, key: &str) -> Option<Edit> {
        match key {
            "power" => self.power.map(|(minutes, warning)| Edit::Power {
                off_minutes: minutes.map(i64::from),
                low_warning: warning.into(),
            }),
            "kb_sleep" => Some(Edit::KbSleep {
                minutes: self.sleep?.map(i64::from),
            }),
            "kb_warning" => Some(Edit::KbWarning {
                percent: self.warning?.into(),
            }),
            "kb_light" => Some(Edit::KbLighting {
                light: lighting_edit(&sent(caps, self.light.as_ref()?).ok()?),
            }),
            "kb_keys" => Some(Edit::KbKeys {
                colours: self.keys.clone()?,
            }),
            vib::KEY => self.vibration.as_ref().map(vib::edit_of),
            other => {
                let zone = pad::zone_of(other)?;
                let (_, v) = self.lights.iter().find(|(z, _)| z == zone)?;
                Some(pad::edit_of(caps.pad_lighting()?, zone, v))
            }
        }
    }

    /// A controller's sleep or warning (`None` = unchanged): both kept pending together, or dropped when they are
    /// back to what the controller has.
    pub fn edit_power(&mut self, k: &KeyboardSettings, minutes: Option<Option<u8>>, warning: Option<u8>) {
        let (now_minutes, now_warning) = self.power.unwrap_or((k.sleep_minutes, k.low_warning.unwrap_or(0)));
        let next = (minutes.unwrap_or(now_minutes), warning.unwrap_or(now_warning));
        self.power = ((Some(next.0), Some(next.1)) != (Some(k.sleep_minutes), k.low_warning)).then_some(next);
    }

    /// Sleep: kept pending, or dropped when it is back to what the keyboard has.
    pub fn edit_sleep(&mut self, k: &KeyboardSettings, minutes: Option<u8>) {
        self.sleep = (minutes != k.sleep_minutes).then_some(minutes);
    }

    /// Warning: kept pending, or dropped when it is back to what the keyboard has.
    pub fn edit_warning(&mut self, k: &KeyboardSettings, percent: u8) {
        self.warning = (Some(percent) != k.low_warning).then_some(percent);
    }

    /// A lighting edit. A new effect starts at its own defaults (speed, direction, mode) unless the edit sets
    /// them. The edit is dropped only when it is back to what Squire knows the keyboard has; without that
    /// knowledge every edit stays pending (the keyboard cannot be asked). `Err`: the core refuses the value.
    pub fn edit_light(
        &mut self,
        caps: &KbCaps,
        k: &KeyboardSettings,
        known: Option<&LightingValue>,
        change: impl FnOnce(&mut LightingValue),
    ) -> Result<(), String> {
        let Some(before) = self.light.clone().or_else(|| light_start(caps, k, known)) else {
            return Err("no lighting".into());
        };
        let mut light = before.clone();
        change(&mut light);
        if light.effect != before.effect {
            // the new effect's defaults, unless this edit chose them
            if light.speed == before.speed {
                light.speed = None;
            }
            if light.direction == before.direction {
                light.direction = None;
            }
            if light.mode == before.mode {
                light.mode = None;
            }
            if before.effect == OFF {
                // off fixed them at 4 % black
                if light.brightness == before.brightness {
                    light.brightness = 100;
                }
                if light.color == before.color {
                    light.color = Some("#ffffff".into());
                }
            }
        }
        let s = sent(caps, &light)?; // validates
                                     // colours, gradient, thickness and background stay as chosen, for a later effect that uses them
        light.speed = s.speed.clone();
        light.direction = s.direction.clone();
        light.mode = s.mode.clone();
        light.gradient = s.gradient.clone().or(light.gradient);
        light.thickness = s.thickness.clone().or(light.thickness);
        light.color2 = s.color2.clone().or(light.color2);
        if light.effect == OFF {
            light.brightness = s.brightness;
            light.color = s.color.clone();
        }
        let back = known.is_some_and(|known| {
            sent(caps, known).ok() == Some(s) && same_effect(Some(&light), k.light_mode.as_deref())
        });
        self.light = (!back).then_some(light);
        Ok(())
    }

    /// Per-key colours: "Per-key colors" chosen in the effect row replaces a pending effect (one or the other is
    /// sent).
    pub fn select_per_key(&mut self, caps: &KbCaps, k: &KeyboardSettings, active: Option<&Keys>, brush: &str) {
        self.light = None;
        if self.keys.is_none() {
            self.keys = Some(keys_start(caps, k, active, brush));
        }
    }

    /// Set some keys; the edit is dropped when it is back to what was last sent.
    pub fn paint(&mut self, caps: &KbCaps, k: &KeyboardSettings, active: Option<&Keys>, changes: &Keys) {
        let mut keys = self
            .keys
            .clone()
            .unwrap_or_else(|| keys_start(caps, k, active, "#000000"));
        for (key, color) in changes {
            if let Some(slot) = keys.get_mut(key) {
                *slot = color.to_lowercase();
            }
        }
        self.light = None;
        let back = active.is_some_and(|a| keys == full_keys(caps, k, a));
        self.keys = (!back).then_some(keys);
    }
}

/// Every key of the layout; keys not in `keys` black.
pub fn full_keys(caps: &KbCaps, k: &KeyboardSettings, keys: &Keys) -> Keys {
    caps.key_ids(k.iso)
        .into_iter()
        .map(|id| (id, keys.get(&id).cloned().unwrap_or_else(|| "#000000".into())))
        .collect()
}

/// Per-key colours before any edit: what this window last sent, else every key in `brush`.
pub fn keys_start(caps: &KbCaps, k: &KeyboardSettings, active: Option<&Keys>, brush: &str) -> Keys {
    match active {
        Some(a) => full_keys(caps, k, a),
        None => caps
            .key_ids(k.iso)
            .into_iter()
            .map(|id| (id, brush.to_owned()))
            .collect(),
    }
}

/// The per-key colours the drawing shows, or `None` (the effect's glow).
pub fn shown_keys<'a>(pending: &'a Pending, active: Option<&'a Keys>, per_key: bool) -> Option<&'a Keys> {
    if let Some(keys) = &pending.keys {
        return Some(keys);
    }
    if per_key && pending.light.is_none() {
        active
    } else {
        None
    }
}

/// (settings, lighting) as they will be after Apply, for the drawing and the cards; a controller's lights:
/// `KeyboardPage::preview`.
pub fn preview(
    k: &KeyboardSettings,
    pending: &Pending,
    known: Option<&LightingValue>,
) -> (KeyboardSettings, Option<LightingValue>) {
    let mut p = k.clone();
    if let Some((sleep, warning)) = pending.power {
        p.sleep_minutes = sleep;
        p.low_warning = Some(warning);
    }
    if let Some(sleep) = pending.sleep {
        p.sleep_minutes = sleep;
    }
    if let Some(warning) = pending.warning {
        p.low_warning = Some(warning);
    }
    if let Some(light) = &pending.light {
        p.light_mode = Some(light.effect.clone()); // "off" draws as off
    }
    vib::preview(&mut p, pending.vibration.as_ref());

    (p, pending.light.clone().or_else(|| known.cloned()))
}

/// The short value on a card.
pub fn zone_summary(k: &KeyboardSettings, zone: &str, light: Option<&LightingValue>) -> String {
    match zone {
        "kb_light" => match light {
            Some(l) if same_effect(Some(l), k.light_mode.as_deref()) => {
                if l.effect == OFF {
                    "Off".into()
                } else {
                    format!("{} · {} %", effect_name(k.light_mode.as_deref()), l.brightness)
                }
            }
            _ => effect_name(k.light_mode.as_deref()),
        },
        "kb_profile" => k.profile.map_or("not read".into(), |p| format!("{p} of 5")),
        "kb_layout" => match k.layout_id {
            None => "not read".into(),
            Some(id) => format!(
                "{}{}",
                k.layout.clone().unwrap_or_else(|| format!("id {id}")),
                if k.iso == Some(true) { " · ISO" } else { " · ANSI" }
            ),
        },
        "kb_power" => {
            let sleep = k
                .sleep_minutes
                .map_or("never sleeps".into(), |m| format!("sleep {m} min"));
            let warn = if k.low_warning == Some(0) {
                "never warns".into()
            } else {
                format!("warn at {}", warning_text(k.low_warning))
            };
            format!("{sleep} · {warn}")
        }
        vib::CARD => vib::summary(k),
        _ => String::new(),
    }
}

/// A read-only card's rows: (title, value, subtitle).
pub fn read_only_rows(k: &KeyboardSettings, zone: &str) -> Vec<(String, String, String)> {
    match zone {
        "kb_profile" => vec![(
            "Active profile".into(),
            k.profile.map_or("–".into(), |p| format!("{p} of 5")),
            "Switch profiles on the keyboard".into(),
        )],
        "kb_layout" => {
            let mut layout = k
                .layout
                .clone()
                .or_else(|| k.layout_id.map(|id| format!("Unknown (id {id})")))
                .unwrap_or_else(|| "–".into());
            if let (Some(iso), Some(_)) = (k.iso, k.layout_id) {
                layout += if iso { " · ISO" } else { " · ANSI" };
            }
            vec![("Layout".into(), layout, "Set at the factory".into())]
        }
        _ => Vec::new(),
    }
}

/// The device facts: (title, value).
pub fn device_rows(k: &KeyboardSettings) -> Vec<(String, String)> {
    let connection = match k.connection.as_str() {
        "omni" => "Omni receiver",
        "dongle" => "USB receiver",
        "wired" => "USB cable",
        other => other,
    };
    let mut rows = vec![("Connection".to_owned(), connection.to_owned())];
    // a controller's (a keyboard shows its profile in a card of its own)
    if let (Some(p), Some(n)) = (k.profile, k.profiles) {
        rows.push(("Active profile".into(), format!("{p} of {n}")));
    }
    if let Some(f) = &k.firmware {
        rows.push(("Firmware".into(), f.clone()));
    }
    if let Some(f) = &k.receiver_firmware {
        rows.push(("Receiver firmware".into(), f.clone()));
    }
    rows
}

/// The line above Revert / Apply; `noun`: "keyboard" or "controller".
pub fn apply_status(pending: &Pending, noun: &str) -> String {
    let keys = pending.changes();
    if keys.is_empty() {
        return format!("Showing the values read from the {noun}. Nothing is sent until you click Apply.");
    }
    let names: Vec<String> = keys.iter().map(|k| change_title(k)).collect();
    if keys == ["kb_keys"] {
        return format!(
            "Not sent yet: {}. Apply sends them; the keyboard keeps them until it is switched off.",
            names.join(", ")
        );
    }
    let tail = if keys.iter().any(|k| k == "kb_keys") {
        " Per-key colors are sent but not saved."
    } else {
        ""
    };
    format!(
        "Not sent yet: {}. Apply writes it to the {noun}, reads it back and saves it.{tail}",
        names.join(", ")
    )
}

/// Exactly what Apply sends, for Show bytes: the saved changes and the save, then the per-key colours (never
/// saved).
pub fn planned_packets(caps: &KbCaps, k: &KeyboardSettings, pending: &Pending) -> Vec<String> {
    let mut lines = Vec::new();
    let planned = |key: &str, lines: &mut Vec<String>| match pending.edit_of(caps, key) {
        Some(edit) => match core::planned(caps.id(), &edit, k, &k.connection) {
            Ok(packets) => lines.extend(packets),
            Err(e) => lines.push(format!("{}: not sent ({e})", change_title(key))),
        },
        None => lines.push(format!("{}: not sent", change_title(key))),
    };
    for key in pending.saved_changes() {
        planned(&key, &mut lines);
    }
    if !lines.is_empty() {
        if let Some(save) = caps.save_line(&k.connection) {
            lines.push(format!("{save}  (save)"));
        }
    }
    if pending.keys.is_some() {
        planned("kb_keys", &mut lines);
        if let Some(last) = lines.last_mut() {
            last.push_str("  (per-key colors, not saved)");
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const KB: &str = "falchion-rx-lp";

    fn caps() -> KbCaps {
        KbCaps::of(KB).expect("the Falchion")
    }

    /// The demo keyboard (protocol.json, profile 1, CH-DE ISO) with `effect`, sleep code `sleep_code`, warning
    /// `warn` and `profile`; the raw battery read carries the sleep code as the keyboard reports it.
    fn kb(effect: &str, sleep_code: u8, warn: u8) -> KeyboardSettings {
        let reading = core::read(true);
        let mut k = reading.settings[KB].keyboard().expect("a keyboard").clone();
        let mut reply = vec![0u8; 63];
        reply[0] = 0x12;
        reply[1] = 0x01;
        reply[6] = sleep_code;
        reply[9] = warn;
        reply[10] = 70;
        k.raw.insert("battery".into(), squire_core::hex::format(&reply));
        k.sleep_minutes = match sleep_code {
            0 => Some(1),
            1 => Some(2),
            2 => Some(3),
            3 => Some(5),
            4 => Some(10),
            _ => None,
        };
        k.low_warning = Some(warn);
        k.light_mode = Some(effect.into());
        k
    }

    /// The Raikiri II as #101 read it over its dongle: sleep 3 min (02), warning 20 %, full-charge light off.
    fn pad() -> (KbCaps, KeyboardSettings) {
        let id = "raikiri-ii";
        let sessions = core::sessions();
        let device = sessions.registry().by_id(id).unwrap();
        let mut reply = squire_core::hex::parse("12 04 00 00 5e 02 14 19 10 00 00").unwrap();
        reply.resize(63, 0);
        let mut s = squire_core::settings::Settings::new(device.kind(), device.name(), "dongle");
        sessions
            .allowlist()
            .capabilities(id)
            .unwrap()
            .parse(&mut s, "battery", &reply);
        let mut k = s.keyboard().unwrap().clone();
        k.status = "ok".into();
        k.raw.insert("battery".into(), squire_core::hex::format(&reply));
        (KbCaps::of(id).unwrap(), k)
    }

    /// A controller's sleep and warning are one write (`51 05`, both values and the full-charge light as read),
    /// saved with its `52 01`; back to what it has, nothing is pending.
    #[test]
    fn a_controller_writes_sleep_and_warning_together() {
        let (caps, k) = pad();
        assert_eq!((k.sleep_minutes, k.low_warning), (Some(3), Some(20)));
        assert_eq!(caps.zones(), ["pad_light", "kb_power", "pad_vibration"]);
        assert!(caps.can_edit_sleep(&k) && caps.can_edit_warning(&k));
        assert_eq!(
            caps.sleep_minutes(),
            [Some(1), Some(2), Some(3), Some(5), Some(10), None]
        );
        assert_eq!(caps.warning_choices(), [10, 20, 30, 40, 50, 0]);
        let mut p = Pending::default();
        p.edit_power(&k, Some(Some(5)), None);
        p.edit_power(&k, None, Some(30));
        assert_eq!(p.power, Some((Some(5), 30)));
        assert_eq!(p.changes(), ["power"]);
        assert_eq!(change_title("power"), "Sleep and low-battery warning");
        assert_eq!(
            planned_packets(&caps, &k, &p),
            ["b0 51 05 00 00 03 1e 00 …".to_owned(), "b0 52 01 …  (save)".to_owned()]
        );
        assert_eq!(preview(&k, &p, None).0.low_warning, Some(30));
        assert!(apply_status(&p, "controller").contains("Apply writes it to the controller"));
        p.edit_power(&k, Some(Some(3)), Some(20));
        assert_eq!(p, Pending::default(), "back to what the controller has");
        // never sleep, never warn
        p.edit_power(&k, Some(None), Some(0));
        assert_eq!(
            p.edit_of(&caps, "power"),
            Some(Edit::Power {
                off_minutes: None,
                low_warning: 0
            })
        );
    }

    fn known(effect: &str, brightness: i64, color: &str) -> LightingValue {
        let options = LightingOptions {
            color: Some(color.into()),
            ..Default::default()
        };
        caps().lighting().unwrap().value(effect, brightness, &options).unwrap()
    }

    #[test]
    fn unwritable_effect_starts_from_static_and_any_edit_is_pending() {
        let (c, k) = (caps(), kb("host-driven", 2, 20));
        let start = light_start(&c, &k, None).unwrap();
        assert_eq!(
            (
                start.effect.as_str(),
                start.brightness,
                start.color.as_deref(),
                start.speed.as_deref()
            ),
            ("static", 100, Some("#ffffff"), Some("none"))
        );
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| l.effect = "breathing".into()).unwrap();
        assert_eq!(p.light.as_ref().unwrap().speed.as_deref(), Some("normal")); // a new effect: its default speed
        assert_eq!(
            planned_packets(&c, &k, &p),
            ["02 51 2c 01 00 1e 64 00 ff ff ff ff ff …", "02 50 55 …  (save)"]
        );
    }

    #[test]
    fn known_light_drops_an_edit_that_is_back_to_it() {
        let (c, k) = (caps(), kb("static", 2, 20));
        let known = known("static", 50, "#ff0000");
        let mut p = Pending::default();
        p.edit_light(&c, &k, Some(&known), |l| l.brightness = 80).unwrap();
        assert!(p.light.is_some());
        p.edit_light(&c, &k, Some(&known), |l| l.brightness = 50).unwrap();
        assert_eq!(p, Pending::default());
        // without knowledge the same values stay pending: the keyboard cannot be asked
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| {
            l.color = Some("#ff0000".into());
            l.brightness = 50;
        })
        .unwrap();
        assert!(p.light.is_some());
    }

    #[test]
    fn colour_cycle_sends_no_colour_but_keeps_the_choice() {
        let (c, k) = (caps(), kb("static", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| l.color = Some("#3d8bff".into()))
            .unwrap();
        p.edit_light(&c, &k, None, |l| l.effect = "color-cycle".into()).unwrap();
        assert_eq!(
            planned_packets(&c, &k, &p)[0],
            "02 51 2c 02 00 1f 64 00 ff ff 00 00 00 …"
        );
        p.edit_light(&c, &k, None, |l| l.effect = "static".into()).unwrap();
        assert_eq!(p.light.unwrap().color.as_deref(), Some("#3d8bff"));
    }

    #[test]
    fn power_edits_and_apply_order() {
        let (c, k) = (caps(), kb("raindrop", 2, 20));
        let mut p = Pending::default();
        p.edit_sleep(&k, Some(5));
        p.edit_sleep(&k, Some(3)); // back to what the keyboard has
        assert_eq!(p, Pending::default());
        p.edit_sleep(&k, Some(5));
        p.edit_warning(&k, 10);
        p.edit_light(&c, &k, None, |l| l.effect = "static".into()).unwrap();
        assert_eq!(p.changes(), ["kb_sleep", "kb_warning", "kb_light"]);
        let lines: Vec<String> = planned_packets(&c, &k, &p)
            .iter()
            .map(|l| l.chars().take(17).collect())
            .collect();
        assert_eq!(
            lines,
            [
                "02 51 38 00 00 03",
                "02 51 3a 00 00 0a",
                "02 51 2c 00 00 ff",
                "02 50 55 …  (save"
            ]
        );
        let mut wired = k.clone();
        wired.connection = "wired".into();
        assert!(planned_packets(&c, &wired, &p)[0].starts_with("00 51 38"));
        assert!(apply_status(&p, "keyboard").contains("Sleep, Low-battery warning, Lighting"));
    }

    #[test]
    fn preview_and_summaries() {
        let (c, k) = (caps(), kb("raindrop", 2, 20));
        let mut p = Pending::default();
        p.edit_sleep(&k, None);
        p.edit_light(&c, &k, None, |l| {
            l.effect = "static".into();
            l.brightness = 40;
        })
        .unwrap();
        let (s, light) = preview(&k, &p, None);
        assert_eq!(
            (
                s.light_mode.as_deref(),
                s.sleep_minutes,
                light.as_ref().unwrap().brightness
            ),
            (Some("static"), None, 40)
        );
        assert_eq!(zone_summary(&s, "kb_light", light.as_ref()), "Static · 40 %");
        assert_eq!(
            zone_summary(&s, "kb_power", light.as_ref()),
            "never sleeps · warn at 20 %"
        );
        assert_eq!(k.light_mode.as_deref(), Some("raindrop")); // the read values stay untouched
    }

    #[test]
    fn gradient_edits() {
        let (c, k) = (caps(), kb("static", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| l.color = Some("#3d8bff".into()))
            .unwrap();
        p.edit_light(&c, &k, None, |l| l.effect = "rainbow".into()).unwrap();
        let l = p.light.clone().unwrap();
        assert_eq!(
            (
                l.gradient.as_deref(),
                l.direction.as_deref(),
                l.speed.as_deref(),
                l.color.as_deref()
            ),
            (Some("spectrum"), Some("right"), Some("normal"), Some("#3d8bff")) // the colour is kept for later
        );
        p.edit_light(&c, &k, None, |l| {
            l.gradient = Some("sunset".into());
            l.direction = Some("left".into());
        })
        .unwrap();
        let lines: Vec<String> = planned_packets(&c, &k, &p)
            .iter()
            .map(|l| l.chars().take(20).collect())
            .collect();
        assert_eq!(
            lines,
            [
                "02 51 2c 04 02 3e 64",
                "02 51 2c 04 01 64 f9",
                "02 51 2c 04 00 …",
                "02 50 55 …  (save)"
            ]
        );
        p.edit_light(&c, &k, None, |l| l.effect = "ripple".into()).unwrap(); // ripple has no direction
        let l = p.light.unwrap();
        assert_eq!(
            (l.direction.as_deref(), l.gradient.as_deref()),
            (Some("none"), Some("sunset"))
        );
    }

    #[test]
    fn power_is_editable_only_with_values_squire_can_write_back() {
        let c = caps();
        assert!(c.can_edit_sleep(&kb("static", 0xFF, 20))); // never
        assert!(!c.can_edit_sleep(&kb("static", 0x07, 20))); // an unknown code, also parsed as None
        assert!(c.can_edit_warning(&kb("static", 2, 50)));
        assert!(!c.can_edit_warning(&kb("static", 2, 25)));
        assert!(c.can_edit_warning(&kb("static", 2, 0)));
        assert_eq!(c.warning_choices().last(), Some(&0));
    }

    #[test]
    fn off_is_a_black_static_and_matches_the_static_read() {
        let (c, k) = (caps(), kb("reactive", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| l.effect = OFF.into()).unwrap();
        assert_eq!(
            planned_packets(&c, &k, &p),
            ["02 51 2c 00 00 ff 04 00 ff ff 00 00 00 …", "02 50 55 …  (save)"]
        );
        let off = c
            .lighting()
            .unwrap()
            .value(OFF, 4, &LightingOptions::default())
            .unwrap();
        let st = kb("static", 2, 20);
        assert_eq!(zone_summary(&st, "kb_light", Some(&off)), "Off");
        let mut p = Pending::default();
        p.edit_light(&c, &st, Some(&off), |l| l.effect = OFF.into()).unwrap();
        assert_eq!(p, Pending::default()); // nothing to send
        p.edit_light(&c, &st, Some(&off), |l| l.effect = "static".into())
            .unwrap();
        assert_eq!(p.light.unwrap().brightness, 100); // not off's 4 %
    }

    #[test]
    fn colour_modes_second_colour_and_background() {
        let (c, k) = (caps(), kb("raindrop", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| {
            l.effect = "current".into();
            l.color = Some("#ff0000".into());
            l.mode = Some("double".into());
        })
        .unwrap();
        assert_eq!(
            planned_packets(&c, &k, &p)[0],
            "02 51 2c 08 00 0a 64 10 ff ff ff 00 00 ff 00 ff 00 00 00 …"
        );
        p.edit_light(&c, &k, None, |l| {
            l.background = Some("#1bff00".into());
            l.color2 = Some("#00ff00".into());
        })
        .unwrap();
        assert_eq!(
            planned_packets(&c, &k, &p)[0],
            "02 51 2c 08 00 0a 64 10 ff ff ff 00 00 00 ff 00 1b ff 00 …"
        );
        p.edit_light(&c, &k, None, |l| l.effect = "quicksand".into()).unwrap(); // another kind of mode
        let l = p.light.clone().unwrap();
        assert_eq!(
            (l.mode.as_deref(), l.direction.as_deref()),
            (Some("scale"), Some("down"))
        );
        p.edit_light(&c, &k, None, |l| {
            l.mode = Some("random".into());
            l.direction = Some("up".into());
        })
        .unwrap();
        assert_eq!(&planned_packets(&c, &k, &p)[0][..26], "02 51 2c 07 01 0f 64 01 06");
        p.edit_light(&c, &k, None, |l| l.effect = "starry-night".into())
            .unwrap(); // colours were kept
        let l = p.light.unwrap();
        assert_eq!(
            (l.mode.as_deref(), l.color2.as_deref(), l.background.as_deref()),
            (Some("single"), Some("#00ff00"), Some("#1bff00"))
        );
    }

    #[test]
    fn gradient_thickness_and_directions() {
        let (c, k) = (caps(), kb("rainbow", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| {
            l.effect = "rainbow".into();
            l.gradient = Some("red".into());
            l.direction = Some("outwards".into());
            l.thickness = Some("low".into());
            l.speed = Some("slow".into());
        })
        .unwrap();
        assert_eq!(
            &planned_packets(&c, &k, &p)[0][..50],
            "02 51 2c 04 02 55 64 00 08 00 02 0e ff 00 29 64 ff"
        );
        let lighting = c.lighting().unwrap();
        for d in lighting.directions("rainbow") {
            assert_ne!(direction_name(d), d, "{d} has a name");
        }
        for g in lighting.gradients() {
            assert_ne!(gradient_name(g), "Custom", "{g} has a name");
        }
    }

    #[test]
    fn warning_never() {
        let (c, k) = (caps(), kb("static", 2, 0));
        assert!(zone_summary(&k, "kb_power", None).contains("never warns"));
        let mut p = Pending::default();
        p.edit_warning(&kb("static", 2, 20), 0);
        assert_eq!(
            planned_packets(&c, &k, &p),
            ["02 51 3a 00 00 00 …", "02 50 55 …  (save)"]
        );
    }

    #[test]
    fn demo_shows_the_captured_profile_1() {
        let reading = core::read(true);
        let k = reading.settings[KB].keyboard().unwrap();
        assert_eq!(zone_summary(k, "kb_profile", None), "1 of 5");
        assert_eq!(zone_summary(k, "kb_light", None), "Reactive");
        assert_eq!(zone_summary(k, "kb_layout", None), "CH-DE · ISO");
        let device = device_rows(k);
        assert!(device.contains(&("Firmware".into(), "05.00.13".into())));
        assert!(device.contains(&("Receiver firmware".into(), "07.00.08".into())));
        assert_eq!(caps().zones(), ["kb_light", "kb_profile", "kb_layout", "kb_power"]);
    }

    #[test]
    fn effect_names_and_choices() {
        assert_eq!(effect_name(Some("starry-night")), "Starry night");
        assert_eq!(effect_name(Some("host-driven")), "Controlled by an app");
        assert_eq!(effect_name(Some("current")), "Current");
        assert_eq!(effect_name(None), "–");
        let choices = caps().effect_choices();
        let names: Vec<String> = choices.iter().map(|e| effect_name(Some(e))).collect();
        assert_eq!(names[names.len() - 2..], ["Per-key colors", "Off"]);
        let mut sorted = names[..names.len() - 2].to_vec();
        sorted.sort_by_key(|n| n.to_lowercase());
        assert_eq!(names[..names.len() - 2], sorted);
    }

    #[test]
    fn unknown_layout() {
        let mut k = KeyboardSettings::new("k", "wired");
        k.layout_id = Some(0x63);
        k.iso = Some(false);
        assert_eq!(read_only_rows(&k, "kb_layout")[0].1, "Unknown (id 99) · ANSI");
        assert_eq!(read_only_rows(&k, "kb_profile")[0].1, "–");
        assert_eq!(device_rows(&k), [("Connection".into(), "USB cable".into())]);
    }

    #[test]
    fn a_controllers_profile_is_a_device_row() {
        let mut k = KeyboardSettings::new("Raikiri", "dongle");
        k.profile = Some(2);
        assert_eq!(device_rows(&k).len(), 1, "no count: a keyboard, its profile has a card");
        k.profiles = Some(5);
        k.firmware = Some("03.32.03.27".into());
        k.receiver_firmware = Some("01.00.07.08".into());
        assert_eq!(
            device_rows(&k),
            [
                ("Connection".into(), "USB receiver".into()),
                ("Active profile".into(), "2 of 5".into()),
                ("Firmware".into(), "03.32.03.27".into()),
                ("Receiver firmware".into(), "01.00.07.08".into()),
            ]
        );
    }

    #[test]
    fn select_paint_and_drop() {
        let (c, k) = (caps(), kb("starry-night", 2, 20));
        let mut p = Pending::default();
        p.edit_light(&c, &k, None, |l| l.effect = "static".into()).unwrap();
        p.select_per_key(&c, &k, None, "#000000");
        assert!(p.light.is_none()); // one or the other is sent
        let keys = p.keys.clone().unwrap();
        assert_eq!(keys.len(), 69);
        assert!(keys.values().all(|c| c == "#000000"));
        p.paint(&c, &k, None, &Keys::from([(0x01, "#FF0000".into())]));
        assert_eq!(p.keys.as_ref().unwrap()[&0x01], "#ff0000");
        let active = p.keys.clone().unwrap();
        // after Apply: painting back to what was sent drops the edit
        let mut changed = Pending::default();
        changed.paint(&c, &k, Some(&active), &Keys::from([(0x09, "#00ff00".into())]));
        assert_eq!(changed.keys.as_ref().unwrap()[&0x09], "#00ff00");
        changed.paint(&c, &k, Some(&active), &Keys::from([(0x09, "#000000".into())]));
        assert_eq!(changed, Pending::default());
        assert_eq!(shown_keys(&Pending::default(), Some(&active), true), Some(&active));
        assert_eq!(shown_keys(&Pending::default(), Some(&active), false), None);
    }

    #[test]
    fn apply_saves_first_then_sends_keys_unsaved() {
        let (c, k) = (caps(), kb("starry-night", 2, 20));
        let mut p = Pending::default();
        p.edit_sleep(&k, Some(5));
        p.select_per_key(&c, &k, None, "#000000");
        p.paint(&c, &k, None, &Keys::from([(0x01, "#ff0000".into())]));
        assert_eq!(p.changes(), ["kb_sleep", "kb_keys"]);
        assert_eq!(p.saved_changes(), ["kb_sleep"]);
        let lines = planned_packets(&c, &k, &p);
        let heads: Vec<String> = lines.iter().map(|l| l.chars().take(11).collect()).collect();
        assert_eq!(
            heads,
            [
                "02 51 38 00",
                "02 50 55 … ",
                "02 c0 81 0e",
                "02 c0 81 0e",
                "02 c0 81 0e",
                "02 c0 81 0e",
                "02 c0 81 0d"
            ]
        );
        assert!(lines[2].starts_with("02 c0 81 0e 00 01 ff 00 00 02 00 00 00"));
        assert!(lines.last().unwrap().ends_with("(per-key colors, not saved)"));
        let only_keys = Pending {
            keys: p.keys.clone(),
            ..Default::default()
        };
        assert!(!planned_packets(&c, &k, &only_keys).join(" ").contains("50 55"));
        assert!(apply_status(&only_keys, "keyboard").contains("until it is switched off"));
        assert!(apply_status(&p, "keyboard").contains("not saved"));
    }
}
