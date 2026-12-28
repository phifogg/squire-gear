//! Editor for a controller's lights: the zone (all zones at once, or left, right, logo), its effect, brightness,
//! colour, speed and direction, each shown only for an effect that has it. The zones, effects and choices come from
//! the model's pad_lighting capability; squire-ui's pad_logic keeps the edits.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::settings::KeyboardSettings;

use crate::pages::pad_logic as pad;
use crate::widgets::{self, combo_row, value_row};
use crate::window::Window;

impl Window {
    /// The lights of controller `device` as read (`k`) with the edits not sent yet.
    pub(crate) fn pad_lighting_editor(
        self: &Rc<Self>,
        device: &str,
        prefs: &adw::PreferencesPage,
        k: &KeyboardSettings,
    ) {
        let Some((l, zone, shown)) = self.keyboard_page(device).and_then(|page| {
            let l = page.caps.pad_lighting()?;
            let zone = page.light_zone.clone();
            let shown = page.light(k, &zone);
            Some((l, zone, shown))
        }) else {
            return;
        };
        let group = adw::PreferencesGroup::builder().title("Lights").build();
        let zones = l.zones();
        let names: Vec<String> = zones.iter().map(|z| pad::zone_name(z)).collect();
        let row = combo_row(
            "Zone",
            &pad::zone_note(l, k, &zone),
            &names,
            zones.iter().position(|z| *z == zone),
        );
        let (this, dev) = (Rc::clone(self), device.to_owned());
        row.connect_selected_notify(move |row| {
            if let Some(z) = zones.get(row.selected() as usize) {
                let z = (*z).to_owned();
                this.edit_keyboard(&dev, true, move |page, _| page.light_zone = z);
            }
        });
        group.add(&row);
        let Some(v) = shown else {
            group.add(&value_row("Not read", ""));
            prefs.add(&group);
            return;
        };

        let effects = pad::effect_choices(l, &zone, Some(&v.effect));
        let names: Vec<String> = effects.iter().map(|e| pad::effect_name(e)).collect();
        let writable = pad::writable(l, &zone, &v.effect);
        let row = combo_row(
            "Effect",
            if writable {
                ""
            } else {
                "Squire cannot write this effect: pick another one"
            },
            &names,
            effects.iter().position(|e| *e == v.effect),
        );
        let (this, dev) = (Rc::clone(self), device.to_owned());
        row.connect_selected_notify(move |row| {
            if let Some(e) = effects.get(row.selected() as usize).cloned() {
                this.edit_keyboard(&dev, true, move |page, k| page.edit_pad_light(k, |v| v.effect = e));
            }
        });
        group.add(&row);
        let effect = pad::effect(l, &v.effect);
        if !writable || v.effect == "off" {
            prefs.add(&group);
            return;
        }

        let brightness_row = adw::ActionRow::builder().title("Brightness").build();
        let scale = widgets::brightness_scale(v.brightness);
        let (this, dev) = (Rc::clone(self), device.to_owned());
        scale.connect_value_changed(move |sc| {
            let value = sc.value().round() as u8;
            this.edit_keyboard(&dev, false, move |page, k| {
                page.edit_pad_light(k, |v| v.brightness = value)
            });
        });
        brightness_row.add_suffix(&scale);
        group.add(&brightness_row);

        if effect.as_ref().is_some_and(|e| e.color) {
            let color_row = adw::ActionRow::builder().title("Color").build();
            let button = widgets::color_button(&v.color);
            let (this, dev) = (Rc::clone(self), device.to_owned());
            button.connect_rgba_notify(move |b| {
                let hex = widgets::rgba_hex(&b.rgba());
                this.edit_keyboard(&dev, false, move |page, k| page.edit_pad_light(k, |v| v.color = hex));
            });
            color_row.add_suffix(&button);
            group.add(&color_row);
        }
        if effect.as_ref().is_some_and(|e| e.speed) {
            let speeds: Vec<String> = l.speeds().iter().map(|s| (*s).to_owned()).collect();
            let names: Vec<String> = speeds.iter().map(|s| pad::choice_name(s)).collect();
            let row = combo_row("Speed", "", &names, speeds.iter().position(|s| *s == v.speed));
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_selected_notify(move |row| {
                if let Some(s) = speeds.get(row.selected() as usize).cloned() {
                    this.edit_keyboard(&dev, false, move |page, k| page.edit_pad_light(k, |v| v.speed = s));
                }
            });
            group.add(&row);
        }
        if effect.as_ref().is_some_and(|e| e.direction) {
            let directions: Vec<String> = l.directions().iter().map(|d| (*d).to_owned()).collect();
            let names: Vec<String> = directions.iter().map(|d| pad::choice_name(d)).collect();
            let row = combo_row(
                "Direction",
                "",
                &names,
                directions.iter().position(|d| *d == v.direction),
            );
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_selected_notify(move |row| {
                if let Some(d) = directions.get(row.selected() as usize).cloned() {
                    this.edit_keyboard(&dev, false, move |page, k| page.edit_pad_light(k, |v| v.direction = d));
                }
            });
            group.add(&row);
        }
        prefs.add(&group);
    }
}
