//! The tray's words, shared by the Linux top bar item (squire-gtk) and the Windows tray (squire-win): each device's
//! menu lines, the connection names and the Windows tooltip. No UI toolkit here, only text.

use crate::battery::{Battery, DEFAULT_LOW_WARNING};

/// Text style for symbols: monochrome, never colour emoji.
pub const TEXT_STYLE: &str = "\u{fe0e}";

/// The charging bolt in text style.
pub fn bolt() -> String {
    format!("\u{26a1}{TEXT_STYLE}")
}

/// A connection as people read it: "Omni receiver", "Wired", "Bluetooth".
pub fn connection_label(connection: &str) -> &str {
    match connection {
        "omni" => "Omni receiver",
        "wired" => "Wired",
        "bluetooth" => "Bluetooth",
        other => other,
    }
}

/// A battery status without a value as people read it.
pub fn status_label(status: &str) -> &str {
    match status {
        "asleep" => "Asleep / not connected",
        "no-response" => "No response",
        "no-access" => "No access: install the udev rule (see README)",
        "error" => "Error",
        other => other,
    }
}

/// Menu lines of one device: name, bar + percentage, connection + warning level. `name` is the model's, used until
/// a reading names the device; `pending` = no poll finished yet.
pub fn device_lines(name: &str, battery: Option<&Battery>, pending: bool) -> Vec<String> {
    if pending {
        return vec![name.to_owned(), "Looking for devices…".into()];
    }
    let Some(b) = battery else {
        return vec![name.to_owned(), "Not found".into()];
    };
    let Some(p) = b.percent else {
        return vec![b.name.clone(), status_label(&b.status).into()];
    };
    let warning = b.low_warning.unwrap_or(DEFAULT_LOW_WARNING);
    let state = if b.charging {
        " charging"
    } else if p <= warning {
        " low"
    } else {
        ""
    };
    // Python's round(): halves to even, so 25 % gives two blocks as in the Python tray
    let filled = ((f64::from(p) / 10.0).round_ties_even() as usize).min(10);
    let bar = "▰".repeat(filled) + &"▱".repeat(10 - filled);
    let connection = connection_label(&b.connection);
    let caption = if b.connection == "bluetooth" {
        format!("{connection} · level only, no charging state")
    } else if b.low_warning == Some(0) {
        format!("{connection} · no low-battery warning")
    } else {
        format!("{connection} · warning at {warning}%")
    };
    let bolt = if b.charging {
        format!(" {}", bolt())
    } else {
        String::new()
    };
    vec![b.name.clone(), format!("{bar}  {p}%{bolt}{state}"), caption]
}

/// The Windows tray's tooltip (its tray has no label next to the icon): "Squire", then one line per model
/// (`(id, kind)` in devices.json's order) such as "Keyboard 78%" or "Mouse 80% charging". Windows cuts a tooltip
/// at 127 characters.
pub fn tooltip(models: &[(&str, &str)], batteries: &[Battery], pending: bool) -> String {
    let mut lines = vec!["Squire".to_owned()];
    for (id, kind) in models {
        let word = if *kind == "keyboard" { "Keyboard" } else { "Mouse" };
        let value = match batteries.iter().find(|b| b.device == *id) {
            _ if pending => "…".to_owned(),
            Some(Battery {
                percent: Some(p),
                charging,
                ..
            }) => format!("{p}%{}", if *charging { " charging" } else { "" }),
            Some(b) => status_label(&b.status).to_lowercase(),
            None => "not found".to_owned(),
        };
        lines.push(format!("{word} {value}"));
    }
    let text = lines.join("\n");
    match text.char_indices().nth(127) {
        Some((cut, _)) => text[..cut].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(device: &str, percent: Option<u8>, charging: bool, connection: &str) -> Battery {
        Battery {
            device: device.into(),
            name: "ROG Falchion RX LP".into(),
            connection: connection.into(),
            percent,
            charging,
            status: if percent.is_some() { "ok" } else { "asleep" }.into(),
            low_warning: Some(20),
            raw: String::new(),
            kind: "keyboard".into(),
        }
    }

    #[test]
    fn device_lines_like_the_linux_tray() {
        let b = battery("falchion-rx-lp", Some(78), false, "omni");
        assert_eq!(
            device_lines("ROG Falchion RX LP", Some(&b), false),
            [
                "ROG Falchion RX LP",
                "▰▰▰▰▰▰▰▰▱▱  78%",
                "Omni receiver · warning at 20%"
            ]
        );
        let low = battery("falchion-rx-lp", Some(15), false, "omni");
        assert!(device_lines("x", Some(&low), false)[1].ends_with("15% low"));
        let charging = battery("falchion-rx-lp", Some(15), true, "omni");
        assert!(device_lines("x", Some(&charging), false)[1].ends_with("15% \u{26a1}\u{fe0e} charging"));
        let bt = battery("falchion-rx-lp", Some(25), false, "bluetooth");
        assert_eq!(device_lines("x", Some(&bt), false)[1], "▰▰▱▱▱▱▱▱▱▱  25%");
        assert_eq!(
            device_lines("x", Some(&bt), false)[2],
            "Bluetooth · level only, no charging state"
        );
        assert_eq!(device_lines("Kb", None, true), ["Kb", "Looking for devices…"]);
        assert_eq!(device_lines("Kb", None, false), ["Kb", "Not found"]);
        let asleep = battery("falchion-rx-lp", None, false, "omni");
        assert_eq!(device_lines("Kb", Some(&asleep), false)[1], "Asleep / not connected");
    }

    #[test]
    fn tooltip_one_line_per_model() {
        let models = [("falchion-rx-lp", "keyboard"), ("keris-ii-origin", "mouse")];
        let kb = battery("falchion-rx-lp", Some(78), false, "omni");
        let mouse = battery("keris-ii-origin", Some(80), true, "omni");
        assert_eq!(
            tooltip(&models, &[kb.clone(), mouse], false),
            "Squire\nKeyboard 78%\nMouse 80% charging"
        );
        assert_eq!(tooltip(&models, &[kb], false), "Squire\nKeyboard 78%\nMouse not found");
        assert_eq!(tooltip(&models, &[], true), "Squire\nKeyboard …\nMouse …");
        let asleep = battery("keris-ii-origin", None, false, "omni");
        assert_eq!(
            tooltip(&models, &[asleep], false),
            "Squire\nKeyboard not found\nMouse asleep / not connected"
        );
        let many: Vec<(&str, &str)> = (0..20).map(|_| ("x", "mouse")).collect();
        assert_eq!(tooltip(&many, &[], false).chars().count(), 127);
    }
}
