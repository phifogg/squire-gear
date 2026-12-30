//! The right column as data: the rows of the selected zone's editor (one function per capability, like squire-gtk's
//! editors/), and what a change in one of them does to the page. No WinUI here, so it is built and tested
//! everywhere; controls.rs draws the rows.

use squire_core::battery::Battery;
use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::edit::Edit;
use squire_core::settings::{KeyboardSettings, MouseSettings, Settings};
use squire_ui::pages::keyboard::KeyboardPage;
use squire_ui::pages::keyboard_logic::{self as kb, Keys, GRADIENT_EFFECTS, OFF, OPTION_EFFECTS, PER_KEY};
use squire_ui::pages::mouse::MousePage;
use squire_ui::pages::mouse_logic as mouse;
use squire_ui::pages::pad_logic as pad;
use squire_ui::pages::vib_logic as vib;
use squire_ui::pages::Page;

/// One row: title and note on the left, the control on the right (or below, when it needs the width).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    /// The small line below the title.
    pub note: String,
    pub controls: Vec<Control>,
}

/// What a row shows or lets the user change.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    /// A value, shown only.
    Value(String),
    /// A colour (`#rrggbb`), shown only.
    Swatch(String),
    /// One of several values, each with the change it makes (`None`: listed, not written).
    Choice {
        items: Vec<(String, Option<Change>)>,
        selected: Option<usize>,
        /// Long names: below the title, over the whole width.
        wide: bool,
    },
    /// 0 to 100 %.
    Percent(Field, u8),
    /// A whole number in steps, for the DPI stage.
    Dpi {
        stage: u8,
        value: u32,
        min: u32,
        max: u32,
        step: u32,
    },
    /// A colour to choose; the text names it for Narrator.
    Color(Field, String, &'static str),
    Switch {
        field: Field,
        on: bool,
        enabled: bool,
    },
    Button {
        label: &'static str,
        does: Action,
        enabled: bool,
    },
}

/// What a button in a row does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// A change of the page.
    Change(Box<Change>),
    /// Ask for a name, then save the keys as a preset.
    SavePreset,
    /// Ask, then delete the chosen preset.
    DeletePreset,
}

/// A value a slider, colour button or switch sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    /// An LED zone.
    Led(String),
    /// "Same effect on all zones", switched on from this zone.
    Linked(String),
    /// A DPI stage's colour.
    Stage(u8),
    AngleSnapping,
    /// The keyboard lighting's brightness or (first) colour.
    Light,
    SecondColor,
    /// The background colour, or whether there is one.
    Background,
    /// The colour keys are painted with.
    Brush,
    /// The brightness or colour of a controller's light zone being edited.
    PadLight,
    /// The strength of a controller's vibration motor.
    Vibration(String),
}

/// A lighting value chosen by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightChoice {
    Mode,
    Gradient,
    Thickness,
    Direction,
    Speed,
}

/// One change the user made. Nothing is sent: it becomes a pending edit of the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Percent(Field, u8),
    Color(Field, String),
    Switch(Field, bool),
    LedMode {
        zone: String,
        mode: String,
    },
    Dpi {
        stage: u8,
        dpi: i64,
    },
    ActiveStage(u8),
    StageCount(u8),
    /// A mouse setting with an edit of its own, under the page's key.
    Setting(&'static str, Edit),
    PowerOff(Option<u8>),
    PowerWarning(u8),
    Sleep(Option<u8>),
    Warning(u8),
    Effect(String),
    Light(LightChoice, String),
    /// Every key in the brush colour.
    Fill,
    /// Every key off.
    KeysOff,
    Preset(String),
    /// One key in the brush colour.
    PaintKey(u8),
    /// The controller's light zone the editor shows (not an edit).
    PadZone(String),
    /// An effect, speed or direction of the controller's light zone shown.
    PadEffect(String),
    PadSpeed(String),
    PadDirection(String),
}

fn row(title: impl Into<String>, control: Control) -> Row {
    Row {
        title: title.into(),
        note: String::new(),
        controls: vec![control],
    }
}

fn value(title: impl Into<String>, value: impl Into<String>) -> Row {
    row(title, Control::Value(value.into()))
}

/// A choice row; the names are short enough for the right side.
fn choice(title: &str, items: impl IntoIterator<Item = (String, Change)>, selected: Option<usize>) -> Row {
    let items = items.into_iter().map(|(name, change)| (name, Some(change))).collect();
    row(
        title,
        Control::Choice {
            items,
            selected,
            wide: false,
        },
    )
}

impl Row {
    fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    fn and(mut self, control: Control) -> Self {
        self.controls.push(control);
        self
    }

    fn wide(mut self) -> Self {
        for c in &mut self.controls {
            if let Control::Choice { wide, .. } = c {
                *wide = true;
            }
        }
        self
    }
}

impl From<(String, String, String)> for Row {
    fn from((title, text, note): (String, String, String)) -> Self {
        value(title, text).note(note)
    }
}

fn or_dash(value: Option<String>) -> String {
    value.unwrap_or_else(|| "–".into())
}

fn battery_row(battery: Option<&Battery>) -> Option<Row> {
    let b = battery?;
    let r = value("Battery", format!("{} %", b.percent?));
    Some(if b.charging { r.note("charging") } else { r })
}

// --- mouse -------------------------------------------------------------------------------------------------------

/// The editor of the mouse zone shown; `s` = as read.
pub fn mouse_rows(page: &MousePage, s: &MouseSettings, battery: Option<&Battery>) -> Vec<Row> {
    let p = page.pending.preview(&page.caps, s);
    match page.selected.as_str() {
        zone if page.caps.is_led(zone) => led_rows(page, &p, zone),
        "dpi" => dpi_rows(page, s, &p),
        "sensor" => sensor_rows(page, s, &p),
        "power" => power_rows(page, s, &p, battery),
        _ => vec![value("Not read", "")],
    }
}

fn led_rows(page: &MousePage, p: &MouseSettings, zone: &str) -> Vec<Row> {
    let Some(led) = p.leds.get(zone) else {
        return vec![value("Not read", "")];
    };
    let modes = &page.caps.led_zones.write_modes;
    // only an effect Squire can write can be edited further or copied to the other zones
    let writable = modes.contains(&led.mode);
    let mut rows = vec![row(
        "Same effect on all zones",
        Control::Switch {
            field: Field::Linked(zone.into()),
            on: page.pending.linked && writable,
            enabled: writable,
        },
    )
    .note(if writable {
        "One edit sets logo, scroll wheel and side light"
    } else {
        "Not for an effect Squire cannot write"
    })];
    if !writable {
        rows.push(
            value("On the mouse", mouse::mode_name(&led.mode))
                .note("Squire cannot write this effect; pick one below to replace it"),
        );
    }
    rows.push(choice(
        "Effect",
        modes.iter().map(|m| {
            let change = Change::LedMode {
                zone: zone.into(),
                mode: m.clone(),
            };
            (mouse::mode_name(m).to_owned(), change)
        }),
        modes.iter().position(|m| *m == led.mode),
    ));
    let field = Field::Led(zone.into());
    if writable && led.mode != "off" {
        rows.push(row("Brightness", Control::Percent(field.clone(), led.brightness)));
    }
    if writable && mouse::shows_color(&led.mode) {
        rows.push(row("Color", Control::Color(field, led.color.clone(), "Color")));
    }
    rows
}

fn dpi_rows(page: &MousePage, s: &MouseSettings, p: &MouseSettings) -> Vec<Row> {
    let Some(dpi) = page.caps.dpi.as_ref().filter(|_| !p.dpi.is_empty()) else {
        return vec![value("Not read", "")];
    };
    let count = p.dpi_stage_count.filter(|c| *c > 0).unwrap_or(p.dpi.len() as u8);
    let mut rows = Vec::new();
    for stage in 1..=dpi.stages {
        let i = usize::from(stage - 1);
        let Some(now) = p.dpi.get(i).copied().flatten() else {
            break;
        };
        let title = format!("Stage {stage}");
        let mut notes = Vec::new();
        if p.dpi_stage == Some(stage) {
            notes.push("active".to_owned());
        } else if stage > count {
            notes.push("not on the DPI button".to_owned());
        }
        if mouse::can_edit_dpi(&page.caps, s, stage) {
            let mut edited = row(
                title,
                Control::Dpi {
                    stage,
                    value: now,
                    min: dpi.min,
                    max: dpi.max,
                    step: dpi.step,
                },
            );
            // a model without stage colours has none to pick
            if let Some(color) = p.dpi_colors.get(i).filter(|_| dpi.colors) {
                edited = edited.and(Control::Color(Field::Stage(stage), color.clone(), "Stage color"));
            }
            rows.push(edited.note(notes.join(" · ")));
            continue;
        }
        if let Some(xy) = s.dpi_xy.get(i) {
            notes.push(format!("X {} / Y {}, shown only", xy[0], xy[1]));
        }
        let mut shown = value(title, format!("{now} DPI")).note(notes.join(" · "));
        if let Some(color) = s.dpi_colors.get(i) {
            shown = shown.and(Control::Swatch(color.clone()));
        }
        rows.push(shown);
    }
    rows.push(
        choice(
            "Active stage",
            (1..=dpi.stages).map(|n| (format!("Stage {n}"), Change::ActiveStage(n))),
            p.dpi_stage.and_then(|n| usize::from(n).checked_sub(1)),
        )
        .note("The stage in use now"),
    );
    if !dpi.stage_count {
        return rows; // the model cycles through every stage
    }
    rows.push(
        choice(
            "Stages on the DPI button",
            (1..=dpi.stages).map(|n| (n.to_string(), Change::StageCount(n))),
            usize::from(count).checked_sub(1),
        )
        .note("The button cycles through these"),
    );
    rows
}

fn sensor_rows(page: &MousePage, s: &MouseSettings, p: &MouseSettings) -> Vec<Row> {
    let caps = &page.caps;
    let mut rows = Vec::new();
    if let Some(polling) = &caps.polling {
        if mouse::can_edit_polling(caps, s) {
            let mut rates = polling.write_hz.clone();
            rates.sort_unstable();
            rows.push(
                choice(
                    "Polling rate",
                    rates.iter().map(|hz| {
                        let edit = Edit::Polling { hz: (*hz).into() };
                        (format!("{hz} Hz"), Change::Setting("polling_hz", edit))
                    }),
                    rates.iter().position(|hz| Some(*hz) == p.polling_hz),
                )
                .note("Reports per second"),
            );
        } else {
            rows.push(
                value("Polling rate", or_dash(s.polling_hz.map(|hz| format!("{hz} Hz"))))
                    .note(format!("raw 0x{:02x}", s.polling_raw.unwrap_or(0))),
            );
        }
    }
    if let Some(surface) = &caps.surface {
        if mouse::can_edit_liftoff(caps, s) {
            rows.push(
                choice(
                    "Lift-off distance",
                    surface.liftoff.iter().map(|l| {
                        let edit = Edit::Liftoff { liftoff: l.clone() };
                        (kb::capitalize(l), Change::Setting("liftoff", edit))
                    }),
                    surface.liftoff.iter().position(|l| Some(l) == p.liftoff.as_ref()),
                )
                .note("The surface setting stays as it is"),
            );
        } else {
            rows.push(
                value("Lift-off distance", or_dash(s.liftoff.as_deref().map(kb::capitalize)))
                    .note("Shown only: the surface is not one Squire knows, so it is left alone"),
            );
        }
        if mouse::can_edit_surface(caps, s) {
            let ids = surface.choices();
            rows.push(
                choice(
                    "Surface",
                    ids.iter().map(|id| {
                        let edit = Edit::Surface { id: (*id).into() };
                        (surface.name(Some(*id)), Change::Setting("surface_id", edit))
                    }),
                    ids.iter().position(|id| Some(*id) == p.surface_id),
                )
                .note("Mouse pad preset; the lift-off stays as it is")
                .wide(),
            );
        } else {
            rows.push(
                value("Surface", surface.name(s.surface_id))
                    .note("Not a preset Squire knows (a calibration?), so it is left alone"),
            );
        }
    }
    if let Some(sensor) = &caps.sensor {
        if let Some(on) = p.angle_snapping {
            rows.push(
                row(
                    "Angle snapping",
                    Control::Switch {
                        field: Field::AngleSnapping,
                        on,
                        enabled: true,
                    },
                )
                .note("Straightens nearly horizontal and vertical movements"),
            );
        }
        if let Some(now) = p.angle_tuning {
            let mut items: Vec<(String, Option<Change>)> = sensor
                .tuning_degrees
                .iter()
                .map(|d| {
                    let edit = Edit::AngleTuning { degrees: (*d).into() };
                    (format!("{d}°"), Some(Change::Setting("angle_tuning", edit)))
                })
                .collect();
            let mut selected = sensor.tuning_degrees.iter().position(|d| *d == now);
            if selected.is_none() {
                selected = Some(items.len());
                items.push((format!("{now}°"), None)); // shown, not offered as a write
            }
            let control = Control::Choice {
                items,
                selected,
                wide: false,
            };
            rows.push(row("Angle tuning", control).note("Rotates the sensor's axes, in steps of 5°"));
        }
    }
    rows.push(value(
        "Button response",
        match (s.debounce_ms, s.debounce_index) {
            (Some(ms), _) => format!("{ms} ms"),
            (None, Some(i)) => format!("index {i}"),
            _ => "–".into(),
        },
    ));
    rows
}

fn power_rows(page: &MousePage, s: &MouseSettings, p: &MouseSettings, battery: Option<&Battery>) -> Vec<Row> {
    let mut rows: Vec<Row> = battery_row(battery).into_iter().collect();
    let Some(power) = page
        .caps
        .power
        .as_ref()
        .filter(|_| mouse::can_edit_power(&page.caps, s))
    else {
        rows.push(value("Turn off after", kb::minutes_text(s.power_off_minutes)));
        rows.push(
            value("Low-battery warning", or_dash(s.low_warning.map(|w| format!("{w} %"))))
                .note("Not one Squire can write back (10–50 %), so power is shown only"),
        );
        return rows;
    };
    rows.push(choice(
        "Turn off after",
        power
            .power_off_minutes
            .iter()
            .map(|m| (kb::minutes_text(*m), Change::PowerOff(*m))),
        power.power_off_minutes.iter().position(|m| *m == p.power_off_minutes),
    ));
    rows.push(
        choice(
            "Low-battery warning",
            power
                .warning_levels
                .iter()
                .map(|w| (format!("{w} %"), Change::PowerWarning(*w))),
            power.warning_levels.iter().position(|w| Some(*w) == p.low_warning),
        )
        .note("Squire's notification uses this level"),
    );
    rows
}

// --- keyboard ----------------------------------------------------------------------------------------------------

/// The text below the heading of keyboard card `zone`.
pub fn keyboard_note(page: &KeyboardPage) -> String {
    match page.selected.as_str() {
        "kb_light" if page.per_key_mode() => kb::PER_KEY_NOTE.into(),
        "kb_light" => kb::lighting_note(page.known.is_some()),
        "kb_power" => "Battery".into(),
        pad::CARD => "One zone, or all of them at once".into(),
        vib::CARD => "Strength of each motor".into(),
        _ => "Shown only".into(),
    }
}

/// The editor of the keyboard card shown; `k` = as read, `drawn`: its keys can be clicked in a drawing.
pub fn keyboard_rows(page: &KeyboardPage, k: &KeyboardSettings, battery: Option<&Battery>, drawn: bool) -> Vec<Row> {
    match page.selected.as_str() {
        "kb_light" => lighting_rows(page, k, drawn),
        "kb_power" => keyboard_power_rows(page, k, battery),
        pad::CARD => pad_rows(page, k),
        vib::CARD => vibration_rows(page, k),
        other => kb::read_only_rows(k, other).into_iter().map(Row::from).collect(),
    }
}

/// A controller's lights: the zone, its effect, and brightness, colour, speed and direction where the effect has
/// them.
fn pad_rows(page: &KeyboardPage, k: &KeyboardSettings) -> Vec<Row> {
    let Some(l) = page.caps.pad_lighting() else {
        return Vec::new();
    };
    let zone = page.light_zone.as_str();
    let zones = l.zones();
    let mut rows = vec![choice(
        "Zone",
        zones
            .iter()
            .map(|z| (pad::zone_name(z), Change::PadZone((*z).to_owned()))),
        zones.iter().position(|z| *z == zone),
    )
    .note(pad::zone_note(l, k, zone))];
    let Some(v) = page.light(k, zone) else {
        rows.push(value("Not read", ""));
        return rows;
    };
    let effects = pad::effect_choices(l, zone, Some(&v.effect));
    let writable = pad::writable(l, zone, &v.effect);
    let effect_row = choice(
        "Effect",
        effects
            .iter()
            .map(|e| (pad::effect_name(e), Change::PadEffect(e.clone()))),
        effects.iter().position(|e| *e == v.effect),
    );
    rows.push(if writable {
        effect_row
    } else {
        effect_row.note("Squire cannot write this effect: pick another one")
    });
    if !writable || v.effect == "off" {
        return rows;
    }
    let effect = pad::effect(l, &v.effect);
    let has = |f: fn(&squire_core::capabilities::pad_lighting::PadEffect) -> bool| effect.as_ref().is_some_and(f);
    rows.push(row("Brightness", Control::Percent(Field::PadLight, v.brightness)));
    if has(|e| e.color) {
        rows.push(row("Color", Control::Color(Field::PadLight, v.color.clone(), "Color")));
    }
    if has(|e| e.speed) {
        let speeds = l.speeds();
        rows.push(choice(
            "Speed",
            speeds
                .iter()
                .map(|s| (pad::choice_name(s), Change::PadSpeed((*s).to_owned()))),
            speeds.iter().position(|s| *s == v.speed),
        ));
    }
    if has(|e| e.direction) {
        let directions = l.directions();
        rows.push(choice(
            "Direction",
            directions
                .iter()
                .map(|d| (pad::choice_name(d), Change::PadDirection((*d).to_owned()))),
            directions.iter().position(|d| *d == v.direction),
        ));
    }
    rows
}

/// A controller's vibration: a slider per motor, left before right, top before bottom ("Top left", ...).
fn vibration_rows(page: &KeyboardPage, k: &KeyboardSettings) -> Vec<Row> {
    let Some(v) = page.caps.pad_vibration() else {
        return Vec::new();
    };
    vib::motors(v)
        .into_iter()
        .map(|motor| match page.vibration(k, motor) {
            Some(level) => row(
                vib::motor_name(motor),
                Control::Percent(Field::Vibration(motor.to_owned()), level),
            ),
            None => value(vib::motor_name(motor), "not read"),
        })
        .collect()
}

fn keyboard_power_rows(page: &KeyboardPage, k: &KeyboardSettings, battery: Option<&Battery>) -> Vec<Row> {
    let (p, _) = page.preview(k);
    let mut rows: Vec<Row> = battery_row(battery).into_iter().collect();
    rows.push(if page.caps.can_edit_sleep(k) {
        let minutes = page.caps.sleep_minutes();
        choice(
            "Sleep after",
            minutes.iter().map(|m| (kb::minutes_text(*m), Change::Sleep(*m))),
            minutes.iter().position(|m| *m == p.sleep_minutes),
        )
    } else {
        value("Sleep after", kb::minutes_text(k.sleep_minutes))
            .note("Not a value Squire can write back, so it is shown only")
    });
    let level = |w: Option<u8>| kb::capitalize(&kb::warning_text(w));
    rows.push(if page.caps.can_edit_warning(k) {
        let levels = page.caps.warning_choices();
        choice(
            "Low-battery warning",
            levels.iter().map(|w| (level(Some(*w)), Change::Warning(*w))),
            levels.iter().position(|w| Some(*w) == p.low_warning),
        )
        .note("Squire's notification uses this level")
    } else {
        value("Low-battery warning", level(k.low_warning))
            .note("Not a level Squire can write back (10–50 % or never), so it is shown only")
    });
    rows
}

fn lighting_rows(page: &KeyboardPage, k: &KeyboardSettings, drawn: bool) -> Vec<Row> {
    let caps = &page.caps;
    let pending = page.pending.light.is_some();
    let light = page
        .pending
        .light
        .clone()
        .or_else(|| kb::light_start(caps, k, page.known.as_ref()));
    let (Some(light), Some(lighting)) = (light, caps.lighting()) else {
        return vec![value("Effect", kb::effect_name(k.light_mode.as_deref()))];
    };
    let writable = caps.writes(k.light_mode.as_deref());
    let mut rows = Vec::new();
    if !writable {
        rows.push(
            value("On the keyboard", kb::effect_name(k.light_mode.as_deref()))
                .note("Squire cannot write this effect yet; pick one below to replace it"),
        );
    }
    let per_key = page.per_key_mode();
    let editing = pending || writable;
    let now = if per_key {
        Some(PER_KEY)
    } else {
        editing.then_some(light.effect.as_str())
    };
    let effects = caps.effect_choices();
    rows.push(choice(
        "Effect",
        effects
            .iter()
            .map(|e| (kb::effect_name(Some(e)), Change::Effect(e.clone()))),
        effects.iter().position(|e| Some(e.as_str()) == now),
    ));
    if per_key {
        per_key_rows(page, k, drawn, &mut rows);
        return rows;
    }
    if !editing {
        return rows;
    }
    if light.effect == OFF {
        rows.push(value("Off", "Black at 4 %").note("How Armoury Crate turns the keyboard lighting off"));
        return rows;
    }

    let unread = if page.known.is_some() || pending {
        ""
    } else {
        "Not readable from the keyboard"
    };
    let effect = light.effect.as_str();
    rows.push(row("Brightness", Control::Percent(Field::Light, light.brightness)).note(unread));
    let named = |title: &str, which: LightChoice, values: Vec<&str>, now: &str| {
        let selected = values.iter().position(|v| *v == now);
        let items = values.iter().map(|v| {
            let name = match which {
                LightChoice::Gradient => kb::gradient_name(v).to_owned(),
                LightChoice::Direction => kb::direction_name(v).to_owned(),
                _ => kb::choice_name(v),
            };
            (name, Change::Light(which, (*v).to_owned()))
        });
        choice(title, items, selected)
    };
    let color = |title: &'static str, field: Field, hex: Option<&String>, default: &str| {
        let hex = hex.cloned().unwrap_or_else(|| default.into());
        row(title, Control::Color(field, hex, title))
    };
    let mode = light.mode.as_deref();
    let options = OPTION_EFFECTS.contains(&effect);
    let two = options && !matches!(mode, None | Some("single"));
    if options {
        let now = mode.unwrap_or("single");
        rows.push(named("Colors", LightChoice::Mode, lighting.colour_modes(), now));
    }
    if !kb::COLOURLESS.contains(&effect) {
        let title = if two { "First color" } else { "Color" };
        rows.push(color(title, Field::Light, light.color.as_ref(), "#ffffff").note(unread));
    }
    if two {
        let second = color(
            "Second color",
            Field::SecondColor,
            light.color2.as_ref(),
            kb::SECOND_COLOUR,
        );
        rows.push(if mode == Some("random") {
            second.note("Random mode uses both colors too")
        } else {
            second
        });
    }
    if options {
        let switch = Control::Switch {
            field: Field::Background,
            on: light.background.is_some(),
            enabled: true,
        };
        rows.push(row("Background", switch).note("Lights the keys that are not animated"));
        if let Some(hex) = &light.background {
            rows.push(color("Background color", Field::Background, Some(hex), hex));
        }
    }
    if GRADIENT_EFFECTS.contains(&effect) {
        let now = light.gradient.as_deref().unwrap_or("spectrum");
        let mut gradients = lighting.gradients();
        if !gradients.contains(&now) {
            gradients.push(now); // a custom gradient set with the CLI
        }
        rows.push(named("Colors", LightChoice::Gradient, gradients, now).note("Gradients from Armoury Crate"));
        let now = light.thickness.as_deref().unwrap_or("strong");
        rows.push(named("Thickness", LightChoice::Thickness, lighting.thickness(), now));
    } else if effect == "quicksand" {
        let now = mode.unwrap_or("scale");
        rows.push(
            named("Colors", LightChoice::Mode, lighting.quicksand_modes(), now)
                .note("The six-color scale Armoury Crate uses by default"),
        );
    }
    let directions = lighting.directions(effect);
    if directions.len() > 1 {
        let now = light.direction.as_deref().unwrap_or(directions[0]);
        rows.push(named("Direction", LightChoice::Direction, directions, now));
    }
    let speeds = lighting.speeds(effect);
    if speeds.len() > 1 {
        let now = light.speed.as_deref().unwrap_or_default();
        rows.push(named("Speed", LightChoice::Speed, speeds, now));
    }
    rows
}

fn per_key_rows(page: &KeyboardPage, k: &KeyboardSettings, drawn: bool, rows: &mut Vec<Row>) {
    if page.keys_active.is_some() && page.pending.keys.is_none() {
        rows.push(
            value("On the keyboard", "Per-key colors")
                .note("Sent from this window; Squire cannot tell whether the keyboard still shows them"),
        );
    }
    let brush = Control::Color(Field::Brush, page.brush.clone(), "Brush color");
    rows.push(row("Brush color", brush).note(if drawn {
        "Click or drag over keys in the drawing to paint them"
    } else {
        "No drawing of this keyboard yet: Fill, Off and presets set the keys"
    }));
    let button = |label, does| Control::Button {
        label,
        does,
        enabled: true,
    };
    rows.push(
        row("All keys", button("Fill", Action::Change(Box::new(Change::Fill))))
            .and(button("Off", Action::Change(Box::new(Change::KeysOff))))
            .note("The brush color on every key, or all off"),
    );
    let (presets, builtin) = squire_ui::core::key_presets(page.caps.id(), k.iso);
    let mut items = vec![("–".to_owned(), None)];
    items.extend(presets.iter().map(|(name, _)| {
        let shown = if builtin.contains(name) {
            format!("{name} (Squire default)")
        } else {
            name.clone()
        };
        (shown, Some(Change::Preset(name.clone())))
    }));
    let chosen = page
        .preset
        .as_ref()
        .and_then(|p| presets.iter().position(|(n, _)| n == p));
    let control = Control::Choice {
        items,
        selected: Some(chosen.map_or(0, |i| i + 1)),
        wide: true,
    };
    rows.push(row("Preset", control).note("Squire's defaults, or your own saved on this computer"));
    let own = chosen.is_some_and(|i| !builtin.contains(&presets[i].0));
    rows.push(
        row("Manage presets", button("Save as…", Action::SavePreset)).and(Control::Button {
            label: "Delete",
            does: Action::DeletePreset,
            enabled: own,
        }),
    );
}

// --- changes -----------------------------------------------------------------------------------------------------

/// Make `change` a pending edit of the page (`s` = as read). Nothing is sent.
pub fn change(page: &mut Page, s: &Settings, change: Change) {
    match (page, s) {
        (Page::Mouse(p), Settings::Mouse(s)) => change_mouse(p, s, change),
        (Page::Keyboard(p), Settings::Keyboard(k)) => change_keyboard(p, k, change),
        _ => {}
    }
}

fn change_mouse(page: &mut MousePage, s: &MouseSettings, change: Change) {
    let caps = &page.caps;
    let pending = &mut page.pending;
    let p = pending.preview(caps, s);
    let dpi = |stage: u8, value: Option<i64>, color: Option<String>| {
        let i = usize::from(stage).checked_sub(1)?;
        let edit = Edit::Dpi {
            stage: stage.into(),
            dpi: value.or_else(|| p.dpi.get(i).copied().flatten().map(i64::from))?,
            color: color.or_else(|| p.dpi_colors.get(i).cloned()),
        };
        Some((format!("dpi_{stage}"), edit))
    };
    // power goes out as a pair: the value chosen and the other one as it will be
    let power = |off: Option<u8>, warning: Option<u8>| Edit::Power {
        off_minutes: off.map(i64::from),
        low_warning: warning.unwrap_or(0).into(),
    };
    let edit = match change {
        Change::Switch(Field::Linked(zone), on) => {
            pending.linked = on;
            if on {
                pending.edit(caps, s, &zone, |_| {}); // copy this zone to the others
            }
            None
        }
        Change::LedMode { zone, mode } => {
            pending.edit(caps, s, &zone, |l| l.mode.clone_from(&mode));
            None
        }
        Change::Percent(Field::Led(zone), percent) => {
            pending.edit(caps, s, &zone, |l| l.brightness = percent);
            None
        }
        Change::Color(Field::Led(zone), color) => {
            pending.edit(caps, s, &zone, |l| l.color.clone_from(&color));
            None
        }
        Change::ActiveStage(stage) => {
            pending.edit_stages(caps, s, Some(stage), None);
            None
        }
        Change::StageCount(count) => {
            pending.edit_stages(caps, s, None, Some(count));
            None
        }
        Change::Dpi { stage, dpi: value } => dpi(stage, Some(value), None),
        Change::Color(Field::Stage(stage), color) => dpi(stage, None, Some(color)),
        Change::Switch(Field::AngleSnapping, on) => Some(("angle_snapping".into(), Edit::AngleSnapping { on })),
        Change::Setting(key, edit) => Some((key.into(), edit)),
        Change::PowerOff(off) => Some(("power".into(), power(off, p.low_warning))),
        Change::PowerWarning(warning) => Some(("power".into(), power(p.power_off_minutes, Some(warning)))),
        _ => None,
    };
    if let Some((key, edit)) = edit {
        pending.edit_other(s, &key, edit);
    }
}

fn change_keyboard(page: &mut KeyboardPage, k: &KeyboardSettings, change: Change) {
    match change {
        Change::PadZone(zone) => page.light_zone = zone,
        Change::PadEffect(effect) => page.edit_pad_light(k, |v| v.effect = effect),
        Change::PadSpeed(speed) => page.edit_pad_light(k, |v| v.speed = speed),
        Change::PadDirection(direction) => page.edit_pad_light(k, |v| v.direction = direction),
        Change::Percent(Field::PadLight, percent) => page.edit_pad_light(k, |v| v.brightness = percent),
        Change::Color(Field::PadLight, color) => page.edit_pad_light(k, |v| v.color = color),
        Change::Percent(Field::Vibration(motor), percent) => page.edit_vibration(k, &motor, percent),
        Change::Sleep(minutes) => page.edit_sleep(k, minutes),
        Change::Warning(percent) => page.edit_warning(k, percent),
        Change::Effect(e) if e == PER_KEY => page.start_per_key(k),
        Change::Effect(effect) => page.choose_effect(k, &effect),
        Change::Percent(Field::Light, percent) => page.edit_light(k, |l| l.brightness = percent),
        Change::Color(Field::Light, color) => page.edit_light(k, |l| l.color = Some(color)),
        Change::Color(Field::SecondColor, color) => page.edit_light(k, |l| l.color2 = Some(color)),
        Change::Color(Field::Background, color) => page.edit_light(k, |l| l.background = Some(color)),
        Change::Switch(Field::Background, on) => {
            // off keeps the colour for the next time it is switched on
            let mut last = page.background.take();
            page.edit_light(k, |l| {
                last = l.background.take().or(last.take());
                l.background = on.then(|| last.clone().unwrap_or_else(|| "#ffffff".into()));
            });
            page.background = last;
        }
        Change::Light(which, name) => page.edit_light(k, |l| *light_slot(l, which) = Some(name)),
        Change::Color(Field::Brush, color) => page.brush = color,
        Change::Fill => {
            let brush = page.brush.clone();
            page.fill(k, &brush);
        }
        Change::KeysOff => page.fill(k, "#000000"),
        Change::Preset(name) => {
            let (presets, _) = squire_ui::core::key_presets(page.caps.id(), k.iso);
            if let Some((_, keys)) = presets.into_iter().find(|(n, _)| *n == name) {
                page.load_preset(k, &name, &keys);
            }
        }
        Change::PaintKey(key) if page.current_keys(k).get(&key) != Some(&page.brush) => {
            let brush = page.brush.clone();
            page.paint(k, &Keys::from([(key, brush)]));
        }
        _ => {}
    }
}

fn light_slot(l: &mut LightingValue, which: LightChoice) -> &mut Option<String> {
    match which {
        LightChoice::Mode => &mut l.mode,
        LightChoice::Gradient => &mut l.gradient,
        LightChoice::Thickness => &mut l.thickness,
        LightChoice::Direction => &mut l.direction,
        LightChoice::Speed => &mut l.speed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use squire_ui::core::{models, read};

    struct Shown {
        page: Page,
        s: Settings,
        battery: Battery,
    }

    impl Shown {
        fn demo(kind: &str, zone: &str) -> Self {
            let model = models().into_iter().find(|m| m.kind == kind).unwrap();
            let r = read(true);
            let mut page = Page::new(&model).unwrap();
            match &mut page {
                Page::Mouse(p) => p.selected = zone.into(),
                Page::Keyboard(p) => p.selected = zone.into(),
            }
            Self {
                page,
                s: r.settings[&model.id].clone(),
                battery: r.batteries[&model.id].clone(),
            }
        }

        fn mouse(&mut self) -> &mut MouseSettings {
            let Settings::Mouse(s) = &mut self.s else { panic!() };
            s
        }

        fn rows(&self) -> Vec<Row> {
            match (&self.page, &self.s) {
                (Page::Mouse(p), Settings::Mouse(s)) => mouse_rows(p, s, Some(&self.battery)),
                (Page::Keyboard(p), Settings::Keyboard(k)) => keyboard_rows(p, k, Some(&self.battery), true),
                _ => panic!(),
            }
        }

        fn row(&self, title: &str) -> Row {
            let rows = self.rows();
            let found = rows.iter().find(|r| r.title == title);
            found
                .unwrap_or_else(|| panic!("no row {title}: {:?}", titles(&rows)))
                .clone()
        }

        fn change(&mut self, c: Change) {
            change(&mut self.page, &self.s, c);
        }

        /// Choose `item` in the choice row `title`, as a click in its list does.
        fn choose(&mut self, title: &str, item: &str) {
            let Control::Choice { items, .. } = self.row(title).controls.remove(0) else {
                panic!("{title} is no choice");
            };
            let found = items.iter().find(|(name, _)| name == item);
            let (_, c) = found.unwrap_or_else(|| panic!("{title}: no {item} in {items:?}"));
            self.change(c.clone().expect("an item with a change"));
        }

        /// The item selected in the choice row `title`.
        fn chosen(&self, title: &str) -> Option<String> {
            match &self.row(title).controls[0] {
                Control::Choice { items, selected, .. } => selected.map(|i| items[i].0.clone()),
                other => panic!("{title}: {other:?}"),
            }
        }

        /// What Apply would send, as Show bytes lists it.
        fn bytes(&self) -> Vec<String> {
            self.page.planned(&self.s)
        }

        fn sends(&self, bytes: &str) -> bool {
            self.bytes()
                .iter()
                .any(|l| l.replace(' ', "").contains(&bytes.replace(' ', "")))
        }
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn nothing_is_pending_until_something_changes() {
        for (kind, zone) in [("mouse", "logo"), ("mouse", "dpi"), ("keyboard", "kb_light")] {
            let shown = Shown::demo(kind, zone);
            assert!(!shown.rows().is_empty());
            assert!(shown.page.work(&shown.s).is_empty() && shown.bytes().is_empty());
        }
    }

    #[test]
    fn an_led_zone() {
        let mut m = Shown::demo("mouse", "logo");
        assert_eq!(titles(&m.rows()), ["Same effect on all zones", "Effect", "Brightness"]);
        m.choose("Effect", "Static");
        m.change(Change::Percent(Field::Led("logo".into()), 100));
        m.change(Change::Color(Field::Led("logo".into()), "#3d8bff".into()));
        assert!(m.sends("51 28 00 00 00 64 3d 8b ff"), "{:?}", m.bytes());
        assert_eq!(m.page.work(&m.s).len(), 1);
        m.change(Change::Switch(Field::Linked("logo".into()), true));
        assert_eq!(m.page.work(&m.s).len(), 3);
        m.choose("Effect", "Off");
        assert_eq!(titles(&m.rows()), ["Same effect on all zones", "Effect"]);
    }

    #[test]
    fn an_led_effect_squire_cannot_write_is_only_replaced() {
        let mut m = Shown::demo("mouse", "logo");
        m.mouse().leds.get_mut("logo").unwrap().mode = "comet".into();
        assert_eq!(
            titles(&m.rows()),
            ["Same effect on all zones", "On the mouse", "Effect"]
        );
        assert_eq!(m.chosen("Effect"), None);
        m.choose("Effect", "Static");
        assert!(titles(&m.rows()).contains(&"Color"));
    }

    #[test]
    fn dpi_stages() {
        let mut m = Shown::demo("mouse", "dpi");
        m.change(Change::Dpi { stage: 3, dpi: 700 });
        assert!(m.sends("51 31 02 00 0d 00"), "{:?}", m.bytes()); // (700 - 50) / 50
                                                                  // the colour goes with the value as it will be
        m.change(Change::Color(Field::Stage(3), "#112233".into()));
        assert!(m.sends("51 31 02 00 0d 00 11 22 33"), "{:?}", m.bytes());
        m.choose("Stages on the DPI button", "2");
        m.choose("Active stage", "Stage 4"); // raises the count again
        assert_eq!(m.chosen("Stages on the DPI button").as_deref(), Some("4"));
        assert_eq!(m.row("Stage 4").note, "active");
    }

    #[test]
    fn a_stage_with_two_values_is_shown_only() {
        let mut m = Shown::demo("mouse", "dpi");
        m.mouse().dpi_xy[1] = [800, 900];
        let r = m.row("Stage 2");
        assert!(matches!(r.controls[..], [Control::Value(_), Control::Swatch(_)]));
        assert!(r.note.contains("X 800 / Y 900"));
        m.mouse().dpi.clear();
        assert_eq!(titles(&m.rows()), ["Not read"]);
    }

    #[test]
    fn sensor_and_power() {
        let mut m = Shown::demo("mouse", "sensor");
        m.choose("Polling rate", "500 Hz");
        m.choose("Lift-off distance", "High");
        m.change(Change::Switch(Field::AngleSnapping, true));
        m.choose("Angle tuning", "-5°");
        for bytes in ["51 31 04 00 02", "51 31 06 00 01", "51 31 0b 00 fb ff"] {
            assert!(m.sends(bytes), "{bytes}: {:?}", m.bytes());
        }
        assert_eq!(m.page.work(&m.s).len(), 4);
        m.choose("Polling rate", "1000 Hz"); // back to what the mouse has
        assert_eq!(m.page.work(&m.s).len(), 3);

        let mut m = Shown::demo("mouse", "power");
        m.choose("Turn off after", "10 min");
        m.choose("Low-battery warning", "30 %");
        assert!(m.sends("51 37 00 00 04 00 1e"), "{:?}", m.bytes());
        assert_eq!(m.page.work(&m.s).len(), 1);
    }

    #[test]
    fn values_squire_cannot_write_back_are_shown_only() {
        let mut m = Shown::demo("mouse", "power");
        m.mouse().low_warning = Some(15);
        assert!(matches!(m.row("Turn off after").controls[..], [Control::Value(_)]));
        let mut m = Shown::demo("mouse", "sensor");
        m.mouse().surface_id = Some(0xee);
        assert!(matches!(m.row("Surface").controls[..], [Control::Value(_)]));
        assert!(matches!(m.row("Lift-off distance").controls[..], [Control::Value(_)]));
        // a tuning angle outside the list is shown, and choosing it writes nothing
        m.mouse().angle_tuning = Some(7);
        let Control::Choice { items, selected, .. } = &m.row("Angle tuning").controls[0] else {
            panic!()
        };
        assert_eq!(items[selected.unwrap()], ("7°".into(), None));
    }

    /// The Raikiri II as #101 read it: every zone static blue at 50 %, sleep 3 min, warning 20 %.
    fn controller() -> Shown {
        let id = "raikiri-ii";
        let model = models().into_iter().find(|m| m.id == id).unwrap();
        let sessions = squire_ui::core::sessions();
        let device = sessions.registry().by_id(id).unwrap();
        let caps = sessions.allowlist().capabilities(id).unwrap();
        let mut s = Settings::new(device.kind(), device.name(), "dongle");
        let mut battery = squire_core::hex::parse("12 04 00 00 5e 02 14 19 10 00 00").unwrap();
        battery.resize(63, 0);
        caps.parse(&mut s, "battery", &battery);
        for (read, zone) in [("lighting_left", 1u8), ("lighting_right", 2), ("lighting_logo", 3)] {
            let mut reply = vec![0x12, 0x03, zone, 0x00, 0x00, 50, 0, 0, 0xff, 0, 0, 0x2d];
            reply.resize(63, 0);
            caps.parse(&mut s, read, &reply);
        }
        if let Settings::Keyboard(k) = &mut s {
            k.status = "ok".into();
            k.raw.insert("battery".into(), squire_core::hex::format(&battery));
        }
        let mut page = Page::new(&model).unwrap();
        page.loaded(&s, false);
        let battery = read(true).batteries.into_values().next().unwrap();
        Shown { page, s, battery }
    }

    /// A controller's lights: all zones first (they are alike), a zone's effect brings its rows, rainbow only for
    /// all zones; Apply writes each zone edited and saves with 52 01.
    #[test]
    fn controller_lights() {
        let mut c = controller();
        assert_eq!(titles(&c.rows()), ["Zone", "Effect", "Brightness", "Color"]);
        assert_eq!(c.chosen("Zone").as_deref(), Some("All zones"));
        c.choose("Zone", "Logo");
        c.choose("Effect", "Breathing");
        c.change(Change::Color(Field::PadLight, "#ff0000".into()));
        assert!(c.sends("51 04 03 00 01 32 ff 00 00 00 00 2d"), "{:?}", c.bytes());
        assert!(c.sends("52 01"), "saved: {:?}", c.bytes());
        let Control::Choice { items, .. } = c.row("Effect").controls.remove(0) else {
            panic!()
        };
        assert!(
            items.iter().all(|(name, _)| name != "Rainbow"),
            "rainbow only for all zones"
        );
        c.choose("Zone", "All zones");
        c.choose("Effect", "Rainbow");
        assert_eq!(
            titles(&c.rows()),
            ["Zone", "Effect", "Brightness", "Speed", "Direction"]
        );
        c.choose("Direction", "Counter-clockwise");
        c.choose("Speed", "Fast");
        assert!(c.sends("51 04 00 00 03 32 00 00 ff 01 00 14"), "{:?}", c.bytes());
        assert!(!c.sends("51 04 03"), "all zones replace the logo's edit");
        c.choose("Effect", "Off");
        assert_eq!(titles(&c.rows()), ["Zone", "Effect"]);
    }

    /// A controller's vibration: a slider per motor; Apply writes the motors changed, then saves with 52 01.
    #[test]
    fn controller_vibration() {
        let mut c = controller();
        if let Settings::Keyboard(k) = &mut c.s {
            for motor in ["bottom-left", "bottom-right", "top-left", "top-right"] {
                k.vibration.insert(motor.into(), 80);
            }
        }
        if let Page::Keyboard(p) = &mut c.page {
            p.selected = vib::CARD.into();
        }
        assert_eq!(
            titles(&c.rows()),
            ["Top left", "Bottom left", "Top right", "Bottom right"]
        );
        c.change(Change::Percent(Field::Vibration("bottom-left".into()), 20));
        c.change(Change::Percent(Field::Vibration("top-right".into()), 50));
        assert!(
            c.sends("51 03 00 00 14") && c.sends("51 03 03 00 32"),
            "{:?}",
            c.bytes()
        );
        assert!(!c.sends("51 03 01"), "only the motors changed: {:?}", c.bytes());
        assert!(c.sends("52 01"), "saved: {:?}", c.bytes());
    }

    #[test]
    fn keyboard_sleep_and_warning() {
        let mut k = Shown::demo("keyboard", "kb_power");
        k.choose("Sleep after", "10 min");
        k.choose("Low-battery warning", "40 %");
        assert!(
            k.sends("51 38 00 00 04") && k.sends("51 3a 00 00 28"),
            "{:?}",
            k.bytes()
        );
        assert_eq!(k.chosen("Sleep after").as_deref(), Some("10 min"));
    }

    #[test]
    fn keyboard_effects_bring_their_rows() {
        let mut k = Shown::demo("keyboard", "kb_light");
        k.choose("Effect", "Raindrop");
        k.choose("Colors", "Two colors");
        k.change(Change::Color(Field::Light, "#3d8bff".into()));
        k.change(Change::Color(Field::SecondColor, "#ff00ff".into()));
        k.change(Change::Switch(Field::Background, true));
        k.change(Change::Color(Field::Background, "#1bff00".into()));
        assert_eq!(
            titles(&k.rows()),
            [
                "Effect",
                "Brightness",
                "Colors",
                "First color",
                "Second color",
                "Background",
                "Background color",
                "Speed"
            ]
        );
        assert!(k.sends("3d 8b ff ff 00 ff 1b ff 00"), "{:?}", k.bytes());
        // the background colour comes back with its switch
        k.change(Change::Switch(Field::Background, false));
        assert!(!titles(&k.rows()).contains(&"Background color"));
        k.change(Change::Switch(Field::Background, true));
        assert!(k.sends("1b ff 00"), "{:?}", k.bytes());

        k.choose("Effect", "Rainbow");
        assert_eq!(
            titles(&k.rows()),
            ["Effect", "Brightness", "Colors", "Thickness", "Direction", "Speed"]
        );
        k.choose("Effect", "Off");
        assert_eq!(titles(&k.rows()), ["Effect", "Off"]);
    }

    #[test]
    fn per_key_colours_are_painted_and_never_saved() {
        let mut k = Shown::demo("keyboard", "kb_light");
        let ids = match (&k.page, &k.s) {
            (Page::Keyboard(p), Settings::Keyboard(s)) => p.caps.key_ids(s.iso),
            _ => panic!(),
        };
        k.choose("Effect", "Per-key colors");
        k.change(Change::Color(Field::Brush, "#00ff00".into()));
        k.change(Change::PaintKey(ids[0]));
        let green = |k: &Shown| match &k.page {
            Page::Keyboard(p) => p.pending.keys.iter().flatten().filter(|(_, c)| *c == "#00ff00").count(),
            Page::Mouse(_) => panic!(),
        };
        assert_eq!(green(&k), 1);
        k.change(Change::Fill);
        assert_eq!(green(&k), ids.len());
        assert!(k.sends("c0 81") && !k.sends("50 55"), "{:?}", k.bytes());
        k.choose("Preset", "Fixed rainbow (Squire default)");
        assert!(green(&k) < ids.len());
        assert!(matches!(
            k.row("Manage presets").controls[1],
            Control::Button { enabled: false, .. }
        ));
        k.choose("Effect", "Breathing"); // leaves per-key colours
        assert!(!k.sends("c0 81") && k.sends("51 2c 01"), "{:?}", k.bytes());
    }
}
