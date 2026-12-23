//! The editors' rows (editors.rs) as WinUI controls. A control shows the page's state and reports what the user did;
//! setting it from the state reports nothing (the crate keeps those two apart).

use windows_reactor::*;

use crate::editors::{Action, Change, Control, Field, Row};
use crate::window::{small, Message, SettingsWindow};

/// Draws the rows of one device's zone.
pub struct Rows<'a> {
    pub cx: &'a ViewContext<SettingsWindow>,
    /// Model id of the device the changes are for.
    pub device: &'a str,
    /// The zone shown: another zone gets controls of its own.
    pub zone: &'a str,
    /// Off while Apply runs.
    pub enabled: bool,
}

impl Rows<'_> {
    /// The rows below each other.
    pub fn group(&self, rows: &[Row]) -> View {
        let lines: Vec<KeyedView> = rows.iter().map(|r| KeyedView::new(self.key(r), self.row(r))).collect();
        StackPanel::new().spacing(3.0).keyed_children(lines).into()
    }

    /// A row keeps its control as long as it offers the same thing.
    fn key(&self, r: &Row) -> String {
        let mut key = format!("{}/{}/{}", self.device, self.zone, r.title);
        for c in &r.controls {
            if let Control::Choice { items, .. } = c {
                for (name, _) in items {
                    key.push('/');
                    key.push_str(name);
                }
            }
        }
        key
    }

    fn row(&self, r: &Row) -> View {
        let wide = matches!(r.controls[..], [Control::Choice { wide: true, .. }]);
        let controls: Vec<View> = r.controls.iter().map(|c| self.control(&r.title, c)).collect();
        if wide {
            let parts = (labels(&r.title, &r.note), StackPanel::new().children(controls));
            return card(StackPanel::new().spacing(8.0).children(parts));
        }
        let right = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children(controls);
        card_row(&r.title, &r.note, right)
    }

    /// Tells the window about a change made with a control.
    fn changed<T: 'static>(&self, change: impl Fn(T) -> Option<Change> + 'static) -> Callback<T> {
        let device = self.device.to_owned();
        self.cx.callback(move |value| match change(value) {
            Some(change) => Message::Edit(device.clone(), change),
            None => Message::Nothing,
        })
    }

    fn control(&self, title: &str, control: &Control) -> View {
        match control {
            Control::Value(text) if text.is_empty() => TextBlock::new().into(),
            Control::Value(text) => TextBlock::new()
                .text(text)
                .text_wrapping(TextWrapping::Wrap)
                .max_width(170.0)
                .into(),
            Control::Swatch(hex) => swatch(hex).automation_name(hex).into(),
            Control::Choice { items, selected, wide } => {
                let changes: Vec<Option<Change>> = items.iter().map(|(_, c)| c.clone()).collect();
                let combo = ComboBox::new()
                    .items_source(items.iter().map(|(name, _)| name.as_str()))
                    .selected_index(*selected)
                    .on_selection_changed(
                        self.changed(move |i: Option<usize>| i.and_then(|i| changes.get(i).cloned().flatten())),
                    )
                    .is_enabled(self.enabled)
                    .automation_name(title);
                if *wide {
                    combo.horizontal_alignment(HorizontalAlignment::Stretch).into()
                } else {
                    combo.min_width(110.0).max_width(180.0).into()
                }
            }
            Control::Percent(field, percent) => {
                let field = field.clone();
                let slider =
                    Slider::new()
                        .minimum(0.0)
                        .maximum(100.0)
                        .step_frequency(1.0)
                        .value(f64::from(*percent))
                        .on_value_changed(self.changed(move |v: f64| {
                            Some(Change::Percent(field.clone(), v.round().clamp(0.0, 100.0) as u8))
                        }))
                        .is_enabled(self.enabled)
                        .automation_name(title)
                        .width(130.0);
                let text = TextBlock::new()
                    .text(format!("{percent} %"))
                    .text_alignment(TextAlignment::Right)
                    .width(44.0)
                    .vertical_alignment(VerticalAlignment::Center);
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((slider, text))
                    .into()
            }
            Control::Dpi {
                stage,
                value,
                min,
                max,
                step,
            } => {
                let (stage, min, max, step) = (*stage, f64::from(*min), f64::from(*max), f64::from(*step));
                NumberBox::new()
                    .minimum(min)
                    .maximum(max)
                    .small_change(step)
                    .value(f64::from(*value))
                    .spin_button_placement_mode(NumberBoxSpinButtonPlacementMode::Compact)
                    .on_value_changed(self.changed(move |v: Option<f64>| {
                        // typed values snap to the mouse's steps
                        let dpi = (v?.clamp(min, max) / step).round() * step;
                        Some(Change::Dpi { stage, dpi: dpi as i64 })
                    }))
                    .is_enabled(self.enabled)
                    .automation_name(format!("{title} DPI"))
                    .width(100.0)
                    .into()
            }
            Control::Color(field, hex, name) => self.color(field, hex, name),
            Control::Switch { field, on, enabled } => {
                let field = field.clone();
                ToggleSwitch::new()
                    .is_on(*on)
                    // the built-in words follow Windows' language, Squire is in English
                    .on_content("On")
                    .off_content("Off")
                    .on_toggled(self.changed(move |on| Some(Change::Switch(field.clone(), on))))
                    .is_enabled(self.enabled && *enabled)
                    .automation_name(title)
                    // WinUI keeps 154 px for a switch, more than this column has
                    .min_width(0.0)
                    .into()
            }
            Control::Button { label, does, enabled } => {
                let message = match does {
                    Action::Change(change) => Message::Edit(self.device.to_owned(), Change::clone(change)),
                    Action::SavePreset => Message::AskPresetName,
                    Action::DeletePreset => Message::AskDeletePreset,
                };
                Button::new()
                    .content(*label)
                    .on_click(self.cx.message(message))
                    .is_enabled(self.enabled && *enabled)
                    .into()
            }
        }
    }

    /// A button in the colour; it opens the colour wheel.
    fn color(&self, field: &Field, hex: &str, name: &str) -> View {
        let field = field.clone();
        let picker = ColorPicker::new()
            .color(parse_color(hex).unwrap_or(Color::rgb(255, 255, 255)))
            .is_alpha_enabled(false)
            .is_color_channel_text_input_visible(false)
            .on_color_changed(self.changed(move |c: Color| {
                let hex = format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
                Some(Change::Color(field.clone(), hex))
            }));
        Button::new()
            .padding(Thickness::xy(6.0, 5.0))
            .content(swatch(hex))
            .is_enabled(self.enabled)
            .automation_name(format!("{name}, {hex}"))
            .flyout_with(Flyout::rich(picker).placement(FlyoutPlacement::Left))
    }
}

/// The box around a row.
pub fn card(content: impl Into<View>) -> View {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(4.0)
        .padding(Thickness::xy(14.0, 8.0))
        .content(content)
        .min_height(48.0)
        .into()
}

/// A row: title and note on the left, `right` on the right.
pub fn card_row(title: &str, note: &str, right: impl Into<View>) -> View {
    card(
        Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(12.0)
            .children((
                labels(title, note).grid_column(0),
                Border::new()
                    .content(right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1),
            )),
    )
}

fn labels(title: &str, note: &str) -> StackPanel {
    let mut text: Vec<View> = vec![TextBlock::new().text(title).text_wrapping(TextWrapping::Wrap).into()];
    if !note.is_empty() {
        text.push(small(note).into());
    }
    StackPanel::new()
        .children(text)
        .vertical_alignment(VerticalAlignment::Center)
}

fn swatch(hex: &str) -> Border {
    Border::new()
        .background(parse_color(hex).unwrap_or(Color::transparent()))
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(4.0)
        .content("")
        .width(32.0)
        .height(20.0)
}

/// `#rrggbb`.
fn parse_color(hex: &str) -> Option<Color> {
    let v = u32::from_str_radix(hex.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
