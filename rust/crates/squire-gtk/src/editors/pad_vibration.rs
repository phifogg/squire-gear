//! Editor for a controller's vibration: a slider per motor (0-100 %), left before right, top before bottom. The
//! motors changed are written together on Apply (squire-ui's vib_logic).

use std::rc::Rc;

use adw::prelude::*;
use squire_core::settings::KeyboardSettings;

use crate::pages::vib_logic as vib;
use crate::widgets::{self, value_row};
use crate::window::Window;

impl Window {
    /// The vibration motors of controller `device` as read (`k`), with their pending edits.
    pub(crate) fn pad_vibration_editor(
        self: &Rc<Self>,
        device: &str,
        prefs: &adw::PreferencesPage,
        k: &KeyboardSettings,
    ) {
        let shown: Vec<(String, Option<u8>)> = {
            let Some(page) = self.keyboard_page(device) else {
                return;
            };
            let Some(v) = page.caps.pad_vibration() else {
                return;
            };
            vib::motors(v)
                .into_iter()
                .map(|motor| (motor.to_owned(), page.vibration(k, motor)))
                .collect()
        };
        let group = adw::PreferencesGroup::builder()
            .title("Vibration")
            .description("Strength of each motor")
            .build();
        for (motor, level) in shown {
            let title = vib::motor_name(&motor);
            let Some(level) = level else {
                group.add(&value_row(&title, "not read"));
                continue;
            };
            let row = adw::ActionRow::builder().title(title).build();
            let scale = widgets::brightness_scale(level);
            let (this, dev) = (Rc::clone(self), device.to_owned());
            scale.connect_value_changed(move |sc| {
                let value = sc.value().round() as u8;
                let motor = motor.clone();
                this.edit_keyboard(&dev, false, move |page, k| page.edit_vibration(k, &motor, value));
            });
            row.add_suffix(&scale);
            group.add(&row);
        }
        prefs.add(&group);
    }
}
