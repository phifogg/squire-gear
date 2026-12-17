//! Editor for the keyboard lighting: effect (with per-key colours and off), brightness, colours, gradient,
//! thickness, direction, speed; each row only where the chosen effect has it. Effects, speeds, gradients and
//! directions come from the model's kb_lighting capability.

use std::rc::Rc;

use adw::prelude::*;
use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::KeyboardSettings;

use crate::pages::keyboard_logic::{self as logic, GRADIENT_EFFECTS, OFF, OPTION_EFFECTS, PER_KEY, SECOND_COLOUR};
use crate::widgets::{self, combo_row, value_row};
use crate::window::Window;

/// Shown while per-key colours are chosen.
const PER_KEY_NOTE: &str = "The keyboard cannot store per-key colors: they are lost when it is switched off, and its \
own profile switching is blocked until then. Save them as a preset in Squire to reuse them.";

/// A lighting field a choice row sets.
#[derive(Clone, Copy)]
enum Field {
    Mode,
    Gradient,
    Thickness,
    Direction,
    Speed,
}

impl Field {
    fn set(self, l: &mut LightingValue, value: String) {
        let slot = match self {
            Self::Mode => &mut l.mode,
            Self::Gradient => &mut l.gradient,
            Self::Thickness => &mut l.thickness,
            Self::Direction => &mut l.direction,
            Self::Speed => &mut l.speed,
        };
        *slot = Some(value);
    }
}

/// A colour field a colour row sets.
#[derive(Clone, Copy)]
enum Colour {
    First,
    Second,
    Background,
}

impl Window {
    /// The lighting group: the effect row, then the rows the chosen effect has (or the per-key editor).
    pub(crate) fn kb_lighting_editor(
        self: &Rc<Self>,
        device: &str,
        prefs: &adw::PreferencesPage,
        k: &KeyboardSettings,
    ) {
        let Some((caps, light, known, in_pending, per_key)) = self.keyboard_page(device).and_then(|page| {
            let light = page
                .pending
                .light
                .clone()
                .or_else(|| logic::light_start(&page.caps, k, page.known.as_ref()))?;
            Some((
                page.caps,
                light,
                page.known.is_some(),
                page.pending.light.is_some(),
                page.per_key_mode(),
            ))
        }) else {
            return;
        };
        let Some(lighting) = caps.lighting() else {
            return;
        };
        let choices = caps.effect_choices();
        let group = adw::PreferencesGroup::builder()
            .title("Lighting")
            .description(format!(
                "The keyboard reports its effect but not its color or brightness. {}",
                if known {
                    "Shown: what Squire last saved to this profile."
                } else {
                    "Squire has not saved a color to this profile, so Apply sends exactly what you set here."
                }
            ))
            .build();
        if !caps.writes(k.light_mode.as_deref()) {
            let row = value_row("On the keyboard", &logic::effect_name(k.light_mode.as_deref()));
            row.set_subtitle("Squire cannot write this effect yet; pick one below to replace it");
            group.add(&row);
        }
        let names: Vec<String> = choices.iter().map(|e| logic::effect_name(Some(e))).collect();
        let editing = in_pending || caps.writes(k.light_mode.as_deref());
        let selected = if per_key {
            choices.iter().position(|c| c == PER_KEY)
        } else if editing {
            choices.iter().position(|c| *c == light.effect)
        } else {
            None
        };
        let effect = combo_row("Effect", "", &names, selected);
        let (this, dev) = (Rc::clone(self), device.to_owned());
        effect.connect_selected_notify(move |row| {
            if let Some(choice) = choices.get(row.selected() as usize) {
                if choice == PER_KEY {
                    this.select_per_key(&dev);
                } else {
                    this.choose_effect(&dev, choice);
                }
            }
        });
        group.add(&effect);
        if per_key {
            group.set_description(Some(PER_KEY_NOTE));
            self.per_key_editor(device, &group, k);
            prefs.add(&group);
            return;
        }
        if editing && light.effect == OFF {
            let row = value_row("Off", "Black at 4 %");
            row.set_subtitle("How Armoury Crate turns the keyboard lighting off");
            group.add(&row);
        } else if editing {
            let unread = if known || in_pending {
                ""
            } else {
                "Not readable from the keyboard"
            };
            let bright = adw::ActionRow::builder().title("Brightness").subtitle(unread).build();
            let scale = widgets::brightness_scale(light.brightness);
            let (this, dev) = (Rc::clone(self), device.to_owned());
            scale.connect_value_changed(move |sc| {
                let value = sc.value().round() as u8;
                this.edit_light(&dev, false, move |l| l.brightness = value);
            });
            bright.add_suffix(&scale);
            group.add(&bright);
            let effect = light.effect.as_str();
            let options = OPTION_EFFECTS.contains(&effect);
            let two = options && !matches!(light.mode.as_deref(), None | Some("single"));
            if options {
                let modes: Vec<String> = lighting.colour_modes().iter().map(|m| (*m).to_owned()).collect();
                self.lighting_choice(
                    device,
                    &group,
                    "Colors",
                    "",
                    &modes,
                    light.mode.as_deref().unwrap_or("single"),
                    Field::Mode,
                    true,
                );
            }
            if !logic::COLOURLESS.contains(&effect) {
                let title = if two { "First color" } else { "Color" };
                group.add(&self.lighting_colour(
                    device,
                    title,
                    light.color.as_deref().unwrap_or("#ffffff"),
                    Colour::First,
                    unread,
                ));
            }
            if two {
                let note = if light.mode.as_deref() == Some("random") {
                    "Random mode uses both colors too"
                } else {
                    ""
                };
                group.add(&self.lighting_colour(
                    device,
                    "Second color",
                    light.color2.as_deref().unwrap_or(SECOND_COLOUR),
                    Colour::Second,
                    note,
                ));
            }
            if options {
                let background = adw::SwitchRow::builder()
                    .title("Background")
                    .subtitle("Lights the keys that are not animated")
                    .active(light.background.is_some())
                    .build();
                let (this, dev) = (Rc::clone(self), device.to_owned());
                background.connect_active_notify(move |row| {
                    let on = row.is_active();
                    let last = this
                        .keyboard_page(&dev)
                        .and_then(|p| p.background.clone())
                        .unwrap_or_else(|| "#ffffff".into());
                    this.edit_light(&dev, true, move |l| l.background = on.then(|| last.clone()));
                });
                group.add(&background);
                if let Some(bg) = &light.background {
                    if let Some(mut page) = self.keyboard_page(device) {
                        page.background = Some(bg.clone());
                    }
                    group.add(&self.lighting_colour(device, "Background color", bg, Colour::Background, ""));
                }
            }
            if GRADIENT_EFFECTS.contains(&effect) {
                let mut gradients: Vec<String> = lighting.gradients().iter().map(|g| (*g).to_owned()).collect();
                let current = light.gradient.clone().unwrap_or_else(|| "spectrum".into());
                if !gradients.contains(&current) {
                    gradients.push(current.clone()); // a custom gradient set with the CLI
                }
                self.lighting_choice(
                    device,
                    &group,
                    "Colors",
                    "Gradients from Armoury Crate",
                    &gradients,
                    &current,
                    Field::Gradient,
                    false,
                );
                let thickness: Vec<String> = lighting.thickness().iter().map(|t| (*t).to_owned()).collect();
                self.lighting_choice(
                    device,
                    &group,
                    "Thickness",
                    "",
                    &thickness,
                    light.thickness.as_deref().unwrap_or("strong"),
                    Field::Thickness,
                    false,
                );
            } else if effect == "quicksand" {
                let modes: Vec<String> = lighting.quicksand_modes().iter().map(|m| (*m).to_owned()).collect();
                self.lighting_choice(
                    device,
                    &group,
                    "Colors",
                    "The six-color scale Armoury Crate uses by default",
                    &modes,
                    light.mode.as_deref().unwrap_or("scale"),
                    Field::Mode,
                    false,
                );
            }
            let directions: Vec<String> = lighting.directions(effect).iter().map(|d| (*d).to_owned()).collect();
            if directions.len() > 1 {
                let current = light.direction.clone().unwrap_or_else(|| directions[0].clone());
                self.lighting_choice(
                    device,
                    &group,
                    "Direction",
                    "",
                    &directions,
                    &current,
                    Field::Direction,
                    false,
                );
            }
            let speeds: Vec<String> = lighting.speeds(effect).iter().map(|s| (*s).to_owned()).collect();
            if speeds.len() > 1 {
                let current = light.speed.clone().unwrap_or_default();
                self.lighting_choice(device, &group, "Speed", "", &speeds, &current, Field::Speed, false);
            }
        }
        prefs.add(&group);
    }

    /// A lighting edit; `rerender`: rows appear or go with it.
    fn edit_light(self: &Rc<Self>, device: &str, rerender: bool, change: impl FnOnce(&mut LightingValue)) {
        self.edit_keyboard(device, rerender, |page, k| {
            let (caps, known) = (page.caps, page.known.clone());
            if let Err(e) = page.pending.edit_light(&caps, k, known.as_ref(), change) {
                eprintln!("squire-gear: lighting not changed: {e}");
            }
        });
    }

    /// An effect chosen in the effect row.
    fn choose_effect(self: &Rc<Self>, device: &str, effect: &str) {
        let effect = effect.to_owned();
        self.edit_keyboard(device, true, move |page, k| {
            let (caps, known) = (page.caps, page.known.clone());
            if page.per_key_mode() {
                // leaving per-key colours: the effect is sent even if it is the one Squire knows
                page.pending.keys = None;
                let _ = page.pending.edit_light(&caps, k, known.as_ref(), |l| l.effect = effect);
                if page.pending.light.is_none() && page.keys_active.is_some() {
                    page.pending.light = logic::light_start(&caps, k, known.as_ref());
                }
                return;
            }
            let _ = page.pending.edit_light(&caps, k, known.as_ref(), |l| l.effect = effect);
        });
    }

    /// "Per-key colors" chosen in the effect row.
    fn select_per_key(self: &Rc<Self>, device: &str) {
        self.edit_keyboard(device, true, |page, k| {
            if !page.per_key_mode() {
                let (caps, active) = (page.caps, page.keys_active.clone());
                page.pending.select_per_key(&caps, k, active.as_ref(), "#000000");
            }
        });
    }

    /// A choice row for one lighting field.
    #[allow(clippy::too_many_arguments)]
    fn lighting_choice(
        self: &Rc<Self>,
        device: &str,
        group: &adw::PreferencesGroup,
        title: &str,
        subtitle: &str,
        values: &[String],
        current: &str,
        field: Field,
        rerender: bool,
    ) {
        let names: Vec<String> = values
            .iter()
            .map(|v| match field {
                Field::Gradient => logic::gradient_name(v).to_owned(),
                Field::Direction => logic::direction_name(v).to_owned(),
                _ => logic::choice_name(v),
            })
            .collect();
        let row = combo_row(
            title,
            subtitle,
            &names,
            Some(values.iter().position(|v| v == current).unwrap_or(0)),
        );
        let (this, dev, values) = (Rc::clone(self), device.to_owned(), values.to_vec());
        row.connect_selected_notify(move |row| {
            if let Some(value) = values.get(row.selected() as usize).cloned() {
                this.edit_light(&dev, rerender, move |l| field.set(l, value));
            }
        });
        group.add(&row);
    }

    /// A colour row for one lighting colour.
    fn lighting_colour(
        self: &Rc<Self>,
        device: &str,
        title: &str,
        color: &str,
        field: Colour,
        subtitle: &str,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).build();
        let button = widgets::color_button(color);
        let (this, dev) = (Rc::clone(self), device.to_owned());
        button.connect_rgba_notify(move |b| {
            let hex = widgets::rgba_hex(&b.rgba());
            if let (Colour::Background, Some(mut page)) = (field, this.keyboard_page(&dev)) {
                page.background = Some(hex.clone());
            }
            this.edit_light(&dev, false, move |l| match field {
                Colour::First => l.color = Some(hex),
                Colour::Second => l.color2 = Some(hex),
                Colour::Background => l.background = Some(hex),
            });
        });
        row.add_suffix(&button);
        row
    }
}
