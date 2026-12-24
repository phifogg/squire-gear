//! The mouse page's logic, no GTK: the zones a model offers, the short values under callouts and chips, the edits
//! pending, what Apply writes in which order and the bytes Show bytes lists. Every choice comes from the model's
//! capabilities (the core's options), so the page works for any mouse in devices.json.
//!
//! Pending edits are keyed like the Python window's: an LED zone name, `dpi_<n>` per DPI stage, `dpi_stage`,
//! `dpi_stage_count`, `power`, `angle_snapping`, `angle_tuning`, `polling_hz`, `surface_id`, `liftoff`; each holds the
//! core's `Edit` it becomes. Surface comes before lift-off: the surface write keeps the lift-off the mouse has, then
//! lift-off keeps the new surface.

use indexmap::IndexMap;
use serde::Deserialize;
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

/// led_zones in the core's options.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LedOptions {
    /// Zone names, devices.json order.
    pub zones: Vec<String>,
    /// Effects Squire writes.
    pub write_modes: Vec<String>,
}

/// dpi in the core's options.
#[derive(Debug, Clone, Deserialize)]
pub struct DpiOptions {
    /// Number of stages.
    pub stages: u8,
    /// Lowest value.
    pub min: u32,
    /// Highest value.
    pub max: u32,
    /// Step.
    pub step: u32,
    /// Whether the model can change how many stages its DPI button cycles through.
    #[serde(default = "yes")]
    pub stage_count: bool,
    /// Whether each stage has a colour (written with the stage).
    #[serde(default = "yes")]
    pub colors: bool,
}

fn yes() -> bool {
    true
}

/// polling in the core's options.
#[derive(Debug, Clone, Deserialize)]
pub struct PollingOptions {
    /// The rates Squire writes, in Hz.
    pub write_hz: Vec<u32>,
    /// Their codes (`12 04 00` `[12]` low 3 bits), same order.
    pub write_codes: Vec<u8>,
}

/// sensor in the core's options.
#[derive(Debug, Clone, Deserialize)]
pub struct SensorOptions {
    /// Angle tuning values Squire writes.
    pub tuning_degrees: Vec<i32>,
}

/// One surface preset.
#[derive(Debug, Clone, Deserialize)]
pub struct SurfacePreset {
    /// Surface id.
    pub id: u8,
    /// Name.
    pub name: String,
    /// Parameters written with it (hex).
    pub params: Option<String>,
}

/// surface in the core's options.
#[derive(Debug, Clone, Deserialize)]
pub struct SurfaceOptions {
    /// The id without a surface.
    pub no_surface: u8,
    /// Its name.
    pub no_surface_name: String,
    /// The presets, devices.json order.
    pub surfaces: Vec<SurfacePreset>,
    /// Lift-off names (low, high).
    pub liftoff: Vec<String>,
}

impl SurfaceOptions {
    /// A known surface id's parameters: `Some(None)` = no surface, `None` = not a preset.
    pub fn params(&self, id: u8) -> Option<Option<String>> {
        if id == self.no_surface {
            return Some(None);
        }
        self.surfaces.iter().find(|s| s.id == id).map(|s| s.params.clone())
    }

    /// A surface for people.
    pub fn name(&self, id: Option<u8>) -> String {
        match id {
            None => "–".into(),
            Some(id) if id == self.no_surface => self.no_surface_name.clone(),
            Some(id) => self
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .map_or_else(|| format!("unknown (0x{id:02x})"), |s| s.name.clone()),
        }
    }

    /// Whether a lift-off write can carry this surface back unchanged: no surface, or a preset with the parameters
    /// read (a surface Squire does not know may be a calibration: never overwritten).
    pub fn keeps(&self, id: Option<u8>, params: Option<&str>) -> bool {
        match id {
            Some(id) if id == self.no_surface => true,
            Some(id) => {
                self.surfaces.iter().any(|s| s.id == id)
                    && params.and_then(squire_core::hex::parse).is_some_and(|p| p.len() == 3)
            }
            None => false,
        }
    }

    /// The choices: no surface first, then the presets by name.
    pub fn choices(&self) -> Vec<u8> {
        let mut presets: Vec<&SurfacePreset> = self.surfaces.iter().collect();
        presets.sort_by(|a, b| a.name.cmp(&b.name));
        std::iter::once(self.no_surface)
            .chain(presets.into_iter().map(|s| s.id))
            .collect()
    }
}

/// power in the core's options.
#[derive(Debug, Clone, Deserialize)]
pub struct PowerOptions {
    /// Power-off choices in minutes; `None` = never.
    pub power_off_minutes: Vec<Option<u8>>,
    /// Warning levels in %.
    pub warning_levels: Vec<u8>,
}

/// The capabilities' options of one mouse model the page needs.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MouseCaps {
    /// devices.json id.
    #[serde(default)]
    pub id: String,
    /// LED zones.
    #[serde(default)]
    pub led_zones: LedOptions,
    /// DPI stages.
    pub dpi: Option<DpiOptions>,
    /// Polling rate.
    pub polling: Option<PollingOptions>,
    /// Angle snapping and tuning.
    pub sensor: Option<SensorOptions>,
    /// Surface and lift-off.
    pub surface: Option<SurfaceOptions>,
    /// Power-off and warning.
    pub power: Option<PowerOptions>,
}

impl MouseCaps {
    /// From the core's options for `id`.
    pub fn of(id: &str) -> Self {
        let json = squire_core::api::options_with(core::sessions(), id).unwrap_or_else(|_| "{}".into());
        let mut caps: Self = serde_json::from_str(&json).unwrap_or_default();
        caps.id = id.into();
        caps
    }

    /// The LED zones, devices.json order.
    pub fn zones(&self) -> &[String] {
        &self.led_zones.zones
    }

    /// Whether `zone` is an LED zone.
    pub fn is_led(&self, zone: &str) -> bool {
        self.led_zones.zones.iter().any(|z| z == zone)
    }

    /// (zone, card title) in page order: LED zones, DPI, sensor (polling, sensor, surface), power.
    pub fn page_zones(&self) -> Vec<(String, String)> {
        let mut zones: Vec<(String, String)> = self.zones().iter().map(|z| (z.clone(), card_title(z))).collect();
        let sensor = self.polling.is_some() || self.sensor.is_some() || self.surface.is_some();
        for (on, zone) in [
            (self.dpi.is_some(), "dpi"),
            (sensor, "sensor"),
            (self.power.is_some(), "power"),
        ] {
            if on {
                zones.push((zone.into(), card_title(zone)));
            }
        }
        zones
    }

    /// The keys besides the LED zones, in Apply's order: the DPI stages, then the other settings.
    fn other_keys(&self) -> Vec<String> {
        let stages = self.dpi.as_ref().map_or(0, |d| d.stages);
        (1..=stages)
            .map(|n| format!("dpi_{n}"))
            .chain(
                [
                    "dpi_stage",
                    "dpi_stage_count",
                    "power",
                    "angle_snapping",
                    "angle_tuning",
                    "polling_hz",
                    "surface_id",
                    "liftoff",
                ]
                .map(String::from),
            )
            .collect()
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
    if caps.is_led(zone) {
        return match s.leds.get(zone) {
            None => "not read".into(),
            Some(led) if led.mode == "off" => "Off".into(),
            Some(led) => format!("{} · {} %", mode_name(&led.mode), led.brightness),
        };
    }
    match zone {
        "dpi" if !s.dpi.is_empty() => {
            let count = s.dpi_stage_count.filter(|c| *c > 0).unwrap_or(4) as usize;
            let values: Vec<String> = s
                .dpi
                .iter()
                .take(count)
                .map(|d| d.map_or("–".into(), |d| d.to_string()))
                .collect();
            format!("{} DPI", values.join(" / "))
        }
        "sensor" => match s.polling_hz {
            Some(hz) if caps.surface.is_some() => format!("{hz} Hz · lift-off {}", s.liftoff.as_deref().unwrap_or("–")),
            Some(hz) => format!("{hz} Hz"),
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

/// The device facts: (title, value, subtitle).
pub fn device_rows(s: &MouseSettings) -> Vec<(String, String, String)> {
    let connection = match s.connection.as_str() {
        "omni" => "Omni receiver",
        "dongle" => "USB receiver",
        _ => "Wired",
    };
    let mut rows = vec![
        ("Connection".to_owned(), connection.to_owned(), String::new()),
        (
            "Profile".into(),
            s.profile.map_or("–".into(), |p| p.to_string()),
            "Squire reads the active profile only".into(),
        ),
        (
            "Firmware".into(),
            s.firmware.clone().unwrap_or("–".into()),
            String::new(),
        ),
    ];
    if let Some(r) = &s.receiver_firmware {
        rows.push(("Receiver firmware".into(), r.clone(), String::new()));
    }
    rows
}

/// The stage (1-based) of a `dpi_<n>` key.
pub fn dpi_stage_of(key: &str) -> Option<u8> {
    key.strip_prefix("dpi_")?.parse().ok().filter(|n| *n > 0)
}

/// The title of a change in the apply bar and the failure dialog.
pub fn change_title(caps: &MouseCaps, key: &str) -> String {
    if caps.is_led(key) {
        return zone_title(key);
    }
    if let Some(n) = dpi_stage_of(key) {
        return format!("DPI stage {n}");
    }
    match key {
        "power" => "Power",
        "angle_snapping" => "Angle snapping",
        "angle_tuning" => "Angle tuning",
        "polling_hz" => "Polling rate",
        "surface_id" => "Surface",
        "liftoff" => "Lift-off distance",
        "dpi_stage" => "Active DPI stage",
        "dpi_stage_count" => "DPI stages",
        other => other,
    }
    .into()
}

/// The value the mouse has for `key`, as the edit that would set it (`None`: not read).
pub fn current(s: &MouseSettings, key: &str) -> Option<Edit> {
    if let Some(stage) = dpi_stage_of(key) {
        let i = usize::from(stage - 1);
        // no colour on a model without stage colours
        return Some(Edit::Dpi {
            stage: stage.into(),
            dpi: s.dpi_xy.get(i)?[0].into(),
            color: s.dpi_colors.get(i).cloned(),
        });
    }
    Some(match key {
        "dpi_stage" => Edit::ActiveStage {
            stage: s.dpi_stage?.into(),
        },
        "dpi_stage_count" => Edit::StageCount {
            count: s.dpi_stage_count?.into(),
        },
        "power" => Edit::Power {
            off_minutes: s.power_off_minutes.map(i64::from),
            low_warning: s.low_warning?.into(),
        },
        "angle_snapping" => Edit::AngleSnapping { on: s.angle_snapping? },
        "angle_tuning" => Edit::AngleTuning {
            degrees: s.angle_tuning?.into(),
        },
        "polling_hz" => Edit::Polling {
            hz: s.polling_hz?.into(),
        },
        "surface_id" => Edit::Surface {
            id: s.surface_id?.into(),
        },
        "liftoff" => Edit::Liftoff {
            liftoff: s.liftoff.clone()?,
        },
        _ => return None,
    })
}

/// `s` with `edit` made (an LED edit, or one of the other settings): the preview, and a write taken over.
pub fn apply(caps: &MouseCaps, s: &mut MouseSettings, edit: &Edit) {
    let byte = |v: i64| u8::try_from(v).ok();
    match edit {
        Edit::Led {
            zone,
            mode,
            brightness,
            color,
        } => {
            s.leds.insert(
                zone.clone(),
                Led {
                    mode: mode.clone(),
                    brightness: byte(*brightness).unwrap_or(0),
                    color: color.clone(),
                },
            );
        }
        Edit::Dpi { stage, dpi, color } => {
            let i = usize::try_from(stage - 1).unwrap_or(0);
            let value = u32::try_from(*dpi).unwrap_or(0);
            if i < s.dpi_xy.len() {
                if i < s.dpi.len() {
                    s.dpi[i] = Some(value);
                }
                s.dpi_xy[i] = [value, value];
                if let (Some(c), true) = (color, i < s.dpi_colors.len()) {
                    s.dpi_colors[i] = c.clone();
                }
            }
        }
        Edit::ActiveStage { stage } => s.dpi_stage = byte(*stage),
        Edit::StageCount { count } => s.dpi_stage_count = byte(*count),
        Edit::Power {
            off_minutes,
            low_warning,
        } => {
            s.power_off_minutes = off_minutes.and_then(byte);
            s.low_warning = byte(*low_warning);
        }
        Edit::AngleSnapping { on } => s.angle_snapping = Some(*on),
        Edit::AngleTuning { degrees } => s.angle_tuning = i32::try_from(*degrees).ok(),
        Edit::Polling { hz } => {
            let hz = u32::try_from(*hz).unwrap_or(0);
            s.polling_hz = Some(hz);
            let code = caps.polling.as_ref().and_then(|p| {
                let i = p.write_hz.iter().position(|h| *h == hz)?;
                p.write_codes.get(i).copied()
            });
            if let (Some(raw), Some(code)) = (s.polling_raw, code) {
                s.polling_raw = Some((raw & 0xF8) | code);
            }
        }
        Edit::Surface { id } => {
            s.surface_id = byte(*id);
            if let (Some(surface), Some(id)) = (&caps.surface, byte(*id)) {
                s.surface_params = surface.params(id).flatten();
            }
        }
        Edit::Liftoff { liftoff } => s.liftoff = Some(liftoff.clone()),
        _ => {}
    }
}

/// A DPI stage Squire can write: one with X = Y (the write sets both alike) whose colour was read, on a model with
/// stage colours.
pub fn can_edit_dpi(caps: &MouseCaps, s: &MouseSettings, stage: u8) -> bool {
    let i = usize::from(stage.saturating_sub(1));
    let colors = caps.dpi.as_ref().is_none_or(|d| d.colors);
    (!colors || i < s.dpi_colors.len()) && s.dpi_xy.get(i).is_some_and(|xy| xy[0] == xy[1])
}

/// Power only when both values read are ones Squire can write back.
pub fn can_edit_power(caps: &MouseCaps, s: &MouseSettings) -> bool {
    caps.power.as_ref().is_some_and(|p| {
        s.low_warning.is_some_and(|w| p.warning_levels.contains(&w))
            && p.power_off_minutes.contains(&s.power_off_minutes)
    })
}

/// Polling only when the rate read is one Squire writes.
pub fn can_edit_polling(caps: &MouseCaps, s: &MouseSettings) -> bool {
    caps.polling
        .as_ref()
        .is_some_and(|p| s.polling_hz.is_some_and(|hz| p.write_hz.contains(&hz)))
}

fn liftoff_known(surface: &SurfaceOptions, s: &MouseSettings) -> bool {
    s.liftoff.as_ref().is_some_and(|l| surface.liftoff.contains(l))
}

/// Lift-off only with a surface Squire knows (or none): an unknown one could be a calibration.
pub fn can_edit_liftoff(caps: &MouseCaps, s: &MouseSettings) -> bool {
    caps.surface
        .as_ref()
        .is_some_and(|surface| surface.keeps(s.surface_id, s.surface_params.as_deref()) && liftoff_known(surface, s))
}

/// Surface only to replace one Squire knows (or none), and with a lift-off it can write back.
pub fn can_edit_surface(caps: &MouseCaps, s: &MouseSettings) -> bool {
    caps.surface
        .as_ref()
        .is_some_and(|surface| s.surface_id.is_some_and(|id| surface.params(id).is_some()) && liftoff_known(surface, s))
}

/// The edits not sent yet, and "Same effect on all zones".
#[derive(Debug, Clone, Default)]
pub struct Pending {
    /// zone -> the LED as it will be.
    pub leds: IndexMap<String, Led>,
    /// Every other setting: key -> its edit.
    pub other: IndexMap<String, Edit>,
    /// One LED edit sets every zone.
    pub linked: bool,
}

impl Pending {
    /// An edit to LED `zone` (or with `linked` to every zone the mouse reported): pending where it differs from the
    /// mouse, dropped where it is back to what the mouse has.
    pub fn edit(&mut self, caps: &MouseCaps, s: &MouseSettings, zone: &str, change: impl Fn(&mut Led)) {
        let Some(read) = s.leds.get(zone) else { return };
        let mut led = self.leds.get(zone).unwrap_or(read).clone();
        change(&mut led);
        let targets: Vec<String> = if self.linked {
            caps.zones()
                .iter()
                .filter(|z| s.leds.contains_key(*z))
                .cloned()
                .collect()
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

    /// A DPI, sensor or power edit: kept pending, or dropped when it is back to what the mouse has.
    pub fn edit_other(&mut self, s: &MouseSettings, key: &str, edit: Edit) {
        if current(s, key).as_ref() == Some(&edit) {
            self.other.shift_remove(key);
        } else {
            self.other.insert(key.into(), edit);
        }
    }

    /// The active stage or the stage count. They stay consistent: a stage beyond the count raises the count, a
    /// count below the active stage lowers the active stage.
    pub fn edit_stages(&mut self, caps: &MouseCaps, s: &MouseSettings, active: Option<u8>, count: Option<u8>) {
        let p = self.preview(caps, s);
        let mut new_active = active.or(p.dpi_stage).unwrap_or(1);
        let mut new_count = count.or(p.dpi_stage_count).unwrap_or(new_active);
        if active.is_some() && new_active > new_count {
            new_count = new_active;
        }
        if count.is_some() && new_active > new_count {
            new_active = new_count;
        }
        self.edit_other(
            s,
            "dpi_stage",
            Edit::ActiveStage {
                stage: new_active.into(),
            },
        );
        self.edit_other(
            s,
            "dpi_stage_count",
            Edit::StageCount {
                count: new_count.into(),
            },
        );
    }

    /// The edit pending for `key`.
    pub fn edit_of(&self, key: &str) -> Option<Edit> {
        if let Some(led) = self.leds.get(key) {
            return Some(led_edit(key, led));
        }
        self.other.get(key).cloned()
    }

    /// The settings as they will be after Apply (the drawing, callouts and chips show them).
    pub fn preview(&self, caps: &MouseCaps, s: &MouseSettings) -> MouseSettings {
        let mut p = s.clone();
        for (zone, led) in &self.leds {
            p.leds.insert(zone.clone(), led.clone());
        }
        for edit in self.other.values() {
            apply(caps, &mut p, edit);
        }
        p
    }

    /// Everything Apply writes, in a fixed order: the changed LED zones, then the DPI stages and the other
    /// settings. The active stage goes after the stage count when it is beyond the count the mouse has, so the
    /// active stage is on the button at every step.
    pub fn changes(&self, caps: &MouseCaps, s: &MouseSettings) -> Vec<String> {
        let mut keys: Vec<String> = caps
            .zones()
            .iter()
            .filter(|z| self.leds.get(*z).is_some_and(|led| !matches(led, s.leds.get(*z))))
            .cloned()
            .collect();
        let mut other = caps.other_keys();
        let beyond = match self.other.get("dpi_stage") {
            Some(Edit::ActiveStage { stage }) => *stage > i64::from(s.dpi_stage_count.unwrap_or(0)),
            _ => false,
        };
        if beyond {
            other.retain(|k| k != "dpi_stage");
            let at = other
                .iter()
                .position(|k| k == "dpi_stage_count")
                .map_or(other.len(), |i| i + 1);
            other.insert(at, "dpi_stage".into());
        }
        keys.extend(
            other
                .into_iter()
                .filter(|k| self.other.get(k).is_some_and(|e| current(s, k).as_ref() != Some(e))),
        );
        keys
    }

    /// The settings as they will be once `keys` are written (Show bytes builds each change on these).
    fn preview_of(&self, caps: &MouseCaps, s: &MouseSettings, keys: &[String]) -> MouseSettings {
        let mut p = s.clone();
        for key in keys {
            if let Some(edit) = self.edit_of(key) {
                apply(caps, &mut p, &edit);
            }
        }
        p
    }
}

/// The edit Apply sends for one LED zone.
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
    let names: Vec<String> = keys.iter().map(|k| change_title(caps, k)).collect();
    format!(
        "Not sent yet: {}. Apply writes it to the mouse, reads it back and saves it.",
        names.join(", ")
    )
}

/// Exactly what Apply sends, for Show bytes: each change's packets in order, each built on the settings as they will
/// be when it is written (surface, lift-off and DPI keep values read right before), then the one save.
pub fn planned_packets(caps: &MouseCaps, s: &MouseSettings, pending: &Pending) -> Vec<String> {
    let keys = pending.changes(caps, s);
    let mut lines = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let Some(edit) = pending.edit_of(key) else { continue };
        let before = pending.preview_of(caps, s, &keys[..i]);
        match core::planned(&caps.id, &edit, &before, &before.connection) {
            Ok(packets) => lines.extend(packets),
            Err(e) => lines.push(format!("{}: not sent ({e})", change_title(caps, key))),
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

    /// The Keris and the demo settings (protocol.json captures): logo colour cycle 50 %, DPI 400 / 800 / 650 / 3200
    /// with colours #ff0000 #c100ff #000000 #31ff00, stage 4 of 4, power off after 3 min, warning 20 %, snapping
    /// off, tuning 0°, 1000 Hz, no surface (ff), lift-off low.
    fn keris() -> (MouseCaps, MouseSettings) {
        let caps = MouseCaps::of("keris-ii-origin");
        let reading = core::read(true);
        let s = reading.settings["keris-ii-origin"].mouse().expect("a mouse").clone();
        (caps, s)
    }

    fn sheath(s: &MouseSettings) -> MouseSettings {
        let mut s = s.clone();
        s.surface_id = Some(0x01);
        s.surface_params = Some("1c 34 16".into());
        s
    }

    fn power(off: Option<i64>, warning: i64) -> Edit {
        Edit::Power {
            off_minutes: off,
            low_warning: warning,
        }
    }

    fn dpi(stage: i64, value: i64, color: &str) -> Edit {
        Edit::Dpi {
            stage,
            dpi: value,
            color: Some(color.into()),
        }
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

    #[test]
    fn power_and_sensor_edits_plan_exact_bytes() {
        let (caps, s) = keris();
        let mut p = Pending::default();
        p.edit_other(&s, "power", power(Some(10), 30));
        p.edit_other(&s, "angle_snapping", Edit::AngleSnapping { on: true });
        p.edit_other(&s, "angle_tuning", Edit::AngleTuning { degrees: -5 });
        p.edit(&caps, &s, "logo", |l| {
            l.mode = "static".into();
            l.brightness = 100;
            l.color = "#3d8bff".into();
        });
        assert_eq!(
            p.changes(&caps, &s),
            ["logo", "power", "angle_snapping", "angle_tuning"]
        );
        assert_eq!(
            planned_packets(&caps, &s, &p),
            [
                "03 51 28 00 00 00 64 3d 8b ff 00 00 00 …",
                "03 51 37 00 00 04 00 1e …",
                "03 51 31 06 00 01 …",
                "03 51 31 0b 00 fb ff …",
                "03 50 03 …  (save)"
            ]
        );
        assert!(apply_status(&caps, &s, &p).contains("Power, Angle snapping, Angle tuning"));
        let preview = p.preview(&caps, &s);
        assert_eq!(
            (
                preview.power_off_minutes,
                preview.low_warning,
                preview.angle_snapping,
                preview.angle_tuning
            ),
            (Some(10), Some(30), Some(true), Some(-5))
        );
        assert_eq!(
            zone_summary(&caps, &preview, "power"),
            "off after 10 min · warn at 30 %"
        );
        assert_eq!(s.power_off_minutes, Some(3)); // the read values stay untouched
    }

    #[test]
    fn other_edit_back_to_the_mouse_value_is_dropped() {
        let (caps, s) = keris();
        let mut p = Pending::default();
        p.edit_other(&s, "angle_snapping", Edit::AngleSnapping { on: true });
        p.edit_other(&s, "angle_snapping", Edit::AngleSnapping { on: false });
        assert!(p.other.is_empty());
        p.edit_other(&s, "power", power(None, 20));
        assert_eq!(planned_packets(&caps, &s, &p)[0], "03 51 37 00 00 ff 00 14 …"); // never
        p.edit_other(&s, "power", power(Some(3), 20));
        assert!(p.other.is_empty());
    }

    #[test]
    fn power_is_editable_only_with_values_squire_can_write_back() {
        let (caps, s) = keris();
        assert!(can_edit_power(&caps, &s));
        let mut odd = s.clone();
        odd.low_warning = Some(15);
        assert!(!can_edit_power(&caps, &odd));
        odd.low_warning = None;
        assert!(!can_edit_power(&caps, &odd));
    }

    #[test]
    fn liftoff_edit_keeps_the_surface() {
        let (caps, s) = keris();
        assert_eq!((s.surface_id, s.liftoff.as_deref()), (Some(0xFF), Some("low")));
        let mut p = Pending::default();
        p.edit_other(&s, "liftoff", Edit::Liftoff { liftoff: "high".into() });
        assert_eq!(
            planned_packets(&caps, &s, &p),
            ["03 51 35 ff 00 ff 01 …", "03 50 03 …  (save)"]
        );
        assert_eq!(
            zone_summary(&caps, &p.preview(&caps, &s), "sensor"),
            "1000 Hz · lift-off high"
        );
        assert!(apply_status(&caps, &s, &p).contains("Lift-off distance"));
        assert_eq!(
            planned_packets(&caps, &sheath(&s), &p)[0],
            "03 51 35 00 00 01 01 00 1c 34 16 …"
        );
        p.edit_other(&s, "liftoff", Edit::Liftoff { liftoff: "low".into() });
        assert!(p.other.is_empty());
    }

    #[test]
    fn liftoff_is_shown_only_for_a_surface_squire_does_not_know() {
        let (caps, s) = keris();
        assert!(can_edit_liftoff(&caps, &s));
        let mut odd = s.clone();
        odd.surface_id = Some(0x02);
        odd.surface_params = Some("1c 34 16".into());
        assert!(!can_edit_liftoff(&caps, &odd));
        odd.surface_id = None;
        assert!(!can_edit_liftoff(&caps, &odd));
    }

    #[test]
    fn polling_and_surface_plan_exact_bytes() {
        let (caps, s) = keris();
        let sheath = sheath(&s);
        let mut p = Pending::default();
        p.edit_other(&sheath, "polling_hz", Edit::Polling { hz: 500 });
        p.edit_other(&sheath, "surface_id", Edit::Surface { id: 0x0B });
        p.edit_other(&sheath, "liftoff", Edit::Liftoff { liftoff: "high".into() });
        assert_eq!(p.changes(&caps, &sheath), ["polling_hz", "surface_id", "liftoff"]);
        // surface first with the lift-off the mouse has, then lift-off with the new surface
        assert_eq!(
            planned_packets(&caps, &sheath, &p),
            [
                "03 51 31 04 00 02 …",
                "03 51 35 00 00 0b 00 00 1a 32 20 …",
                "03 51 35 00 00 0b 01 00 1a 32 20 …",
                "03 50 03 …  (save)"
            ]
        );
        let preview = p.preview(&caps, &sheath);
        assert_eq!(
            (
                preview.polling_hz,
                preview.surface_id,
                preview.surface_params.as_deref()
            ),
            (Some(500), Some(0x0B), Some("1a 32 20"))
        );
        let mut back = Pending::default();
        back.edit_other(&sheath, "surface_id", Edit::Surface { id: 0x01 });
        assert!(back.other.is_empty());
        back.edit_other(&sheath, "surface_id", Edit::Surface { id: 0xFF });
        assert_eq!(planned_packets(&caps, &sheath, &back)[0], "03 51 35 ff 00 ff 00 …");
    }

    #[test]
    fn surface_choices() {
        let (caps, s) = keris();
        let surface = caps.surface.as_ref().expect("the Keris has surfaces");
        let choices = surface.choices();
        assert_eq!(choices[0], 0xFF);
        assert_eq!(choices.len(), surface.surfaces.len() + 1);
        assert!(can_edit_surface(&caps, &s));
        let mut odd = s.clone();
        odd.surface_id = Some(0x02);
        assert!(!can_edit_surface(&caps, &odd));
    }

    #[test]
    fn dpi_edits_plan_exact_bytes() {
        let (caps, s) = keris();
        let mut p = Pending::default();
        p.edit_other(&s, "dpi_3", dpi(3, 700, "#000000"));
        p.edit_other(&s, "dpi_1", dpi(1, 400, "#3d8bff")); // colour only
        p.edit_stages(&caps, &s, Some(3), None);
        assert_eq!(p.changes(&caps, &s), ["dpi_1", "dpi_3", "dpi_stage"]);
        assert_eq!(
            planned_packets(&caps, &s, &p),
            [
                "03 51 31 00 00 07 00 3d 8b ff …",
                "03 51 31 02 00 0d 00 00 00 00 …",
                "03 51 31 09 00 03 …",
                "03 50 03 …  (save)"
            ]
        );
        let preview = p.preview(&caps, &s);
        assert_eq!(preview.dpi, [Some(400), Some(800), Some(700), Some(3200)]);
        assert_eq!(
            (preview.dpi_stage, preview.dpi_colors[0].as_str()),
            (Some(3), "#3d8bff")
        );
        assert_eq!(zone_summary(&caps, &preview, "dpi"), "400 / 800 / 700 / 3200 DPI");
        assert_eq!(s.dpi[2], Some(650)); // the read values stay untouched
        let mut back = Pending::default();
        back.edit_other(&s, "dpi_2", dpi(2, 800, "#c100ff"));
        assert!(back.other.is_empty());
    }

    #[test]
    fn active_stage_and_count_stay_consistent() {
        let (caps, s) = keris();
        // fewer stages than the active one: the active stage follows, and is written first
        let mut p = Pending::default();
        p.edit_stages(&caps, &s, None, Some(2));
        assert_eq!(
            (p.other.get("dpi_stage"), p.other.get("dpi_stage_count")),
            (
                Some(&Edit::ActiveStage { stage: 2 }),
                Some(&Edit::StageCount { count: 2 })
            )
        );
        assert_eq!(
            planned_packets(&caps, &s, &p)[..2],
            ["03 51 31 09 00 02 …", "03 51 31 0a 00 02 …"]
        );
        // from 2 stages, choosing stage 4 raises the count, which is written first
        let mut two = s.clone();
        two.dpi_stage = Some(2);
        two.dpi_stage_count = Some(2);
        let mut p = Pending::default();
        p.edit_stages(&caps, &two, Some(4), None);
        assert_eq!(
            planned_packets(&caps, &two, &p)[..2],
            ["03 51 31 0a 00 04 …", "03 51 31 09 00 04 …"]
        );
        p.edit_stages(&caps, &two, Some(2), Some(2));
        assert!(p.other.is_empty());
    }

    #[test]
    fn stage_with_separate_x_y_is_shown_only() {
        let (caps, s) = keris();
        assert!((1..=4).all(|n| can_edit_dpi(&caps, &s, n)));
        let mut odd = s.clone();
        odd.dpi_xy[1] = [800, 1200];
        assert!(!can_edit_dpi(&caps, &odd, 2));
        let mut uncoloured = s.clone();
        uncoloured.dpi_colors.clear();
        assert!(!can_edit_dpi(&caps, &uncoloured, 1), "a stage colour not read");
    }

    /// A model with one DPI value per stage and no stage colours (Gladius III Wireless): its stages are edited
    /// without a colour, and the write carries none.
    #[test]
    fn stage_without_colour() {
        let caps = MouseCaps::of("gladius-iii-wireless");
        assert!(!caps.dpi.as_ref().unwrap().colors);
        let (_, keris) = keris();
        let mut s = keris.clone();
        s.dpi_colors.clear();
        s.connection = "wired".into(); // its only route
        assert!(can_edit_dpi(&caps, &s, 1));
        assert_eq!(
            current(&s, "dpi_1"),
            Some(Edit::Dpi {
                stage: 1,
                dpi: i64::from(s.dpi_xy[0][0]),
                color: None
            })
        );
        let mut p = Pending::default();
        let edit = Edit::Dpi {
            stage: 1,
            dpi: 1600,
            color: None,
        };
        p.edit_other(&s, "dpi_1", edit.clone());
        let mut after = s.clone();
        apply(&caps, &mut after, &edit);
        assert_eq!((after.dpi_xy[0], after.dpi[0]), ([1600, 1600], Some(1600)));
        assert_eq!(planned_packets(&caps, &s, &p)[0], "00 51 31 00 00 1f 00 …");
    }

    #[test]
    fn wired_mouse_plans_unnumbered_packets() {
        let (caps, s) = keris();
        let mut wired = s.clone();
        wired.connection = "wired".into();
        let mut p = Pending::default();
        p.edit(&caps, &wired, "logo", |l| l.mode = "off".into());
        let lines = planned_packets(&caps, &wired, &p);
        assert_eq!(&lines[0][..17], "00 51 28 00 00 f0");
        assert_eq!(&lines[1][..5], "00 50");
    }

    /// A written polling rate keeps the other bits of the raw byte.
    #[test]
    fn accepted_polling_keeps_the_raw_byte() {
        let (caps, s) = keris();
        let mut after = s.clone();
        apply(&caps, &mut after, &Edit::Polling { hz: 500 });
        assert_eq!(after.polling_hz, Some(500));
        assert_eq!(after.polling_raw.map(|r| r & 0xF8), s.polling_raw.map(|r| r & 0xF8));
        assert_eq!(after.polling_raw.map(|r| r & 0x07), Some(2));
    }
}
