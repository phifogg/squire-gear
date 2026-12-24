//! Editor for the DPI stages: value + colour per stage, the active stage, the stage count. Range, step, number of
//! stages and whether they have colours come from the model's dpi capability.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use squire_core::edit::Edit;
use squire_core::settings::MouseSettings;

use crate::pages::mouse_logic as logic;
use crate::widgets::{self, combo_row, value_row};
use crate::window::Window;

impl Window {
    /// A value + colour row per stage (shown only for a stage with separate X / Y), the active stage and the count.
    pub(crate) fn dpi_editor(self: &Rc<Self>, device: &str, group: &adw::PreferencesGroup, s: &MouseSettings) {
        let Some((caps, _, p)) = self.mouse_preview_of(device, s) else {
            return;
        };
        let Some(dpi) = caps.dpi.clone() else { return };
        if p.dpi.is_empty() {
            group.add(&value_row("Not read", ""));
            return;
        }
        let count = p.dpi_stage_count.filter(|c| *c > 0).unwrap_or(p.dpi.len() as u8);
        for stage in 1..=dpi.stages {
            let i = usize::from(stage - 1);
            let Some(value) = p.dpi.get(i).copied().flatten() else {
                break;
            };
            let mut note = if p.dpi_stage == Some(stage) {
                "active".to_owned()
            } else if stage <= count {
                String::new()
            } else {
                "not on the DPI button".to_owned()
            };
            if !logic::can_edit_dpi(&caps, s, stage) {
                if let Some(xy) = s.dpi_xy.get(i) {
                    if !note.is_empty() {
                        note.push_str(" · ");
                    }
                    note.push_str(&format!("X {} / Y {}, shown only", xy[0], xy[1]));
                }
                let row = value_row(&format!("Stage {stage}"), &format!("{value} DPI"));
                if !note.is_empty() {
                    row.set_subtitle(&note);
                }
                if dpi.colors {
                    row.add_suffix(&widgets::swatch(s.dpi_colors.get(i).map_or("none", String::as_str)));
                }
                group.add(&row);
                continue;
            }
            let adjustment = gtk::Adjustment::new(
                f64::from(value),
                f64::from(dpi.min),
                f64::from(dpi.max),
                f64::from(dpi.step),
                f64::from(dpi.step * 10),
                0.0,
            );
            let spin = adw::SpinRow::builder()
                .title(format!("Stage {stage}"))
                .digits(0)
                .snap_to_ticks(true)
                .adjustment(&adjustment)
                .build();
            if !note.is_empty() {
                spin.set_subtitle(&note);
            }
            // a model without stage colours has no button
            let button = p.dpi_colors.get(i).filter(|_| dpi.colors).map(|c| {
                let button = widgets::color_button(c);
                button.set_tooltip_text(Some("Stage colour"));
                button
            });
            let edit = {
                let (this, dev, step) = (Rc::clone(self), device.to_owned(), dpi.step);
                let (spin, button) = (spin.downgrade(), button.as_ref().map(|b| b.downgrade()));
                move || {
                    let Some(spin) = spin.upgrade() else { return };
                    let color = match &button {
                        Some(weak) => match weak.upgrade() {
                            Some(button) => Some(widgets::rgba_hex(&button.rgba())),
                            None => return,
                        },
                        None => None,
                    };
                    let value = (spin.value() / f64::from(step)).round() as i64 * i64::from(step);
                    let edit = Edit::Dpi {
                        stage: stage.into(),
                        dpi: value,
                        color,
                    };
                    this.edit_mouse_setting(&dev, |pending, _, s| {
                        pending.edit_other(s, &format!("dpi_{stage}"), edit)
                    });
                }
            };
            let on_value = edit.clone();
            spin.connect_value_notify(move |_| on_value());
            if let Some(button) = button {
                button.connect_rgba_notify(move |_| edit());
                spin.add_suffix(&button);
            }
            group.add(&spin);
        }
        let stages: Vec<String> = (1..=dpi.stages).map(|n| format!("Stage {n}")).collect();
        let active = combo_row(
            "Active stage",
            "The stage in use now",
            &stages,
            Some(usize::from(p.dpi_stage.unwrap_or(1).saturating_sub(1))),
        );
        let (this, dev) = (Rc::clone(self), device.to_owned());
        active.connect_selected_notify(move |row| {
            let stage = row.selected() as u8 + 1;
            this.edit_dpi_stages(&dev, Some(stage), None);
        });
        group.add(&active);
        if !dpi.stage_count {
            return; // the model cycles through every stage
        }
        let numbers: Vec<String> = (1..=dpi.stages).map(|n| n.to_string()).collect();
        let number = combo_row(
            "Stages on the DPI button",
            "The button cycles through these",
            &numbers,
            Some(usize::from(count.saturating_sub(1))),
        );
        let (this, dev) = (Rc::clone(self), device.to_owned());
        number.connect_selected_notify(move |row| {
            let count = row.selected() as u8 + 1;
            this.edit_dpi_stages(&dev, None, Some(count));
        });
        group.add(&number);
    }

    /// The active stage or the stage count; the page is drawn again, as the other choice and the stage notes may
    /// follow (after the signal's handler, so its row is not replaced while it runs).
    fn edit_dpi_stages(self: &Rc<Self>, device: &str, active: Option<u8>, count: Option<u8>) {
        self.edit_mouse_setting(device, |pending, caps, s| pending.edit_stages(caps, s, active, count));
        let this = Rc::clone(self);
        glib::idle_add_local_once(move || this.render());
    }
}
