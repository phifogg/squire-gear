//! The state of a keyboard page: the card shown, the edits not sent yet, the remembered lighting and the per-key
//! colours.

use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::KeyboardSettings;

use super::keyboard_logic::{self as logic, KbCaps, Keys, Pending};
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
        })
    }

    /// After a read: what Squire last saved to the profile read, if the keyboard still runs that effect (not in
    /// the demo).
    pub fn loaded(&mut self, k: &KeyboardSettings, demo: bool) {
        self.known = if k.status == "ok" && !demo {
            crate::core::remembered_lighting(self.caps.id(), k.profile, k.light_mode.as_deref())
        } else {
            None
        };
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

    /// Apply's writes: the saved ones first (the last carries `50 55`), per-key colours after them, never saved.
    pub fn work(&self) -> Vec<Work> {
        self.pending
            .changes()
            .into_iter()
            .filter_map(|key| {
                Some(Work {
                    edit: self.pending.edit_of(&self.caps, key)?,
                    key: key.into(),
                    saved: key != "kb_keys",
                })
            })
            .collect()
    }

    /// A written change becomes the value read.
    pub fn accept(&mut self, k: &mut KeyboardSettings, work: &Work) {
        match work.key.as_str() {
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
            _ => {}
        }
    }

    /// The toast after Apply.
    pub fn success_title(work: &[Work]) -> String {
        if work.iter().all(|w| w.key == "kb_keys") {
            "Sent to the keyboard (not stored on it)".into()
        } else {
            "Saved to the keyboard".into()
        }
    }

    /// The text on a card.
    pub fn summary(&self, preview: &KeyboardSettings, zone: &str, light: Option<&LightingValue>) -> String {
        if zone == "kb_light" && self.per_key_mode() {
            return "Per-key colors".into(); // that the keyboard cannot store them: the inspector says so
        }
        logic::zone_summary(preview, zone, light)
    }
}
