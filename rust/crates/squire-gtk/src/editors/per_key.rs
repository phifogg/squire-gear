//! Editor for per-key colours: brush, fill / off, presets kept by Squire (its defaults per layout and the owner's
//! own, in the state folder; the keyboard cannot store per-key colours). The key ids per layout come from the
//! model's per_key capability.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::settings::KeyboardSettings;

use crate::core;
use crate::pages::keyboard_logic::{self as logic, Keys};
use crate::widgets::{self, value_row};
use crate::window::Window;

impl Window {
    /// Brush colour, fill / off, the preset list (Squire's defaults and the owner's) and save / delete.
    pub(crate) fn per_key_editor(self: &Rc<Self>, device: &str, group: &adw::PreferencesGroup, k: &KeyboardSettings) {
        let Some((caps, sent_only, brush, preset)) = self.keyboard_page(device).map(|p| {
            (
                p.caps,
                p.keys_active.is_some() && p.pending.keys.is_none(),
                p.brush.clone(),
                p.preset.clone(),
            )
        }) else {
            return;
        };
        if sent_only {
            let row = value_row("On the keyboard", "Per-key colors");
            row.set_subtitle("Sent from this window; Squire cannot tell whether the keyboard still shows them");
            group.add(&row);
        }
        let drawn = self.live.borrow().drawing.is_some();
        let brush_row = adw::ActionRow::builder()
            .title("Brush color")
            .subtitle(if drawn {
                "Click or drag over keys in the drawing to paint them"
            } else {
                "No drawing of this keyboard yet: Fill, Off and presets set the keys"
            })
            .build();
        let button = widgets::color_button(&brush);
        let (this, dev) = (Rc::clone(self), device.to_owned());
        button.connect_rgba_notify(move |b| {
            if let Some(mut page) = this.keyboard_page(&dev) {
                page.brush = widgets::rgba_hex(&b.rgba());
            }
        });
        brush_row.add_suffix(&button);
        group.add(&brush_row);

        let fill = adw::ActionRow::builder()
            .title("All keys")
            .subtitle("Paint every key with the brush color, or turn all off")
            .build();
        for (label, color) in [("Fill", None), ("Off", Some("#000000"))] {
            let b = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
            let (this, dev) = (Rc::clone(self), device.to_owned());
            b.connect_clicked(move |_| {
                this.edit_keyboard(&dev, false, |page, k| {
                    let c = color.map_or_else(|| page.brush.clone(), str::to_owned);
                    let all: Keys = page.caps.key_ids(k.iso).into_iter().map(|id| (id, c.clone())).collect();
                    page.paint(k, &all);
                });
            });
            fill.add_suffix(&b);
        }
        group.add(&fill);

        let (stored, builtin) = core::key_presets(caps.id(), k.iso);
        let names: Vec<String> = stored.iter().map(|(n, _)| n.clone()).collect();
        let mut items = vec!["–".to_owned()];
        items.extend(names.iter().cloned());
        let choose = widgets::combo_row("Preset", "", &items, None);
        choose.set_use_subtitle(true); // the chosen name goes below the title
        choose.set_tooltip_text(Some("Squire defaults, or your own saved on this computer"));
        choose.set_list_factory(Some(&preset_factory(builtin.clone())));
        choose.set_selected(
            preset
                .as_ref()
                .and_then(|p| names.iter().position(|n| n == p))
                .map_or(0, |i| i as u32 + 1),
        );
        let (this, dev) = (Rc::clone(self), device.to_owned());
        choose.connect_selected_notify(move |row| {
            let i = row.selected() as usize;
            let Some((name, keys)) = i.checked_sub(1).and_then(|i| stored.get(i)).cloned() else {
                return;
            };
            this.edit_keyboard(&dev, false, move |page, k| {
                if page.preset.as_deref() != Some(&name) {
                    page.preset = Some(name);
                    let full = logic::full_keys(&page.caps, k, &keys);
                    page.paint(k, &full);
                }
            });
        });
        group.add(&choose);

        let manage = adw::ActionRow::builder().title("Manage presets").build();
        let save = gtk::Button::builder()
            .label("Save as…")
            .valign(gtk::Align::Center)
            .build();
        let (this, dev) = (Rc::clone(self), device.to_owned());
        save.connect_clicked(move |_| this.save_preset(&dev));
        manage.add_suffix(&save);
        let own = preset
            .as_ref()
            .is_some_and(|p| names.contains(p) && !builtin.contains(p));
        let delete = gtk::Button::builder()
            .label("Delete")
            .valign(gtk::Align::Center)
            .sensitive(own)
            .build();
        delete.add_css_class("destructive-action");
        let (this, dev) = (Rc::clone(self), device.to_owned());
        delete.connect_clicked(move |_| this.delete_preset(&dev));
        manage.add_suffix(&delete);
        group.add(&manage);
    }

    /// Ask for a name and save the keys as a preset (in Squire's state folder, not on the keyboard).
    fn save_preset(self: &Rc<Self>, device: &str) {
        let Some(k) = self.keyboard_settings(device) else {
            return;
        };
        let Some((keys, current)) = self
            .keyboard_page(device)
            .map(|p| (p.current_keys(&k), p.preset.clone()))
        else {
            return;
        };
        let (_, builtin) = core::key_presets(device, k.iso);
        let dialog = adw::MessageDialog::new(
            Some(&self.window),
            Some("Save key preset"),
            Some("Stored by Squire on this computer, not on the keyboard. The same name replaces a preset."),
        );
        let entry = gtk::Entry::builder()
            .placeholder_text("Name")
            .activates_default(true)
            .text(current.filter(|c| !builtin.contains(c)).unwrap_or_default())
            .build();
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("save", "Save");
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        let (this, dev) = (Rc::clone(self), device.to_owned());
        dialog.connect_response(None, move |_, response| {
            let name = entry.text().trim().to_owned();
            if response != "save" || name.is_empty() {
                return;
            }
            match core::save_key_preset(&dev, &name, &keys) {
                Ok(()) => {
                    if let Some(mut page) = this.keyboard_page(&dev) {
                        page.preset = Some(name.clone());
                    }
                    this.toasts
                        .add_toast(adw::Toast::new(&format!("Preset “{name}” saved in Squire")));
                    this.render();
                }
                Err(e) => this.toasts.add_toast(adw::Toast::new(&format!("Not saved: {e}"))),
            }
        });
        dialog.present();
    }

    /// Delete the chosen preset (Squire's copy only) after asking.
    fn delete_preset(self: &Rc<Self>, device: &str) {
        let Some(name) = self.keyboard_page(device).and_then(|p| p.preset.clone()) else {
            return;
        };
        let dialog = adw::MessageDialog::new(
            Some(&self.window),
            Some(&format!("Delete “{name}”?")),
            Some("Only the preset in Squire is deleted."),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        let (this, dev) = (Rc::clone(self), device.to_owned());
        dialog.connect_response(None, move |_, response| {
            if response == "delete" {
                core::delete_key_preset(&dev, &name);
                if let Some(mut page) = this.keyboard_page(&dev) {
                    page.preset = None;
                }
                this.render();
            }
        });
        dialog.present();
    }
}

/// The preset list's rows: the name, and "Squire default" below Squire's own presets.
fn preset_factory(builtin: Vec<String>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 0);
        bx.append(&gtk::Label::builder().xalign(0.0).build());
        let note = gtk::Label::builder().xalign(0.0).label("Squire default").build();
        note.add_css_class("caption");
        note.add_css_class("dim-label");
        bx.append(&note);
        item.set_child(Some(&bx));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(bx), Some(text)) = (item.child(), item.item().and_downcast::<gtk::StringObject>()) else {
            return;
        };
        let name = text.string().to_string();
        if let Some(label) = bx.first_child().and_downcast::<gtk::Label>() {
            label.set_label(&name);
        }
        if let Some(note) = bx.last_child() {
            note.set_visible(builtin.contains(&name));
        }
    });
    factory
}
