//! Editor for the power card of a keyboard or a controller: sleep and the low-battery warning, each editable only
//! with a value Squire can write back. Sleep minutes and warning levels come from the model's kb_sleep and
//! kb_warning capabilities, or a controller's power capability (both values in one write: squire-ui's page).

use std::rc::Rc;

use adw::prelude::*;
use squire_core::battery::Battery;
use squire_core::settings::KeyboardSettings;

use crate::pages::keyboard_logic::{self as logic, capitalize, minutes_text, warning_text};
use crate::widgets::{combo_row, value_row};
use crate::window::Window;

impl Window {
    /// Battery, sleep and warning for keyboard `device` as read (`k`).
    pub(crate) fn kb_power_editor(
        self: &Rc<Self>,
        device: &str,
        prefs: &adw::PreferencesPage,
        k: &KeyboardSettings,
        battery: Option<&Battery>,
    ) {
        let Some((caps, p)) = self.keyboard_page(device).map(|page| {
            let (p, _) = logic::preview(k, &page.pending, page.known.as_ref());
            (page.caps, p)
        }) else {
            return;
        };
        let group = adw::PreferencesGroup::builder()
            .title("Power")
            .description("Battery")
            .build();
        if let Some(percent) = battery.and_then(|b| b.percent) {
            let row = value_row("Battery", &format!("{percent} %"));
            if battery.is_some_and(|b| b.charging) {
                row.set_subtitle("charging");
            }
            group.add(&row);
        }
        if caps.can_edit_sleep(k) {
            let minutes = caps.sleep_minutes();
            let names: Vec<String> = minutes.iter().map(|m| minutes_text(*m)).collect();
            let row = combo_row(
                "Sleep after",
                "",
                &names,
                minutes.iter().position(|m| *m == p.sleep_minutes),
            );
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_selected_notify(move |row| {
                if let Some(m) = minutes.get(row.selected() as usize).copied() {
                    this.edit_keyboard(&dev, false, move |page, k| page.edit_sleep(k, m));
                }
            });
            group.add(&row);
        } else {
            let row = value_row("Sleep after", &minutes_text(k.sleep_minutes));
            row.set_subtitle("Not a value Squire can write back, so it is shown only");
            group.add(&row);
        }
        if caps.can_edit_warning(k) {
            let levels = caps.warning_choices();
            let names: Vec<String> = levels.iter().map(|w| capitalize(&warning_text(Some(*w)))).collect();
            let row = combo_row(
                "Low-battery warning",
                "Squire's notification uses this level",
                &names,
                levels.iter().position(|w| Some(*w) == p.low_warning),
            );
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_selected_notify(move |row| {
                if let Some(w) = levels.get(row.selected() as usize).copied() {
                    this.edit_keyboard(&dev, false, move |page, k| page.edit_warning(k, w));
                }
            });
            group.add(&row);
        } else {
            let row = value_row("Low-battery warning", &warning_text(k.low_warning));
            row.set_subtitle("Not a level Squire can write back (10–50 % or never), so it is shown only");
            group.add(&row);
        }
        prefs.add(&group);
    }
}
