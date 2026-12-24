//! The mouse page: the drawing with hotspots and callouts, the chips below it and, on the right, the editor of the
//! selected zone (one editor per capability: led_zones, dpi, sensor, power). A model without a drawing gets the
//! plain stage.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::battery::Battery;
use squire_core::settings::{Led, MouseSettings, Settings};

use super::mouse_logic::{self as logic, MouseCaps, Pending};
use super::{MousePage, Page};
use crate::drawings::mouse as drawing;
use crate::widgets::{self, texture, value_row};
use crate::window::Window;

/// The mouse page of the window: its settings when read ok, its page and the battery.
pub struct Shown {
    pub(crate) device: String,
    pub(crate) settings: MouseSettings,
    pub(crate) battery: Option<Battery>,
}

impl Window {
    fn mouse_page(&self, device: &str) -> Option<std::cell::RefMut<'_, MousePage>> {
        std::cell::RefMut::filter_map(self.state.borrow_mut(), |st| match st.pages.get_mut(device) {
            Some(Page::Mouse(p)) => Some(&mut **p),
            _ => None,
        })
        .ok()
    }

    /// Show zone `zone` of the mouse page on the right.
    pub(crate) fn select_mouse_zone(self: &Rc<Self>, device: &str, zone: &str) {
        if let Some(mut page) = self.mouse_page(device) {
            page.selected = zone.into();
        }
        self.render();
    }

    fn mouse_card(self: &Rc<Self>, shown: &Shown, zone: &str, title: &str, width: i32) -> gtk::Button {
        let (selected, value) = {
            let page = self.mouse_page(&shown.device).expect("a mouse page");
            let preview = page.pending.preview(&page.caps, &shown.settings);
            (page.selected == zone, logic::zone_summary(&page.caps, &preview, zone))
        };
        let (button, label) = widgets::card(title, &value, width, selected);
        let (this, device, zone_owned) = (Rc::clone(self), shown.device.clone(), zone.to_owned());
        button.connect_clicked(move |_| this.select_mouse_zone(&device, &zone_owned));
        self.live.borrow_mut().value_labels.push((zone.into(), label));
        button
    }

    /// The stage: the drawing with hotspots, callouts and chips, or the plain stage.
    pub(crate) fn mouse_stage(self: &Rc<Self>, shown: &Shown) -> gtk::Widget {
        let (caps, selected, preview) = {
            let page = self.mouse_page(&shown.device).expect("a mouse page");
            (
                page.caps.clone(),
                page.selected.clone(),
                page.pending.preview(&page.caps, &shown.settings),
            )
        };
        let title = widgets::stage_title(&shown.settings.name, shown.battery.as_ref());
        let art = drawing::layout(&shown.device).filter(|_| !self.options.plain);
        let (Some(art), Some(svg)) = (art, drawing::svg(&shown.device, &preview)) else {
            let cards: Vec<gtk::Button> = caps
                .page_zones()
                .iter()
                .map(|(zone, t)| self.mouse_card(shown, zone, t, 190))
                .collect();
            return widgets::plain_stage(&title, &cards, drawing::STAGE_W);
        };
        let fixed = gtk::Fixed::new();
        fixed.set_size_request(drawing::STAGE_W, drawing::STAGE_H);
        fixed.put(&title, 32.0, 24.0);
        let (x, y, w, h) = art.drawing;
        let picture = gtk::Picture::for_paintable(&texture(&svg));
        picture.set_size_request(w, h);
        picture.set_can_shrink(true);
        picture.set_alternative_text(Some(art.alt));
        fixed.put(&picture, f64::from(x), f64::from(y));
        self.live.borrow_mut().drawing = Some(picture);
        for &(zone, lx, ly, lw) in art.lines {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            line.add_css_class("squire-line");
            if zone == selected {
                line.add_css_class("selected");
            }
            line.set_size_request(lw, 1);
            fixed.put(&line, f64::from(lx), f64::from(ly));
        }
        for &(zone, hx, hy, hw, hh) in art.hotspots {
            let spot = gtk::Button::builder().tooltip_text(logic::zone_title(zone)).build();
            spot.add_css_class("squire-hotspot");
            if zone == selected {
                spot.add_css_class("selected");
            }
            spot.update_property(&[gtk::accessible::Property::Label(&logic::zone_title(zone))]);
            spot.set_size_request(hw, hh);
            let (this, device) = (Rc::clone(self), shown.device.clone());
            spot.connect_clicked(move |_| this.select_mouse_zone(&device, zone));
            fixed.put(&spot, f64::from(hx), f64::from(hy));
        }
        for &(zone, cx, cy) in art.callouts {
            let card = self.mouse_card(shown, zone, &logic::card_title(zone), 150);
            fixed.put(&card, f64::from(cx), f64::from(cy));
        }
        let chips: Vec<gtk::Button> = art
            .chips
            .iter()
            .map(|zone| self.mouse_card(shown, zone, &logic::card_title(zone), 190))
            .collect();
        let row = widgets::chip_row(
            "Click a highlighted part, or one of these:",
            &chips,
            drawing::STAGE_W - 64,
        );
        fixed.put(&row, 32.0, 520.0);
        fixed.upcast()
    }

    /// The right column: the selected zone's editor, then the device's facts.
    pub(crate) fn mouse_inspector(self: &Rc<Self>, shown: &Shown) -> gtk::Widget {
        let (caps, zone) = {
            let page = self.mouse_page(&shown.device).expect("a mouse page");
            (page.caps.clone(), page.selected.clone())
        };
        let s = &shown.settings;
        let page = adw::PreferencesPage::new();
        page.set_hexpand(false);
        let group = adw::PreferencesGroup::builder()
            .title(logic::zone_title(&zone))
            .description(logic::zone_kind(&zone))
            .build();
        match zone.as_str() {
            z if caps.is_led(z) => self.led_zone_editor(&shown.device, &group, z, s),
            "dpi" => self.dpi_editor(&shown.device, &group, s),
            "sensor" => self.sensor_editor(&shown.device, &group, s),
            "power" => self.power_editor(&shown.device, &group, s, shown.battery.as_ref()),
            _ => group.add(&value_row("Not read", "")),
        }
        page.add(&group);
        let info = adw::PreferencesGroup::builder().title("Device").build();
        for (title, value, subtitle) in logic::device_rows(s) {
            let row = value_row(&title, &value);
            if !subtitle.is_empty() {
                row.set_subtitle(&subtitle);
            }
            info.add(&row);
        }
        page.add(&info);
        page.upcast()
    }

    /// An LED edit to `zone` (or every zone while "Same effect on all zones" is on).
    pub(crate) fn edit_led(self: &Rc<Self>, device: &str, zone: &str, change: impl Fn(&mut Led)) {
        let settings = match self.state.borrow().reading.settings.get(device) {
            Some(Settings::Mouse(s)) => s.clone(),
            _ => return,
        };
        if let Some(mut page) = self.mouse_page(device) {
            let caps = page.caps.clone();
            page.pending.edit(&caps, &settings, zone, change);
        }
        self.update_preview();
    }

    /// A DPI, sensor or power edit (`stages`: the active stage / count pair, which keep each other consistent).
    pub(crate) fn edit_mouse_setting(
        self: &Rc<Self>,
        device: &str,
        change: impl FnOnce(&mut Pending, &MouseCaps, &MouseSettings),
    ) {
        let settings = match self.state.borrow().reading.settings.get(device) {
            Some(Settings::Mouse(s)) => s.clone(),
            _ => return,
        };
        if let Some(mut page) = self.mouse_page(device) {
            let caps = page.caps.clone();
            change(&mut page.pending, &caps, &settings);
        }
        self.update_preview();
    }

    /// The pending edits and the settings as they will be, for an editor.
    pub(crate) fn mouse_preview_of(
        &self,
        device: &str,
        s: &MouseSettings,
    ) -> Option<(MouseCaps, Pending, MouseSettings)> {
        let page = self.mouse_page(device)?;
        let preview = page.pending.preview(&page.caps, s);
        Some((page.caps.clone(), page.pending.clone(), preview))
    }

    /// After an edit: the drawing, callouts / chips and the LED editor's rows follow the pending edits.
    pub(crate) fn mouse_preview(&self, device: &str) {
        let st = self.state.borrow();
        let (Some(Page::Mouse(page)), Some(Settings::Mouse(s))) =
            (st.pages.get(device), st.reading.settings.get(device))
        else {
            return;
        };
        let preview = page.pending.preview(&page.caps, s);
        let live = self.live.borrow();
        if let (Some(picture), Some(svg)) = (&live.drawing, drawing::svg(device, &preview)) {
            picture.set_paintable(Some(&texture(&svg)));
        }
        for (zone, label) in &live.value_labels {
            label.set_label(&logic::zone_summary(&page.caps, &preview, zone));
        }
        if let Some(led) = preview.leds.get(&page.selected) {
            if let Some(row) = &live.brightness_row {
                row.set_visible(led.mode != "off");
            }
            if let Some(row) = &live.color_row {
                row.set_visible(logic::shows_color(&led.mode));
            }
        }
    }
}
