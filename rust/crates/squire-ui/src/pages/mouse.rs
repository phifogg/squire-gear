//! The state of a mouse page: the zone shown and the edits not sent yet.

use squire_core::edit::Edit;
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

    /// A sample edit to `zone`, unless something is pending there already.
    pub fn demo_edit(&mut self, s: &MouseSettings, zone: &str) -> bool {
        if self.pending.leds.contains_key(zone) || !self.pending.other.is_empty() {
            return false;
        }
        let (caps, pending) = (&self.caps, &mut self.pending);
        match zone {
            z if caps.is_led(z) => pending.edit(caps, s, z, |l| {
                l.mode = "static".into();
                l.brightness = 100;
                l.color = "#3d8bff".into();
            }),
            "dpi" => {
                let edit = Edit::Dpi {
                    stage: 3,
                    dpi: 700,
                    color: s.dpi_colors.get(2).cloned(),
                };
                pending.edit_other(s, "dpi_3", edit);
                pending.edit_stages(caps, s, Some(3), None);
            }
            "sensor" => pending.edit_other(s, "liftoff", Edit::Liftoff { liftoff: "high".into() }),
            "power" => {
                let edit = Edit::Power {
                    off_minutes: Some(10),
                    low_warning: 30,
                };
                pending.edit_other(s, "power", edit);
            }
            _ => return false,
        }
        true
    }

    /// A written change becomes the value read.
    pub fn accept(&mut self, s: &mut MouseSettings, work: &Work) {
        logic::apply(&self.caps, s, &work.edit);
        self.pending.leds.shift_remove(&work.key);
        self.pending.other.shift_remove(&work.key);
    }
}
