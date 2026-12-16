//! Editor for a mouse's LED zones: effect, brightness, colour, "Same effect on all zones". The zones and the
//! effects Squire writes come from the model's led_zones capability.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::settings::MouseSettings;

use crate::pages::mouse_logic as logic;
use crate::pages::Page;
use crate::widgets::{self, value_row};
use crate::window::Window;

impl Window {
    /// One light zone: the editor for a zone the mouse reported, else "Not read".
    pub(crate) fn led_zone_editor(
        self: &Rc<Self>,
        device: &str,
        group: &adw::PreferencesGroup,
        zone: &str,
        s: &MouseSettings,
    ) {
        let Some(read) = s.leds.get(zone) else {
            group.add(&value_row("Not read", ""));
            return;
        };
        let (write_modes, led, linked) = {
            let st = self.state.borrow();
            let Some(Page::Mouse(page)) = st.pages.get(device) else {
                return;
            };
            (
                page.caps.led_zones.write_modes.clone(),
                page.pending.leds.get(zone).unwrap_or(read).clone(),
                page.pending.linked,
            )
        };
        // only an effect Squire can write can be copied to the other zones
        let linkable = write_modes.contains(&led.mode);
        let link = adw::SwitchRow::builder()
            .title("Same effect on all zones")
            .subtitle(if linkable {
                "One edit sets logo, scroll wheel and side light"
            } else {
                "Not for an effect Squire cannot write"
            })
            .active(linked && linkable)
            .sensitive(linkable)
            .build();
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        link.connect_active_notify(move |row| {
            let on = row.is_active();
            if let Some(Page::Mouse(page)) = this.state.borrow_mut().pages.get_mut(&dev) {
                page.pending.linked = on;
            }
            if on {
                this.edit_led(&dev, &z, |_| {}); // copy this zone to the others
            }
        });
        group.add(&link);

        let names: Vec<&str> = write_modes.iter().map(|m| logic::mode_name(m)).collect();
        let effect = adw::ComboRow::builder()
            .title("Effect")
            .model(&gtk::StringList::new(&names))
            .build();
        effect.set_selected(
            write_modes
                .iter()
                .position(|m| *m == led.mode)
                .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32),
        );
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        effect.connect_selected_notify(move |row| {
            if let Some(mode) = write_modes.get(row.selected() as usize).cloned() {
                this.edit_led(&dev, &z, move |l| l.mode = mode.clone());
            }
        });
        group.add(&effect);

        let brightness_row = adw::ActionRow::builder().title("Brightness").build();
        let scale = widgets::brightness_scale(led.brightness);
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        scale.connect_value_changed(move |sc| {
            let value = sc.value().round() as u8;
            this.edit_led(&dev, &z, move |l| l.brightness = value);
        });
        brightness_row.add_suffix(&scale);
        group.add(&brightness_row);

        let color_row = adw::ActionRow::builder().title("Color").build();
        let button = widgets::color_button(&led.color);
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        button.connect_rgba_notify(move |b| {
            let hex = widgets::rgba_hex(&b.rgba());
            this.edit_led(&dev, &z, move |l| l.color = hex.clone());
        });
        color_row.add_suffix(&button);
        group.add(&color_row);
        let mut live = self.live.borrow_mut();
        live.brightness_row = Some(brightness_row);
        live.color_row = Some(color_row);
    }
}
