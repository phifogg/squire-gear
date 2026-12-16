//! The mouse page's logic, no GTK: the zones a model offers, the short values under callouts and chips, the edits
//! pending, what Apply writes and the bytes Show bytes lists. LED zones are editable; DPI, sensor and power show the
//! values read until step 2 of phase 9.

use indexmap::IndexMap;
use squire_core::edit::Edit;
use squire_core::settings::{Led, MouseSettings};

use crate::core;

/// The LED effects by name (the core's mode names).
pub fn mode_name(mode: &str) -> &str {
    match mode {
        "static" => "Static",
        "breathing" => "Breathing",
        "color-cycle" => "Color cycle",
        "rainbow" => "Rainbow",
        "react" => "React",
        "comet" => "Comet",
        "battery" => "Battery",
        "off" => "Off",
        other => other,
    }
}

/// Only one-colour effects have a colour to show; cycle, rainbow and battery pick their own.
pub fn shows_color(mode: &str) -> bool {
    matches!(mode, "static" | "breathing" | "react" | "comet")
}

/// Inspector title of a zone.
pub fn zone_title(zone: &str) -> String {
    match zone {
        "wheel" => "Scroll wheel light".into(),
        "logo" => "Logo light".into(),
        "side" => "Side light".into(),
        "dpi" => "DPI stages (button on the underside)".into(),
        "sensor" => "Sensor".into(),
        "power" => "Power".into(),
        other => format!("{} light", capitalize(other)),
    }
}

/// The kind of setting under the inspector title.
pub fn zone_kind(zone: &str) -> &'static str {
    match zone {
        "dpi" | "sensor" => "Performance",
        "power" => "Battery",
        _ => "Lighting",
    }
}

/// Card / callout title of a zone.
pub fn card_title(zone: &str) -> String {
    match zone {
        "wheel" => "Scroll wheel".into(),
        "dpi" => "DPI".into(),
        other => capitalize(other),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The capabilities' options of one mouse model the page needs.
#[derive(Debug, Clone)]
pub struct MouseCaps {
    /// devices.json id.
    pub id: String,
    /// LED zones, devices.json order.
    pub zones: Vec<String>,
    /// Effects Squire writes.
    pub write_modes: Vec<String>,
    /// Has DPI / sensor / power settings.
    pub dpi: bool,
    /// Polling, sensor or surface.
    pub sensor: bool,
    /// Power-off and warning.
    pub power: bool,
}

impl MouseCaps {
    /// From the core's options for `id`.
    pub fn of(id: &str) -> Self {
        let sessions = core::sessions();
        let options: serde_json::Value =
            serde_json::from_str(&squire_core::api::options_with(sessions, id).unwrap_or_else(|_| "{}".into()))
                .unwrap_or_default();
        let list = |v: &serde_json::Value| -> Vec<String> {
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        };
        let has = |name: &str| !options[name].is_null();
        Self {
            id: id.into(),
            zones: list(&options["led_zones"]["zones"]),
            write_modes: list(&options["led_zones"]["write_modes"]),
            dpi: has("dpi"),
            sensor: has("polling") || has("sensor") || has("surface"),
            power: has("power"),
        }
    }

    /// (zone, card title) in page order: LED zones, DPI, sensor, power.
    pub fn page_zones(&self) -> Vec<(String, String)> {
        let mut zones: Vec<(String, String)> = self.zones.iter().map(|z| (z.clone(), card_title(z))).collect();
        for (on, zone) in [(self.dpi, "dpi"), (self.sensor, "sensor"), (self.power, "power")] {
            if on {
                zones.push((zone.into(), card_title(zone)));
            }
        }
        zones
    }
}

/// Whether a zone read as `actual` shows `wanted`: the mode; for a lit mode the brightness; the colour only for the
/// modes that have one (the write's read-back rule).
pub fn matches(wanted: &Led, actual: Option<&Led>) -> bool {
    let Some(actual) = actual else { return false };
    if actual.mode != wanted.mode {
        return false;
    }
    if wanted.mode == "off" {
        return true;
    }
    actual.brightness == wanted.brightness
        && (!matches!(wanted.mode.as_str(), "static" | "breathing" | "react") || actual.color == wanted.color)
}

/// Short value under a callout or chip.
pub fn zone_summary(caps: &MouseCaps, s: &MouseSettings, zone: &str) -> String {
    if caps.zones.iter().any(|z| z == zone) {
        return match s.leds.get(zone) {
            None => "not read".into(),
            Some(led) if led.mode == "off" => "Off".into(),
            Some(led) => format!("{} · {} %", mode_name(&led.mode), led.brightness),
        };
    }
    match zone {
        "dpi" if !s.dpi.is_empty() => {
            let count = s.dpi_stage_count.unwrap_or(4) as usize;
            let values: Vec<String> = s
                .dpi
                .iter()
                .take(count)
                .map(|d| d.map_or("–".into(), |d| d.to_string()))
                .collect();
            format!("{} DPI", values.join(" / "))
        }
        "sensor" => match s.polling_hz {
            Some(hz) => format!("{hz} Hz · lift-off {}", s.liftoff.as_deref().unwrap_or("–")),
            None => "not read".into(),
        },
        "power" => {
            let off = match s.power_off_minutes {
                None => "never off".to_string(),
                Some(m) => format!("off after {m} min"),
            };
            format!(
                "{off} · warn at {} %",
                s.low_warning.map_or("–".into(), |w| w.to_string())
            )
        }
        _ => "not read".into(),
    }
}

/// The LED edits not sent yet, and "Same effect on all zones".
#[derive(Debug, Clone, Default)]
pub struct Pending {
    /// zone -> the LED as it will be.
    pub leds: IndexMap<String, Led>,
    /// One edit sets every zone.
    pub linked: bool,
}

impl Pending {
    /// An edit to `zone` (or with `linked` to every zone the mouse reported): pending where it differs from the
    /// mouse, dropped where it is back to what the mouse has.
    pub fn edit(&mut self, caps: &MouseCaps, s: &MouseSettings, zone: &str, change: impl Fn(&mut Led)) {
        let Some(read) = s.leds.get(zone) else { return };
        let mut led = self.leds.get(zone).unwrap_or(read).clone();
        change(&mut led);
        let targets: Vec<String> = if self.linked {
            caps.zones.iter().filter(|z| s.leds.contains_key(*z)).cloned().collect()
        } else {
            vec![zone.to_owned()]
        };
        for target in targets {
            let current = &s.leds[&target];
            if matches(&led, Some(current)) && led.mode == current.mode {
                self.leds.shift_remove(&target);
            } else {
                self.leds.insert(target, led.clone());
            }
        }
    }

    /// The settings as they will be after Apply (the drawing, callouts and chips show them).
    pub fn preview(&self, s: &MouseSettings) -> MouseSettings {
        let mut p = s.clone();
        for (zone, led) in &self.leds {
            p.leds.insert(zone.clone(), led.clone());
        }
        p
    }

    /// The zones Apply writes, in the model's zone order.
    pub fn changes(&self, caps: &MouseCaps, s: &MouseSettings) -> Vec<String> {
        caps.zones
            .iter()
            .filter(|z| self.leds.get(*z).is_some_and(|led| !matches(led, s.leds.get(*z))))
            .cloned()
            .collect()
    }
}

/// The edit Apply sends for one zone.
pub fn led_edit(zone: &str, led: &Led) -> Edit {
    Edit::Led {
        zone: zone.into(),
        mode: led.mode.clone(),
        brightness: led.brightness.into(),
        color: led.color.clone(),
    }
}

/// The line above Revert / Apply.
pub fn apply_status(caps: &MouseCaps, s: &MouseSettings, pending: &Pending) -> String {
    let keys = pending.changes(caps, s);
    if keys.is_empty() {
        return "Showing the values read from the mouse. Nothing is sent until you click Apply.".into();
    }
    let names: Vec<String> = keys.iter().map(|k| zone_title(k)).collect();
    format!(
        "Not sent yet: {}. Apply writes it to the mouse, reads it back and saves it.",
        names.join(", ")
    )
}

/// Exactly what Apply sends, for Show bytes: each change's packets in order, then the one save.
pub fn planned_packets(caps: &MouseCaps, s: &MouseSettings, pending: &Pending) -> Vec<String> {
    let mut lines = Vec::new();
    for zone in pending.changes(caps, s) {
        match core::planned(&caps.id, &led_edit(&zone, &pending.leds[&zone]), s) {
            Ok(packets) => lines.extend(packets),
            Err(e) => lines.push(format!("{}: not sent ({e})", zone_title(&zone))),
        }
    }
    if !lines.is_empty() {
        if let Some(save) = core::save_line(&caps.id, &s.connection) {
            lines.push(format!("{save}  (save)"));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keris() -> (MouseCaps, MouseSettings) {
        let caps = MouseCaps::of("keris-ii-origin");
        let reading = core::read(true);
        let s = reading.settings["keris-ii-origin"].mouse().expect("a mouse").clone();
        (caps, s)
    }

    /// The Keris offers its three LED zones, then DPI, sensor and power.
    #[test]
    fn page_zones_follow_the_capabilities() {
        let (caps, _) = keris();
        let zones: Vec<String> = caps.page_zones().into_iter().map(|(z, _)| z).collect();
        assert_eq!(zones, ["logo", "wheel", "side", "dpi", "sensor", "power"]);
    }

    /// An edit back to the read value is dropped; a real one is listed with its packets and one save.
    #[test]
    fn edits_and_planned_bytes() {
        let (caps, s) = keris();
        let mut p = Pending::default();
        let read = s.leds["logo"].clone();
        p.edit(&caps, &s, "logo", |l| l.brightness = 100);
        p.edit(&caps, &s, "logo", |l| l.brightness = read.brightness);
        assert!(p.changes(&caps, &s).is_empty());
        p.edit(&caps, &s, "logo", |l| {
            l.mode = "static".into();
            l.brightness = 100;
            l.color = "#3d8bff".into();
        });
        assert_eq!(p.changes(&caps, &s), ["logo"]);
        let lines = planned_packets(&caps, &s, &p);
        assert_eq!(lines[0], "03 51 28 00 00 00 64 3d 8b ff 00 00 00 …");
        assert_eq!(lines.last().unwrap(), "03 50 03 …  (save)");
    }

    /// "Same effect on all zones" sets every zone the mouse reported.
    #[test]
    fn linked_edit_sets_every_zone() {
        let (caps, s) = keris();
        let mut p = Pending {
            linked: true,
            ..Default::default()
        };
        p.edit(&caps, &s, "logo", |l| {
            l.mode = "static".into();
            l.brightness = 50;
            l.color = "#ff0000".into();
        });
        assert_eq!(p.changes(&caps, &s), ["logo", "wheel", "side"]);
    }
}
