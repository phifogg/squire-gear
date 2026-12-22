//! The right column's rows while the window is read-only: what the selected zone's editor would show.

use squire_core::battery::Battery;
use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::{KeyboardSettings, MouseSettings};
use squire_ui::pages::keyboard_logic as kb;
use squire_ui::pages::mouse_logic::{self as mouse, MouseCaps};

/// One row: title and note on the left, the value or a colour on the right.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub value: String,
    /// The small line below the title.
    pub note: String,
    /// `#rrggbb`: a colour field after the value.
    pub color: Option<String>,
}

fn row(title: impl Into<String>, value: impl Into<String>) -> Row {
    Row {
        title: title.into(),
        value: value.into(),
        ..Row::default()
    }
}

impl Row {
    fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    fn color(mut self, color: Option<&String>) -> Self {
        self.color = color.cloned();
        self
    }
}

impl From<(String, String, String)> for Row {
    fn from((title, value, note): (String, String, String)) -> Self {
        row(title, value).note(note)
    }
}

fn unknown(value: Option<String>) -> String {
    value.unwrap_or_else(|| "–".into())
}

fn battery_row(battery: Option<&Battery>) -> Option<Row> {
    let b = battery?;
    let r = row("Battery", format!("{} %", b.percent?));
    Some(if b.charging { r.note("charging") } else { r })
}

/// The rows of a mouse zone.
pub fn mouse_zone(caps: &MouseCaps, s: &MouseSettings, zone: &str, battery: Option<&Battery>) -> Vec<Row> {
    if caps.is_led(zone) {
        let Some(led) = s.leds.get(zone) else {
            return vec![row("Not read", "")];
        };
        let mut rows = vec![row("Effect", mouse::mode_name(&led.mode))];
        if led.mode != "off" {
            rows.push(row("Brightness", format!("{} %", led.brightness)));
        }
        if mouse::shows_color(&led.mode) {
            rows.push(row("Color", "").color(Some(&led.color)));
        }
        return rows;
    }
    match zone {
        "dpi" => dpi(s),
        "sensor" => sensor(caps, s),
        "power" => {
            let mut rows: Vec<Row> = battery_row(battery).into_iter().collect();
            rows.push(row("Turn off after", kb::minutes_text(s.power_off_minutes)));
            rows.push(row(
                "Low-battery warning",
                unknown(s.low_warning.map(|w| format!("{w} %"))),
            ));
            rows
        }
        _ => vec![row("Not read", "")],
    }
}

fn dpi(s: &MouseSettings) -> Vec<Row> {
    if s.dpi.is_empty() {
        return vec![row("Not read", "")];
    }
    let count = usize::from(s.dpi_stage_count.filter(|c| *c > 0).unwrap_or(s.dpi.len() as u8));
    let mut rows = Vec::new();
    for (i, value) in s.dpi.iter().enumerate() {
        let mut notes = Vec::new();
        if s.dpi_stage.map(usize::from) == Some(i + 1) {
            notes.push("active".to_owned());
        } else if i >= count {
            notes.push("not on the DPI button".to_owned());
        }
        if let Some(xy) = s.dpi_xy.get(i).filter(|xy| xy[0] != xy[1]) {
            notes.push(format!("X {} / Y {}", xy[0], xy[1]));
        }
        rows.push(
            row(
                format!("Stage {}", i + 1),
                unknown(value.as_ref().map(|v| format!("{v} DPI"))),
            )
            .note(notes.join(" · "))
            .color(s.dpi_colors.get(i)),
        );
    }
    rows.push(row("Stages on the DPI button", count.to_string()).note("The button cycles through these"));
    rows
}

fn sensor(caps: &MouseCaps, s: &MouseSettings) -> Vec<Row> {
    let mut rows = Vec::new();
    if caps.polling.is_some() {
        rows.push(row("Polling rate", unknown(s.polling_hz.map(|hz| format!("{hz} Hz")))).note("Reports per second"));
    }
    if let Some(surface) = &caps.surface {
        rows.push(row(
            "Lift-off distance",
            unknown(s.liftoff.as_deref().map(kb::capitalize)),
        ));
        rows.push(row("Surface", surface.name(s.surface_id)));
    }
    if caps.sensor.is_some() {
        if let Some(on) = s.angle_snapping {
            rows.push(
                row("Angle snapping", if on { "On" } else { "Off" })
                    .note("Straightens nearly horizontal and vertical movements"),
            );
        }
        if let Some(degrees) = s.angle_tuning {
            rows.push(row("Angle tuning", format!("{degrees}°")).note("Rotates the sensor's axes"));
        }
    }
    rows.push(row(
        "Button response",
        match (s.debounce_ms, s.debounce_index) {
            (Some(ms), _) => format!("{ms} ms"),
            (None, Some(i)) => format!("index {i}"),
            _ => "–".into(),
        },
    ));
    rows
}

/// The rows of a keyboard card; `light`: what Squire last saved to the profile, if the keyboard still runs it.
pub fn keyboard_zone(
    k: &KeyboardSettings,
    zone: &str,
    light: Option<&LightingValue>,
    battery: Option<&Battery>,
) -> Vec<Row> {
    match zone {
        "kb_light" => {
            let mut rows = vec![row("Effect", kb::effect_name(k.light_mode.as_deref()))];
            if let Some(l) = light.filter(|l| kb::same_effect(Some(l), k.light_mode.as_deref()) && l.effect != kb::OFF)
            {
                rows.push(row("Brightness", format!("{} %", l.brightness)));
                if !kb::COLOURLESS.contains(&l.effect.as_str()) && l.color.is_some() {
                    rows.push(row("Color", "").color(l.color.as_ref()));
                }
            }
            rows
        }
        "kb_power" => {
            let mut rows: Vec<Row> = battery_row(battery).into_iter().collect();
            rows.push(row("Sleep after", kb::minutes_text(k.sleep_minutes)));
            rows.push(row(
                "Low-battery warning",
                kb::capitalize(&kb::warning_text(k.low_warning)),
            ));
            rows
        }
        other => kb::read_only_rows(k, other).into_iter().map(Row::from).collect(),
    }
}

/// The line below a zone's title.
pub fn keyboard_note(zone: &str, remembered: bool) -> &'static str {
    match (zone, remembered) {
        ("kb_light", true) => {
            "The keyboard reports its effect but not its color or brightness. Shown: what Squire last saved to this \
             profile."
        }
        ("kb_light", false) => "The keyboard reports its effect but not its color or brightness.",
        ("kb_power", _) => "Battery",
        _ => "Shown only",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use squire_core::settings::Settings;
    use squire_ui::core::read;

    fn mouse_demo() -> (MouseCaps, MouseSettings, Battery) {
        let r = read(true);
        let Some(Settings::Mouse(s)) = r.settings.get("keris-ii-origin").cloned() else {
            panic!("the demo has the mouse");
        };
        (
            MouseCaps::of("keris-ii-origin"),
            s,
            r.batteries["keris-ii-origin"].clone(),
        )
    }

    fn texts(rows: &[Row]) -> Vec<(&str, &str)> {
        rows.iter().map(|r| (r.title.as_str(), r.value.as_str())).collect()
    }

    #[test]
    fn mouse_zones_show_what_was_read() {
        let (caps, mut s, battery) = mouse_demo();
        assert_eq!(
            texts(&mouse_zone(&caps, &s, "logo", None)),
            [("Effect", "Color cycle"), ("Brightness", "50 %")]
        );
        let led = s.leds.get_mut("logo").unwrap();
        led.mode = "static".into();
        led.color = "#112233".into();
        assert_eq!(mouse_zone(&caps, &s, "logo", None)[2].color.as_deref(), Some("#112233"));
        s.leds.get_mut("logo").unwrap().mode = "off".into();
        assert_eq!(texts(&mouse_zone(&caps, &s, "logo", None)), [("Effect", "Off")]);
        assert_eq!(
            texts(&mouse_zone(&caps, &s, "power", Some(&battery))),
            [
                ("Battery", "80 %"),
                ("Turn off after", "3 min"),
                ("Low-battery warning", "20 %")
            ]
        );
        assert_eq!(
            texts(&mouse_zone(&caps, &s, "sensor", None))[0],
            ("Polling rate", "1000 Hz")
        );
    }

    #[test]
    fn dpi_rows_name_the_active_and_the_unused_stages() {
        let (caps, mut s, _) = mouse_demo();
        s.dpi_stage = Some(2);
        s.dpi_stage_count = Some(3);
        let rows = mouse_zone(&caps, &s, "dpi", None);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].value, "400 DPI");
        assert_eq!((rows[0].note.as_str(), rows[1].note.as_str()), ("", "active"));
        assert_eq!(rows[3].note, "not on the DPI button");
        assert!(rows[..4].iter().all(|r| r.color.is_some()));
        s.dpi.clear();
        assert_eq!(texts(&mouse_zone(&caps, &s, "dpi", None)), [("Not read", "")]);
    }

    #[test]
    fn keyboard_cards_show_what_was_read() {
        let r = read(true);
        let Some(Settings::Keyboard(k)) = r.settings.get("falchion-rx-lp") else {
            panic!("the demo has the keyboard");
        };
        // no colour or brightness without a remembered lighting: the keyboard cannot report them
        assert_eq!(keyboard_zone(k, "kb_light", None, None).len(), 1);
        assert_eq!(keyboard_zone(k, "kb_layout", None, None)[0].title, "Layout");
        let power = keyboard_zone(k, "kb_power", None, r.batteries.get("falchion-rx-lp"));
        assert_eq!(texts(&power)[..2], [("Battery", "78 %"), ("Sleep after", "3 min")]);
    }
}
