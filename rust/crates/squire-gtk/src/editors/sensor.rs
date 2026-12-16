//! Editor for the sensor chip: polling rate, lift-off distance, surface, angle snapping and tuning, each editable
//! only with values Squire can write back; the button response is shown only. The choices come from the model's
//! polling, surface and sensor capabilities.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::edit::Edit;
use squire_core::settings::MouseSettings;

use crate::pages::mouse_logic as logic;
use crate::widgets::{self, combo_row, value_row};
use crate::window::Window;

impl Window {
    /// The sensor's rows for mouse `device` as read (`s`).
    pub(crate) fn sensor_editor(self: &Rc<Self>, device: &str, group: &adw::PreferencesGroup, s: &MouseSettings) {
        let Some((caps, _, p)) = self.mouse_preview_of(device, s) else {
            return;
        };
        // one edit to `key`, made by the choice at index `i` of `values`
        let connect = |row: &adw::ComboRow, key: &'static str, edits: Vec<Edit>| {
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_selected_notify(move |row| {
                if let Some(edit) = edits.get(row.selected() as usize).cloned() {
                    this.edit_mouse_setting(&dev, |pending, _, s| pending.edit_other(s, key, edit));
                }
            });
        };

        if let Some(polling) = caps.polling.as_ref().filter(|_| logic::can_edit_polling(&caps, s)) {
            let mut rates = polling.write_hz.clone();
            rates.sort_unstable();
            let names: Vec<String> = rates.iter().map(|hz| format!("{hz} Hz")).collect();
            let row = combo_row(
                "Polling rate",
                "Reports per second",
                &names,
                rates.iter().position(|hz| Some(*hz) == p.polling_hz),
            );
            connect(
                &row,
                "polling_hz",
                rates.iter().map(|hz| Edit::Polling { hz: (*hz).into() }).collect(),
            );
            group.add(&row);
        } else if caps.polling.is_some() {
            let row = value_row(
                "Polling rate",
                &s.polling_hz.map_or("–".into(), |hz| format!("{hz} Hz")),
            );
            row.set_subtitle(&format!("raw 0x{:02x}", s.polling_raw.unwrap_or(0)));
            group.add(&row);
        }

        if let Some(surface) = &caps.surface {
            if logic::can_edit_liftoff(&caps, s) {
                let names: Vec<String> = surface.liftoff.iter().map(|l| capitalize(l)).collect();
                let row = combo_row(
                    "Lift-off distance",
                    "The surface setting stays as it is",
                    &names,
                    surface.liftoff.iter().position(|l| Some(l) == p.liftoff.as_ref()),
                );
                connect(
                    &row,
                    "liftoff",
                    surface
                        .liftoff
                        .iter()
                        .map(|l| Edit::Liftoff { liftoff: l.clone() })
                        .collect(),
                );
                group.add(&row);
            } else {
                let row = value_row("Lift-off distance", &capitalize(s.liftoff.as_deref().unwrap_or("–")));
                row.set_subtitle("Shown only: the surface is not one Squire knows, so it is left alone");
                group.add(&row);
            }
            if logic::can_edit_surface(&caps, s) {
                let choices = surface.choices();
                let names: Vec<String> = choices.iter().map(|id| surface.name(Some(*id))).collect();
                // the names are long (up to 47 characters): no subtitle, so the value gets the room; the list
                // wraps instead of cutting names off
                let row = combo_row(
                    "Surface",
                    "",
                    &names,
                    choices.iter().position(|id| Some(*id) == p.surface_id),
                );
                row.set_tooltip_text(Some("Mouse pad preset; the lift-off stays as it is"));
                row.set_list_factory(Some(&widgets::wrapping_list_factory(&row)));
                connect(
                    &row,
                    "surface_id",
                    choices.iter().map(|id| Edit::Surface { id: (*id).into() }).collect(),
                );
                group.add(&row);
            } else {
                let row = value_row("Surface", &surface.name(s.surface_id));
                row.set_subtitle("Not a preset Squire knows (a calibration?), so it is left alone");
                group.add(&row);
            }
        }

        if let (Some(_), Some(on)) = (&caps.sensor, p.angle_snapping) {
            let row = adw::SwitchRow::builder()
                .title("Angle snapping")
                .subtitle("Straightens nearly horizontal and vertical movements")
                .active(on)
                .build();
            let (this, dev) = (Rc::clone(self), device.to_owned());
            row.connect_active_notify(move |row| {
                let edit = Edit::AngleSnapping { on: row.is_active() };
                this.edit_mouse_setting(&dev, |pending, _, s| pending.edit_other(s, "angle_snapping", edit));
            });
            group.add(&row);
        }
        if let (Some(sensor), Some(degrees)) = (&caps.sensor, p.angle_tuning) {
            let mut values = sensor.tuning_degrees.clone();
            if !values.contains(&degrees) {
                values.push(degrees); // shown, not offered as a write
            }
            let names: Vec<String> = values.iter().map(|d| format!("{d}°")).collect();
            let row = combo_row(
                "Angle tuning",
                "Rotates the sensor's axes, in steps of 5°",
                &names,
                values.iter().position(|d| *d == degrees),
            );
            let edits = values
                .iter()
                .filter(|d| sensor.tuning_degrees.contains(d))
                .map(|d| Edit::AngleTuning { degrees: (*d).into() })
                .collect();
            connect(&row, "angle_tuning", edits);
            group.add(&row);
        }
        let response = match (s.debounce_ms, s.debounce_index) {
            (Some(ms), _) => format!("{ms} ms"),
            (None, Some(i)) => format!("index {i}"),
            _ => "–".into(),
        };
        group.add(&value_row("Button response", &response));
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}
