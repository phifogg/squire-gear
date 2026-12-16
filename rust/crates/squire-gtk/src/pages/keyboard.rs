//! The keyboard page: the drawing (one lighting hotspot over the keys, or click / drag painting for per-key colours)
//! with the Lighting card above it, the Profile / Layout / Power cards below and, on the right, the editor of the
//! selected card (kb_lighting with per_key, kb_power) or the values read. A model without a drawing gets the plain
//! stage.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use squire_core::battery::Battery;
use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::{KeyboardSettings, Settings};

use super::keyboard_logic::{self as logic, KbCaps, Keys, Pending};
use super::{Page, Work};
use crate::drawings::{self, keyboard as drawing, mouse::STAGE_H, mouse::STAGE_W};
use crate::widgets::{self, texture, value_row};
use crate::window::Window;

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
    fn summary(&self, preview: &KeyboardSettings, zone: &str, light: Option<&LightingValue>) -> String {
        if zone == "kb_light" && self.per_key_mode() {
            return "Per-key colors".into(); // that the keyboard cannot store them: the inspector says so
        }
        logic::zone_summary(preview, zone, light)
    }
}

/// The keyboard page of the window: its settings when read ok and the battery.
pub struct Shown {
    pub(crate) device: String,
    pub(crate) settings: KeyboardSettings,
    pub(crate) battery: Option<Battery>,
}

impl Window {
    pub(crate) fn keyboard_page(&self, device: &str) -> Option<std::cell::RefMut<'_, KeyboardPage>> {
        std::cell::RefMut::filter_map(self.state.borrow_mut(), |st| match st.pages.get_mut(device) {
            Some(Page::Keyboard(p)) => Some(&mut **p),
            _ => None,
        })
        .ok()
    }

    /// The keyboard settings read for `device`.
    pub(crate) fn keyboard_settings(&self, device: &str) -> Option<KeyboardSettings> {
        match self.state.borrow().reading.settings.get(device) {
            Some(Settings::Keyboard(k)) => Some(k.clone()),
            _ => None,
        }
    }

    /// Show card `zone` of the keyboard page on the right.
    pub(crate) fn select_keyboard_zone(self: &Rc<Self>, device: &str, zone: &str) {
        if let Some(mut page) = self.keyboard_page(device) {
            page.selected = zone.into();
        }
        self.render();
    }

    /// An edit of the keyboard page; `rerender`: rows appear or go with it (drawn again after the signal's
    /// handler, so its row is not replaced while it runs).
    pub(crate) fn edit_keyboard(
        self: &Rc<Self>,
        device: &str,
        rerender: bool,
        change: impl FnOnce(&mut KeyboardPage, &KeyboardSettings),
    ) {
        let Some(k) = self.keyboard_settings(device) else {
            return;
        };
        if let Some(mut page) = self.keyboard_page(device) {
            change(&mut page, &k);
        }
        if rerender {
            let this = Rc::clone(self);
            glib::idle_add_local_once(move || this.render());
        } else {
            self.update_preview();
        }
    }

    fn keyboard_card(self: &Rc<Self>, shown: &Shown, zone: &str, width: i32) -> gtk::Button {
        let (selected, value) = {
            let page = self.keyboard_page(&shown.device).expect("a keyboard page");
            let (preview, light) = logic::preview(&shown.settings, &page.pending, page.known.as_ref());
            (page.selected == zone, page.summary(&preview, zone, light.as_ref()))
        };
        let (button, label) = widgets::card(logic::zone_title(zone), &value, width, selected);
        let (this, device, zone_owned) = (Rc::clone(self), shown.device.clone(), zone.to_owned());
        button.connect_clicked(move |_| this.select_keyboard_zone(&device, &zone_owned));
        self.live.borrow_mut().value_labels.push((zone.into(), label));
        button
    }

    fn keyboard_svg(&self, device: &str, k: &KeyboardSettings) -> Option<String> {
        let page = self.keyboard_page(device)?;
        let (preview, light) = logic::preview(k, &page.pending, page.known.as_ref());
        let keys = logic::shown_keys(&page.pending, page.keys_active.as_ref(), page.per_key_mode());
        Some(drawing::keyboard_svg(&page.caps, &preview, light.as_ref(), keys))
    }

    /// The stage: the drawing with the lighting card above and the other cards below, or the plain stage.
    pub(crate) fn keyboard_stage(self: &Rc<Self>, shown: &Shown) -> gtk::Widget {
        let (zones, selected, painting) = {
            let page = self.keyboard_page(&shown.device).expect("a keyboard page");
            (
                page.caps.zones(),
                page.selected.clone(),
                page.per_key_mode() && page.selected == "kb_light",
            )
        };
        let title = widgets::stage_title(&shown.settings.name, shown.battery.as_ref());
        if self.options.plain || !drawings::has_drawing(&shown.device) {
            let cards: Vec<gtk::Button> = zones.iter().map(|z| self.keyboard_card(shown, z, 190)).collect();
            return widgets::plain_stage(&title, &cards, STAGE_W);
        }
        let fixed = gtk::Fixed::new();
        fixed.set_size_request(STAGE_W, STAGE_H);
        fixed.put(&title, 32.0, 24.0);
        let (x, y) = (f64::from((STAGE_W - drawing::KB_W) / 2), 230.0);
        let svg = self.keyboard_svg(&shown.device, &shown.settings).unwrap_or_default();
        let picture = gtk::Picture::for_paintable(&texture(&svg));
        picture.set_size_request(drawing::KB_W, drawing::KB_H);
        picture.set_can_shrink(true);
        picture.set_alternative_text(Some("Top view of the keyboard"));
        fixed.put(&picture, x, y);
        if painting {
            // click or drag over the keys to paint them
            let drag = gtk::GestureDrag::new();
            let (this, device, pic) = (Rc::clone(self), shown.device.clone(), picture.downgrade());
            drag.connect_drag_begin(move |_, px, py| {
                if let Some(pic) = pic.upgrade() {
                    this.paint_at(&device, &pic, px, py);
                }
            });
            let (this, device, pic) = (Rc::clone(self), shown.device.clone(), picture.downgrade());
            drag.connect_drag_update(move |g, dx, dy| {
                if let (Some(pic), Some((sx, sy))) = (pic.upgrade(), g.start_point()) {
                    this.paint_at(&device, &pic, sx + dx, sy + dy);
                }
            });
            picture.add_controller(drag);
            picture.set_cursor(gdk::Cursor::from_name("crosshair", None).as_ref());
        } else {
            // the keys are the lighting zone: one hotspot over all of them, with a card above
            let spot = gtk::Button::builder().tooltip_text("Lighting").build();
            spot.add_css_class("squire-hotspot");
            spot.add_css_class("outline-only");
            if selected == "kb_light" {
                spot.add_css_class("selected");
            }
            spot.update_property(&[gtk::accessible::Property::Label("Lighting")]);
            let pad = drawing::KB_PAD as i32;
            spot.set_size_request(drawing::KB_W - 2 * pad + 8, drawing::KB_H - 2 * pad + 8);
            let (this, device) = (Rc::clone(self), shown.device.clone());
            spot.connect_clicked(move |_| this.select_keyboard_zone(&device, "kb_light"));
            fixed.put(&spot, x + drawing::KB_PAD - 4.0, y + drawing::KB_PAD - 4.0);
        }
        self.live.borrow_mut().drawing = Some(picture);
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.add_css_class("squire-vline");
        if selected == "kb_light" {
            line.add_css_class("selected");
        }
        line.set_size_request(1, 34);
        fixed.put(&line, f64::from(STAGE_W / 2), y - 20.0);
        if zones.contains(&"kb_light") {
            let card = self.keyboard_card(shown, "kb_light", 170);
            fixed.put(&card, f64::from(STAGE_W / 2 - 85), y - 76.0);
        }
        let chips: Vec<gtk::Button> = zones
            .iter()
            .filter(|z| **z != "kb_light")
            .map(|z| self.keyboard_card(shown, z, 190))
            .collect();
        let row = widgets::chip_row("Click the keys, or one of these:", &chips, STAGE_W - 64);
        fixed.put(&row, 32.0, 520.0);
        fixed.upcast()
    }

    /// Paint the key under the pointer (drawing coordinates follow the picture's scale and centring).
    fn paint_at(self: &Rc<Self>, device: &str, picture: &gtk::Picture, x: f64, y: f64) {
        let Some(k) = self.keyboard_settings(device) else {
            return;
        };
        let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
        let (kw, kh) = (f64::from(drawing::KB_W), f64::from(drawing::KB_H));
        let scale = if w > 0.0 && h > 0.0 { (w / kw).min(h / kh) } else { 1.0 };
        let (x, y) = (
            (x - (w - kw * scale) / 2.0) / scale,
            (y - (h - kh * scale) / 2.0) / scale,
        );
        let paint = {
            let Some(page) = self.keyboard_page(device) else {
                return;
            };
            drawing::key_at(&page.caps, &k, x, y)
                .filter(|key| page.current_keys(&k).get(key) != Some(&page.brush))
                .map(|key| (key, page.brush.clone()))
        };
        if let Some((key, brush)) = paint {
            self.edit_keyboard(device, false, |page, k| page.paint(k, &Keys::from([(key, brush)])));
        }
    }

    /// The right column: the selected card's editor or values, then the device's facts.
    pub(crate) fn keyboard_inspector(self: &Rc<Self>, shown: &Shown) -> gtk::Widget {
        let zone = {
            let page = self.keyboard_page(&shown.device).expect("a keyboard page");
            page.selected.clone()
        };
        let k = &shown.settings;
        let prefs = adw::PreferencesPage::new();
        prefs.set_hexpand(false);
        match zone.as_str() {
            "kb_light" => self.kb_lighting_editor(&shown.device, &prefs, k),
            "kb_power" => self.kb_power_editor(&shown.device, &prefs, k, shown.battery.as_ref()),
            other => {
                let group = adw::PreferencesGroup::builder()
                    .title(logic::zone_title(other))
                    .description("Shown only")
                    .build();
                for (title, value, subtitle) in logic::read_only_rows(k, other) {
                    let row = value_row(&title, &value);
                    if !subtitle.is_empty() {
                        row.set_subtitle(&subtitle);
                    }
                    group.add(&row);
                }
                prefs.add(&group);
            }
        }
        let device = adw::PreferencesGroup::builder().title("Device").build();
        for (title, value) in logic::device_rows(k) {
            device.add(&value_row(&title, &value));
        }
        prefs.add(&device);
        prefs.upcast()
    }

    /// After an edit: the drawing and the cards follow the pending edits.
    pub(crate) fn keyboard_preview(&self, device: &str) {
        let Some(k) = self.keyboard_settings(device) else {
            return;
        };
        let Some(svg) = self.keyboard_svg(device, &k) else {
            return;
        };
        let texts: Vec<(String, String)> = {
            let Some(page) = self.keyboard_page(device) else {
                return;
            };
            let (preview, light) = logic::preview(&k, &page.pending, page.known.as_ref());
            let live = self.live.borrow();
            live.value_labels
                .iter()
                .map(|(zone, _)| (zone.clone(), page.summary(&preview, zone, light.as_ref())))
                .collect()
        };
        let live = self.live.borrow();
        if let Some(picture) = &live.drawing {
            picture.set_paintable(Some(&texture(&svg)));
        }
        for ((_, label), (_, text)) in live.value_labels.iter().zip(&texts) {
            label.set_label(text);
        }
    }

    /// `--screenshot … keyboard edit [perkey|rainbow|raindrop]`: a sample edit, not sent. True when made.
    pub(crate) fn keyboard_demo_edit(self: &Rc<Self>, device: &str, flags: &[String]) -> bool {
        let has = |f: &str| flags.iter().any(|a| a == f);
        let untouched = self
            .keyboard_page(device)
            .is_some_and(|p| p.pending.light.is_none() && p.pending.keys.is_none());
        if !has("edit") || !untouched {
            return false;
        }
        self.edit_keyboard(device, false, |page, k| {
            page.selected = "kb_light".into();
            let (caps, known) = (page.caps, page.known.clone());
            if has("perkey") {
                page.pending.select_per_key(&caps, k, None, "#000000");
                let (presets, _) = crate::core::key_presets(caps.id(), k.iso);
                let name = "Fixed rainbow"; // the built-in preset, as the Mac demo loads it
                if let Some((_, keys)) = presets.into_iter().find(|(n, _)| n == name) {
                    page.preset = Some(name.into());
                    let full = logic::full_keys(&caps, k, &keys);
                    page.pending.paint(&caps, k, None, &full);
                }
            } else if has("rainbow") {
                let _ = page.pending.edit_light(&caps, k, known.as_ref(), |l| {
                    l.effect = "rainbow".into();
                    l.gradient = Some("sunset".into());
                    l.direction = Some("left".into());
                });
            } else if has("raindrop") {
                let _ = page.pending.edit_light(&caps, k, known.as_ref(), |l| {
                    l.effect = "raindrop".into();
                    l.mode = Some("double".into());
                    l.color = Some("#3d8bff".into());
                    l.color2 = Some("#ff00ff".into());
                    l.background = Some("#1bff00".into());
                });
            } else {
                let _ = page.pending.edit_light(&caps, k, known.as_ref(), |l| {
                    l.effect = "static".into();
                    l.brightness = 80;
                    l.color = Some("#3d8bff".into());
                });
            }
        });
        true
    }
}
