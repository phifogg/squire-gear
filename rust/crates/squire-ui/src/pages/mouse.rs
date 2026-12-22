//! The state of a mouse page: the zone shown and the edits not sent yet.

use squire_core::settings::MouseSettings;

use super::mouse_logic::{self as logic, MouseCaps, Pending};
use super::Work;

/// One mouse page: its model's capabilities, the zone shown and the edits not sent yet.
pub struct MousePage {
    /// The model's capabilities (zones, effects).
    pub caps: MouseCaps,
    /// The zone shown on the right.
    pub selected: String,
    /// Edits not sent yet.
    pub pending: Pending,
}

impl MousePage {
    /// The page of mouse model `id`; the logo zone shown first where there is one.
    pub fn new(id: &str) -> Self {
        let caps = MouseCaps::of(id);
        let selected = if caps.is_led("logo") {
            "logo".to_owned()
        } else {
            caps.page_zones().first().map(|z| z.0.clone()).unwrap_or_default()
        };
        Self {
            caps,
            selected,
            pending: Pending::default(),
        }
    }

    /// Apply's writes in order, every one saved (one `50 03` with the last).
    pub fn work(&self, s: &MouseSettings) -> Vec<Work> {
        self.pending
            .changes(&self.caps, s)
            .into_iter()
            .filter_map(|key| {
                Some(Work {
                    edit: self.pending.edit_of(&key)?,
                    key,
                    saved: true,
                })
            })
            .collect()
    }

    /// A written change becomes the value read.
    pub fn accept(&mut self, s: &mut MouseSettings, work: &Work) {
        logic::apply(&self.caps, s, &work.edit);
        self.pending.leds.shift_remove(&work.key);
        self.pending.other.shift_remove(&work.key);
    }
}
