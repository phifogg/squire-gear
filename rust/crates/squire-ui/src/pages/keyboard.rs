//! The state of a keyboard page: the card shown, the edits not sent yet, the remembered lighting and the per-key
//! colours.

use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::{KeyboardSettings, PadLight};

use super::keyboard_logic::{self as logic, KbCaps, Keys, Pending};
use super::pad_logic as pad;
use super::vib_logic as vib;
use super::Work;

/// One keyboard page: its model's capabilities, the card shown and the edits not sent yet.
pub struct KeyboardPage {
    /// The model's capabilities.
    pub caps: KbCaps,
    /// The card shown on the right.
    pub selected: String,
    /// Edits not sent yet.
    pub pending: Pending,
    /// The lighting Squire last saved to the active profile (the keyboard cannot report it).
    pub known: Option<LightingValue>,
    /// The last background colour, kept while its switch is off.
    pub background: Option<String>,
    /// The per-key colours this window last sent (not readable).
    pub keys_active: Option<Keys>,
    /// The colour a click on a key paints.
    pub brush: String,
    /// The key preset last loaded or saved.
    pub preset: Option<String>,
    /// The light zone a controller's editor shows (pad_logic; set when read).
    pub light_zone: String,
}

impl KeyboardPage {
    /// The page of keyboard model `id`; the lighting card shown first.
    pub fn new(id: &str) -> Option<Self> {
        let caps = KbCaps::of(id)?;
        let zones = caps.zones();
        let selected = if zones.contains(&"kb_light") {
            "kb_light"
        } else {
            zones.first().copied().unwrap_or("kb_power")
        };
        Some(Self {
            caps,
            selected: selected.into(),
            pending: Pending::default(),
            known: None,
            background: None,
            keys_active: None,
            brush: "#ff0000".into(),
            preset: None,
            light_zone: caps
                .pad_lighting()
                .map_or_else(String::new, |l| l.shared_zone().to_owned()),
        })
    }

    /// After a read: what Squire last saved to the profile read, if the keyboard still runs that effect (not in
    /// the demo).
    pub fn loaded(&mut self, k: &KeyboardSettings, demo: bool) {
        if let Some(l) = self.caps.pad_lighting() {
            self.light_zone = pad::first_zone(l, k);
        }
        self.known = if k.status == "ok" && !demo {
            crate::core::remembered_lighting(self.caps.id(), k.profile, k.light_mode.as_deref())
        } else {
            None
        };
    }

    /// (settings, lighting) as they will be after Apply, for the drawing and the cards.
    pub fn preview(&self, k: &KeyboardSettings) -> (KeyboardSettings, Option<LightingValue>) {
        let (mut p, light) = logic::preview(k, &self.pending, self.known.as_ref());
        if let Some(l) = self.caps.pad_lighting() {
            pad::preview(l, &mut p, &self.pending.lights);
        }
        (p, light)
    }

    /// What the controller's light zone `zone` shows (its edit, or what was read).
    pub fn light(&self, k: &KeyboardSettings, zone: &str) -> Option<PadLight> {
        pad::shown(self.caps.pad_lighting()?, k, &self.pending.lights, zone)
    }

    /// What vibration motor `motor` shows (its edit, or what was read).
    pub fn vibration(&self, k: &KeyboardSettings, motor: &str) -> Option<u8> {
        vib::level(k, self.pending.vibration.as_ref(), motor)
    }

    /// An edit of one vibration motor; a value the core refuses is logged and changes nothing.
    pub fn edit_vibration(&mut self, k: &KeyboardSettings, motor: &str, percent: u8) {
        let Some(v) = self.caps.pad_vibration() else {
            return;
        };
        if let Err(e) = vib::edit(v, k, &mut self.pending.vibration, motor, percent) {
            eprintln!("squire-gear: vibration not changed: {e}");
        }
    }

    /// An edit of the light zone the editor shows; a value the core refuses is logged and changes nothing.
    pub fn edit_pad_light(&mut self, k: &KeyboardSettings, change: impl FnOnce(&mut PadLight)) {
        let Some(l) = self.caps.pad_lighting() else {
            return;
        };
        let zone = self.light_zone.clone();
        if let Err(e) = pad::edit(l, k, &mut self.pending.lights, &zone, change) {
            eprintln!("squire-gear: light not changed: {e}");
        }
    }

    /// Per-key colours are being edited, or were sent last and no effect is pending.
    pub fn per_key_mode(&self) -> bool {
        self.pending.keys.is_some() || (self.keys_active.is_some() && self.pending.light.is_none())
    }

    /// The per-key colours as they are now (pending, else last sent, else every key off).
    pub fn current_keys(&self, k: &KeyboardSettings) -> Keys {
        self.pending
            .keys
            .clone()
            .unwrap_or_else(|| logic::keys_start(&self.caps, k, self.keys_active.as_ref(), "#000000"))
    }

    /// Paint some keys.
    pub fn paint(&mut self, k: &KeyboardSettings, changes: &Keys) {
        let current = if self.pending.keys.is_some() {
            Keys::new()
        } else {
            self.current_keys(k)
        };
        let mut all = current;
        all.extend(changes.iter().map(|(id, c)| (*id, c.clone())));
        let active = self.keys_active.clone();
        self.pending.paint(&self.caps, k, active.as_ref(), &all);
    }

    /// A lighting edit; a value the core refuses is logged and changes nothing.
    pub fn edit_light(&mut self, k: &KeyboardSettings, change: impl FnOnce(&mut LightingValue)) {
        if let Err(e) = self.pending.edit_light(&self.caps, k, self.known.as_ref(), change) {
            eprintln!("squire-gear: lighting not changed: {e}");
        }
    }

    /// An effect chosen in the effect row.
    pub fn choose_effect(&mut self, k: &KeyboardSettings, effect: &str) {
        let leaving = self.per_key_mode();
        if leaving {
            self.pending.keys = None;
        }
        self.edit_light(k, |l| l.effect = effect.to_owned());
        // leaving per-key colours: the effect is sent even if it is the one Squire knows
        if leaving && self.pending.light.is_none() && self.keys_active.is_some() {
            self.pending.light = logic::light_start(&self.caps, k, self.known.as_ref());
        }
    }

    /// "Per-key colors" chosen in the effect row.
    pub fn start_per_key(&mut self, k: &KeyboardSettings) {
        if !self.per_key_mode() {
            self.pending
                .select_per_key(&self.caps, k, self.keys_active.as_ref(), "#000000");
        }
    }

    /// Every key in one colour.
    pub fn fill(&mut self, k: &KeyboardSettings, color: &str) {
        let all: Keys = self
            .caps
            .key_ids(k.iso)
            .into_iter()
            .map(|id| (id, color.to_owned()))
            .collect();
        self.paint(k, &all);
    }

    /// A preset chosen in the list: its colours on every key (keys it leaves out go dark).
    pub fn load_preset(&mut self, k: &KeyboardSettings, name: &str, keys: &Keys) {
        if self.preset.as_deref() != Some(name) {
            self.preset = Some(name.into());
            let full = logic::full_keys(&self.caps, k, keys);
            self.paint(k, &full);
        }
    }

    /// A sample lighting edit (`edit`, with `perkey`, `rainbow` or `raindrop`), unless one is pending already.
    pub fn demo_edit(&mut self, k: &KeyboardSettings, flags: &[String]) -> bool {
        let has = |f: &str| flags.iter().any(|a| a == f);
        if self.pending.light.is_some() || self.pending.keys.is_some() {
            return false;
        }
        self.selected = "kb_light".into();
        if has("perkey") {
            self.start_per_key(k);
            let name = "Fixed rainbow"; // the built-in preset, as the Mac demo loads it
            let (presets, _) = crate::core::key_presets(self.caps.id(), k.iso);
            if let Some((_, keys)) = presets.into_iter().find(|(n, _)| n == name) {
                self.load_preset(k, name, &keys);
            }
        } else if has("rainbow") {
            self.edit_light(k, |l| {
                l.effect = "rainbow".into();
                l.gradient = Some("sunset".into());
                l.direction = Some("left".into());
            });
        } else if has("raindrop") {
            self.edit_light(k, |l| {
                l.effect = "raindrop".into();
                l.mode = Some("double".into());
                l.color = Some("#3d8bff".into());
                l.color2 = Some("#ff00ff".into());
                l.background = Some("#1bff00".into());
            });
        } else {
            self.edit_light(k, |l| {
                l.effect = "static".into();
                l.brightness = 80;
                l.color = Some("#3d8bff".into());
            });
        }
        true
    }

    /// Apply's writes: the saved ones first (the last carries `50 55`), per-key colours after them, never saved.
    pub fn work(&self) -> Vec<Work> {
        self.pending
            .changes()
            .into_iter()
            .filter_map(|key| {
                Some(Work {
                    edit: self.pending.edit_of(&self.caps, &key)?,
                    saved: key != "kb_keys",
                    key,
                })
            })
            .collect()
    }

    /// Sleep chosen: a controller writes it together with its warning.
    pub fn edit_sleep(&mut self, k: &KeyboardSettings, minutes: Option<u8>) {
        if self.caps.power().is_some() {
            self.pending.edit_power(k, Some(minutes), None);
        } else {
            self.pending.edit_sleep(k, minutes);
        }
    }

    /// Warning chosen: a controller writes it together with its sleep.
    pub fn edit_warning(&mut self, k: &KeyboardSettings, percent: u8) {
        if self.caps.power().is_some() {
            self.pending.edit_power(k, None, Some(percent));
        } else {
            self.pending.edit_warning(k, percent);
        }
    }

    /// A written change becomes the value read.
    pub fn accept(&mut self, k: &mut KeyboardSettings, work: &Work) {
        match work.key.as_str() {
            "power" => {
                if let Some((sleep, warning)) = self.pending.power.take() {
                    k.sleep_minutes = sleep;
                    k.low_warning = Some(warning);
                }
            }
            "kb_sleep" => {
                if let Some(sleep) = self.pending.sleep.take() {
                    k.sleep_minutes = sleep;
                }
            }
            "kb_warning" => {
                if let Some(w) = self.pending.warning.take() {
                    k.low_warning = Some(w);
                }
            }
            "kb_light" => {
                if let Some(light) = self.pending.light.take() {
                    k.light_mode = Some(light.effect.clone());
                    self.known = logic::sent(&self.caps, &light).ok();
                    self.keys_active = None; // the effect replaces per-key colours
                }
            }
            "kb_keys" => {
                self.keys_active = self.pending.keys.take();
            }
            vib::KEY => {
                if let Some(levels) = self.pending.vibration.take() {
                    vib::accept(k, &levels);
                }
            }
            other => {
                let (Some(zone), Some(l)) = (pad::zone_of(other), self.caps.pad_lighting()) else {
                    return;
                };
                if let Some(i) = self.pending.lights.iter().position(|(z, _)| z == zone) {
                    let (zone, v) = self.pending.lights.remove(i);
                    pad::accept(l, k, &zone, &v);
                }
            }
        }
    }

    /// The toast after Apply; `noun`: "keyboard" or "controller".
    pub fn success_title(work: &[Work], noun: &str) -> String {
        if work.iter().all(|w| w.key == "kb_keys") {
            format!("Sent to the {noun} (not stored on it)")
        } else {
            format!("Saved to the {noun}")
        }
    }

    /// The text on a card.
    pub fn summary(&self, preview: &KeyboardSettings, zone: &str, light: Option<&LightingValue>) -> String {
        if zone == "kb_light" && self.per_key_mode() {
            return "Per-key colors".into(); // that the keyboard cannot store them: the inspector says so
        }
        match (zone, self.caps.pad_lighting()) {
            (pad::CARD, Some(l)) => pad::summary(l, preview),
            _ => logic::zone_summary(preview, zone, light),
        }
    }
}
