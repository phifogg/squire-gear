//! What the CLI prints, line for line as `squire.py` prints it (so the outputs can be diffed).

use serde::Serialize;
use squire_core::battery::Battery;
use squire_core::capabilities::DeviceCapabilities;
use squire_core::registry::{Kind, Registry};
use squire_core::settings::{warning_text, KeyboardSettings, MouseSettings};
use squire_core::text;

/// `json.dumps(value, indent=2)`; `ascii` = Python's default `ensure_ascii=True` (`…` for `…`).
pub fn json<T: Serialize>(value: &T, ascii: bool) -> String {
    let text = serde_json::to_string_pretty(value).expect("plain data");
    if !ascii {
        return text;
    }
    // outside strings JSON is ASCII, so every other character sits in a string and may be escaped there
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// "78%", or "–" without a value; SwiftBar adds the bolt while charging.
pub fn label(b: &Battery, bolt: bool) -> String {
    match b.percent {
        None => "–".into(),
        Some(p) => format!("{p}%{}", if b.charging && bolt { " :bolt.fill:" } else { "" }),
    }
}

/// One line per device (the default output).
pub fn battery_lines(results: &[Battery]) -> String {
    let mut lines = Vec::new();
    if results.is_empty() {
        lines.push("No ASUS devices found.".to_owned());
    }
    for b in results {
        lines.push(format!(
            "{:<22} {:>5}{}  ({}, {})",
            b.name,
            label(b, false),
            if b.charging { " charging" } else { "" },
            b.connection,
            b.status
        ));
    }
    lines.join("\n")
}

fn color_for(b: &Battery) -> &'static str {
    match b.percent {
        None => "gray",
        Some(_) if b.charging => "green",
        Some(p) if p <= 15 => "red",
        Some(p) if p <= 30 => "orange",
        Some(_) => "",
    }
}

/// SwiftBar / xbar menu bar output.
pub fn swiftbar(results: &[Battery]) -> String {
    if results.is_empty() {
        return ":keyboard: – :computermouse: – | color=gray\n---\nNo ASUS devices found\nRefresh | refresh=true"
            .into();
    }
    let icon = |kind: &str| match kind {
        "keyboard" => ":keyboard:",
        "mouse" => ":computermouse:",
        "gamepad" => ":gamecontroller:",
        _ => ":questionmark:",
    };
    let title: Vec<String> = results
        .iter()
        .map(|b| format!("{} {}", icon(&b.kind), label(b, true)))
        .collect();
    let mut title = title.join("  ");
    // the lowest level; the first one among equals, like Python's min()
    let mut lowest: Option<&Battery> = None;
    for b in results.iter().filter(|b| b.percent.is_some()) {
        if lowest.is_none_or(|l| b.percent < l.percent) {
            lowest = Some(b);
        }
    }
    if let Some(color) = lowest.map(color_for).filter(|c| matches!(*c, "red" | "orange")) {
        title.push_str(&format!(" | color={color}"));
    }
    let mut lines = vec![title, "---".to_owned()];
    for b in results {
        let detail = if b.percent.is_some() {
            label(b, false)
        } else {
            match b.status.as_str() {
                "asleep" => "asleep / not connected".into(),
                "no-response" => "no response".into(),
                "error" => "error".into(),
                "no-access" => "no access (udev rule missing)".into(),
                other => other.into(),
            }
        };
        let extra = if b.charging { " (charging)" } else { "" };
        let image = match b.kind.as_str() {
            "keyboard" => "keyboard",
            "gamepad" => "gamecontroller",
            _ => "computermouse",
        };
        let c = color_for(b);
        let color = if c.is_empty() {
            String::new()
        } else {
            format!(" color={c}")
        };
        lines.push(format!("{}: {detail}{extra} | sfimage={image}{color}", b.name));
        lines.push(format!("--Connection: {}", b.connection));
    }
    lines.extend(["---".to_owned(), "Refresh | refresh=true".to_owned()]);
    lines.join("\n")
}

/// `--keyboard-settings` (a controller's too: power and its light zones, no layout).
pub fn keyboard_settings(s: &KeyboardSettings, caps: &DeviceCapabilities) -> String {
    if s.status != "ok" {
        return format!("{}: {}", s.name, s.status);
    }
    let firmware = s.firmware.as_ref().map_or(String::new(), |f| format!(", firmware {f}"));
    let receiver = s
        .receiver_firmware
        .as_ref()
        .map_or(String::new(), |f| format!(", receiver {f}"));
    let layout = s
        .layout
        .clone()
        .unwrap_or_else(|| format!("unknown id {}", text::opt(s.layout_id)));
    let sleep = s
        .sleep_minutes
        .map_or_else(|| "never sleeps".to_owned(), |m| format!("sleep after {m} min"));
    let power = format!(
        "  Power:        {sleep}, low-battery warning {}",
        warning_text(s.low_warning)
    );
    if caps.kind() == Kind::Gamepad {
        let profile = match (s.profile, s.profiles) {
            (Some(p), Some(n)) => format!(", profile {p} of {n}"),
            (Some(p), None) => format!(", profile {p}"),
            _ => String::new(),
        };
        let mut lines = vec![
            format!("{} ({}){firmware}{receiver}{profile}", s.name, s.connection),
            power,
        ];
        let zones = caps.pad_lighting().map(|l| l.read_zones()).unwrap_or_default();
        for zone in zones {
            if let Some(l) = s.lights.get(zone) {
                lines.push(format!(
                    "  Light {zone:<6}  {}, {} %, {}, speed {}, {}{}",
                    l.effect,
                    l.brightness,
                    l.color,
                    l.speed,
                    l.direction,
                    if l.random { ", random colours" } else { "" }
                ));
            }
        }
        if !s.vibration.is_empty() {
            let motors: Vec<String> = s.vibration.iter().map(|(m, l)| format!("{m} {l} %")).collect();
            lines.push(format!("  Vibration:    {}", motors.join(", ")));
        }
        return lines.join("\n");
    }
    [
        format!(
            "{} ({}){firmware}{receiver}, profile {}",
            s.name,
            s.connection,
            text::opt(s.profile)
        ),
        format!(
            "  Layout:       {layout}{}",
            if s.iso == Some(true) { " (ISO)" } else { "" }
        ),
        format!(
            "  Lighting:     {} (the colour cannot be read)",
            text::opt(s.light_mode.as_deref())
        ),
        power,
    ]
    .join("\n")
}

/// `--settings`.
pub fn mouse_settings(s: &MouseSettings, caps: &DeviceCapabilities) -> String {
    if s.status != "ok" {
        return format!("{}: {}", s.name, s.status);
    }
    let stages: Vec<String> = s
        .dpi
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let active = if s.dpi_stage.map(usize::from) == Some(i + 1) {
                "*"
            } else {
                ""
            };
            format!("{active}{}", text::opt(*d))
        })
        .collect();
    let receiver = s
        .receiver_firmware
        .as_ref()
        .map_or(String::new(), |f| format!(", receiver {f}"));
    let mut lines = vec![
        format!(
            "{} ({}), firmware {}{receiver}, profile {}",
            s.name,
            s.connection,
            text::opt(s.firmware.as_deref()),
            text::opt(s.profile)
        ),
        format!("  DPI stages:   {}   (* = active)", stages.join(", ")),
    ];
    if !s.dpi_xy.is_empty() {
        let xy: Vec<String> = s.dpi_xy.iter().map(|[x, y]| format!("{x}/{y}")).collect();
        lines.push(format!("  DPI X/Y:      {}", xy.join(", ")));
    }
    if !s.dpi_colors.is_empty() {
        lines.push(format!("  DPI colors:   {}", s.dpi_colors.join(", ")));
    }
    let debounce = match s.debounce_ms {
        Some(ms) if ms != 0 => format!("{ms} ms"),
        _ => format!("index {}", text::opt(s.debounce_index)),
    };
    lines.push(format!(
        "  DPI button:   cycles through {} stages",
        text::opt(s.dpi_stage_count)
    ));
    lines.push(format!(
        "  Polling rate: {} Hz (raw 0x{:02x})   debounce {debounce}",
        text::opt(s.polling_hz),
        s.polling_raw.unwrap_or(0)
    ));
    lines.push(format!(
        "  Angle:        snapping {}, tuning {}°",
        if s.angle_snapping == Some(true) { "on" } else { "off" },
        text::opt(s.angle_tuning)
    ));
    let surface = caps.surface().and_then(|c| c.surface_name(s.surface_id.map(i64::from)));
    let params = match &s.surface_params {
        Some(p) if !p.is_empty() => format!(" ({p})"),
        _ => String::new(),
    };
    lines.push(format!(
        "  Lift-off:     {}, surface {}{params}",
        text::opt(s.liftoff.as_deref()),
        text::opt(surface)
    ));
    for zone in caps.led_zones().map(|l| l.zones()).unwrap_or_default() {
        if let Some(led) = s.leds.get(zone) {
            lines.push(format!(
                "  LED {zone:<6}    {}, {} %, {}",
                led.mode, led.brightness, led.color
            ));
        }
    }
    let power = s
        .power_off_minutes
        .map_or_else(|| "never".to_owned(), |m| format!("{m} min"));
    lines.push(format!(
        "  Power:        off after {power}, low-battery warning {} %",
        text::opt(s.low_warning)
    ));
    lines.join("\n")
}

/// `--models`: one line per model of devices.json: id, kind, name, and whether it is tested; an untested model
/// names its source.
pub fn models(registry: &Registry) -> String {
    let width = registry.devices().iter().map(|d| d.id().len()).max().unwrap_or(0);
    let mut out = String::new();
    for d in registry.devices() {
        let status = match d.untested_by() {
            Some(c) => c
                .source()
                .map_or("untested".to_owned(), |source| format!("untested ({source})")),
            None => "tested".to_owned(),
        };
        out.push_str(&format!(
            "{:width$}  {:8}  {status:19}  {}\n",
            d.id(),
            d.kind().as_str(),
            d.name()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::swiftbar;
    use squire_core::battery::Battery;

    fn battery(kind: &str, name: &str, percent: Option<u8>, status: &str) -> Battery {
        Battery {
            device: kind.into(),
            name: name.into(),
            connection: "omni".into(),
            percent,
            charging: false,
            status: status.into(),
            low_warning: None,
            raw: String::new(),
            kind: kind.into(),
        }
    }

    /// The lowest level colours the title: red at 15 % and below.
    #[test]
    fn swiftbar_title_and_low_colour() {
        let out = swiftbar(&[
            battery("keyboard", "ROG Falchion RX LP", Some(82), "ok"),
            battery("mouse", "ROG Keris II Origin", Some(12), "ok"),
        ]);
        let first = out.lines().next().unwrap();
        assert!(first.contains("82%") && first.contains("12%"), "{first}");
        assert!(first.contains("color=red"), "{first}");
        assert!(out.contains("sfimage=computermouse"), "{out}");
    }

    #[test]
    fn swiftbar_asleep_device() {
        let out = swiftbar(&[battery("mouse", "ROG Keris II Origin", None, "asleep")]);
        assert!(out.lines().next().unwrap().contains(":computermouse: –"), "{out}");
        assert!(out.contains("asleep"), "{out}");
    }

    #[test]
    fn swiftbar_nothing_found() {
        assert!(swiftbar(&[]).contains("No ASUS devices"));
    }

    /// A controller's settings: power, its light zones and its vibration motors, no keyboard layout or lighting line.
    #[test]
    fn a_controller_shows_power_its_lights_and_vibration() {
        use squire_core::capabilities::DeviceCapabilities;
        use squire_core::registry::Registry;
        use squire_core::settings::{KeyboardSettings, PadLight};
        let registry = Registry::bundled().unwrap();
        let caps = DeviceCapabilities::new(registry.by_id("raikiri-ii").unwrap()).unwrap();
        let mut s = KeyboardSettings::new("ROG Raikiri II Xbox Wireless", "dongle");
        s.sleep_minutes = Some(3);
        s.low_warning = Some(20);
        s.lights.insert(
            "logo".into(),
            PadLight {
                effect: "static".into(),
                brightness: 50,
                color: "#ff0000".into(),
                direction: "clockwise".into(),
                random: false,
                speed: "normal".into(),
            },
        );
        for (motor, level) in [
            ("bottom-left", 80),
            ("bottom-right", 80),
            ("top-left", 50),
            ("top-right", 0),
        ] {
            s.vibration.insert(motor.into(), level);
        }
        let out = super::keyboard_settings(&s, &caps);
        assert!(
            out.starts_with("ROG Raikiri II Xbox Wireless (dongle)\n"),
            "nothing read, nothing shown"
        );
        s.profile = Some(2);
        s.profiles = Some(5);
        s.firmware = Some("03.32.03.27".into());
        s.receiver_firmware = Some("01.00.07.08".into());
        let out = super::keyboard_settings(&s, &caps);
        assert_eq!(
            out,
            "ROG Raikiri II Xbox Wireless (dongle), firmware 03.32.03.27, receiver 01.00.07.08, profile 2 of 5\n\
             \x20 Power:        sleep after 3 min, low-battery warning 20 %\n\
             \x20 Light logo    static, 50 %, #ff0000, speed normal, clockwise\n\
             \x20 Vibration:    bottom-left 80 %, bottom-right 80 %, top-left 50 %, top-right 0 %"
        );
    }
}
