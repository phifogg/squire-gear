//! Editor for the mouse's power chip: auto power-off and the low-battery warning, always written together. The
//! minutes and levels Squire writes come from the model's power capability.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::battery::Battery;
use squire_core::edit::Edit;
use squire_core::settings::MouseSettings;

use crate::pages::mouse_logic as logic;
use crate::widgets::{combo_row, value_row};
use crate::window::Window;

fn minutes_text(m: Option<u8>) -> String {
    m.map_or("Never".into(), |m| format!("{m} min"))
}

impl Window {
    /// Battery, power-off and warning for mouse `device` as read (`s`).
    pub(crate) fn power_editor(
        self: &Rc<Self>,
        device: &str,
        group: &adw::PreferencesGroup,
        s: &MouseSettings,
        battery: Option<&Battery>,
    ) {
        if let Some(percent) = battery.and_then(|b| b.percent) {
            let row = value_row("Battery", &format!("{percent} %"));
            if battery.is_some_and(|b| b.charging) {
                row.set_subtitle("charging");
            }
            group.add(&row);
        }
        let Some((caps, _, p)) = self.mouse_preview_of(device, s) else {
            return;
        };
        let Some(power) = caps.power.clone().filter(|_| logic::can_edit_power(&caps, s)) else {
            group.add(&value_row("Turn off after", &minutes_text(s.power_off_minutes)));
            let row = value_row(
                "Low-battery warning",
                &s.low_warning.map_or("–".into(), |w| format!("{w} %")),
            );
            row.set_subtitle("Not one Squire can write back (10–50 %), so power is shown only");
            group.add(&row);
            return;
        };
        // both values go out together: the one chosen and the other as it will be
        let edit = {
            let (this, dev) = (Rc::clone(self), device.to_owned());
            move |off: Option<Option<u8>>, warning: Option<u8>| {
                let (this, dev) = (Rc::clone(&this), dev.clone());
                this.clone().edit_mouse_setting(&dev, move |pending, caps, s| {
                    let p = pending.preview(caps, s);
                    let edit = Edit::Power {
                        off_minutes: off.unwrap_or(p.power_off_minutes).map(i64::from),
                        low_warning: warning.or(p.low_warning).unwrap_or(0).into(),
                    };
                    pending.edit_other(s, "power", edit);
                });
            }
        };
        let names: Vec<String> = power.power_off_minutes.iter().map(|m| minutes_text(*m)).collect();
        let off = combo_row(
            "Turn off after",
            "",
            &names,
            power.power_off_minutes.iter().position(|m| *m == p.power_off_minutes),
        );
        let (choices, on_off) = (power.power_off_minutes.clone(), edit.clone());
        off.connect_selected_notify(move |row| {
            if let Some(m) = choices.get(row.selected() as usize) {
                on_off(Some(*m), None);
            }
        });
        group.add(&off);
        let names: Vec<String> = power.warning_levels.iter().map(|w| format!("{w} %")).collect();
        let warn = combo_row(
            "Low-battery warning",
            "Squire's notification uses this level",
            &names,
            power.warning_levels.iter().position(|w| Some(*w) == p.low_warning),
        );
        let levels = power.warning_levels.clone();
        warn.connect_selected_notify(move |row| {
            if let Some(w) = levels.get(row.selected() as usize) {
                edit(None, Some(*w));
            }
        });
        group.add(&warn);
    }
}
