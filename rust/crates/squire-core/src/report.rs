//! Device reports: what a user of an untested model sends back so the owner can mark its features tested.
//!
//! Two parts, both pure text in, text out (squire-io keeps the file, the windows and the CLI show the result):
//! - the write log, `device-report.json` in the state folder: per untested model and feature, how its verified
//!   writes went (read back matched, did not match, failed, saved), filled by the sessions' write hook;
//! - the report: the model, Squire's version and OS, a fresh read (connection, firmware, every raw reply) and the
//!   log, as Markdown, plus a link to a prefilled GitHub issue form. Squire sends nothing: the user reviews the
//!   report and submits it on github.com.
//!
//! No serial numbers, no key presses: the replies are the model's settings reads only.

use serde_json::{json, Map, Value};

use crate::registry::Device;
use crate::session::WriteResult;
use crate::settings::Settings;

/// The issue form the report opens (`.github/ISSUE_TEMPLATE/device-report.yml`).
pub const ISSUE_FORM: &str = "https://github.com/phifogg/squire-gear/issues/new?template=device-report.yml";

/// The counters of one feature in the log.
const COUNTS: [&str; 4] = ["matched", "mismatch", "failed", "saved"];

/// The log with one write of `device`'s `feature` added (`date` = YYYY-MM-DD). A dry run is not a write; a broken
/// file starts over.
pub fn note_write(text: Option<&str>, device: &str, feature: &str, result: &WriteResult, date: &str) -> String {
    let mut log = text
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    if result.status != "dry-run" {
        let entry = &mut log["models"][device]["writes"][feature];
        let counter = match result.status.as_str() {
            "ok" => "matched",
            "mismatch" => "mismatch",
            _ => "failed",
        };
        entry[counter] = json!(entry[counter].as_u64().unwrap_or(0) + 1);
        if result.saved {
            entry["saved"] = json!(entry["saved"].as_u64().unwrap_or(0) + 1);
        }
        entry["last"] = json!(result.status);
        entry["date"] = json!(date);
    }
    serde_json::to_string_pretty(&log).unwrap_or_default() + "\n"
}

/// The UTC date of a Unix time, `YYYY-MM-DD` (the log's dates; days to civil date after H. Hinnant).
pub fn date_of(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The logged writes of `device`: feature -> its counters, `last` and `date`.
pub fn writes(text: Option<&str>, device: &str) -> Map<String, Value> {
    text.and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|log| log["models"][device]["writes"].as_object().cloned())
        .unwrap_or_default()
}

/// What a report needs besides the model: a fresh read, the log, and where it runs.
pub struct Facts<'a> {
    /// Squire's version (`squire --version`).
    pub version: &'a str,
    /// The OS (`linux`, `macos`, `windows`).
    pub os: &'a str,
    /// The settings just read (`None`: not read, e.g. a window without a reading yet).
    pub settings: Option<&'a Settings>,
    /// The write log's text.
    pub log: Option<&'a str>,
}

/// How a feature fared, as the report's "Works?" line prefills it: the last logged write of it (an earlier
/// mismatch that a later write fixed stays in the table, not in the line; #99), or for a feature without writes
/// the read just made, else left for the user.
fn verdict(feature: &str, writes: &Map<String, Value>, settings: Option<&Settings>) -> &'static str {
    match writes.get(feature).and_then(|w| w["last"].as_str()) {
        Some("ok") => "works (read back matched)",
        Some("mismatch") => "did not read back as written",
        Some(_) => "write failed",
        None if READ_ONLY.contains(&feature) && settings.is_some_and(|s| s.status() == "ok") => "works (read)",
        None => "not tried",
    }
}

/// The features Squire only reads: a read that answered shows they work.
const READ_ONLY: [&str; 4] = ["battery", "profile", "kb_profile", "kb_layout"];

/// A feature as people read it.
pub fn feature_name(capability: &str) -> &str {
    match capability {
        "battery" => "Battery level",
        "profile" | "kb_profile" => "Profile and firmware",
        "led_zones" | "pad_lighting" => "Lights",
        "dpi" => "DPI",
        "polling" => "Polling rate",
        "sensor" => "Angle snapping / tuning",
        "surface" => "Surface / lift-off",
        "power" => "Power-off and warning",
        "kb_layout" => "Layout",
        "kb_lighting" => "Lighting effects",
        "kb_sleep" => "Sleep",
        "kb_warning" => "Low-battery warning",
        "per_key" => "Per-key colours",
        "pad_vibration" => "Vibration",
        other => other,
    }
}

/// The feature lines of the issue form, one per capability of `model`: "- DPI: works (read back matched)". The
/// user corrects them (did the logo really turn red?).
pub fn features(model: &Device, facts: &Facts) -> String {
    let writes = writes(facts.log, model.id());
    model
        .capabilities()
        .iter()
        .map(|c| {
            let name = c.name();
            format!("- {}: {}", feature_name(name), verdict(name, &writes, facts.settings))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A reply without its trailing zero padding (the rest of the 64 bytes).
fn trimmed(hex: &str) -> String {
    let mut bytes: Vec<&str> = hex.split_whitespace().collect();
    while bytes.len() > 2 && bytes.last() == Some(&"00") {
        bytes.pop();
    }
    bytes.join(" ")
}

/// The report as Markdown: model, Squire and OS, the read (connection, firmware, raw replies), the write log.
pub fn text(model: &Device, facts: &Facts) -> String {
    let source = model
        .commands()
        .iter()
        .find_map(|c| c.source())
        .unwrap_or("tested with Squire");
    let mut out = vec![
        format!("Model: {} (`{}`, {source})", model.name(), model.id()),
        format!("Squire {} on {}", facts.version, facts.os),
    ];
    match facts.settings {
        None => out.push("Read: not read".into()),
        Some(s) => {
            let values = s.to_json();
            let shown = |key: &str| values[key].as_str().filter(|v| !v.is_empty()).map(str::to_owned);
            out.push(format!(
                "Read: {} over {}",
                s.status(),
                shown("connection").unwrap_or_else(|| "–".into())
            ));
            if let Some(firmware) = shown("firmware") {
                out.push(format!("Firmware: {firmware}"));
            }
            if let Some(firmware) = shown("receiver_firmware") {
                out.push(format!("Receiver firmware: {firmware}"));
            }
            if !s.raw().is_empty() {
                out.push(String::new());
                out.push("| Read | Reply |".into());
                out.push("|---|---|".into());
                for (read, reply) in s.raw() {
                    out.push(format!("| {read} | `{}` |", trimmed(reply)));
                }
            }
        }
    }
    let writes = writes(facts.log, model.id());
    out.push(String::new());
    if writes.is_empty() {
        out.push("Writes: none logged on this computer".into());
    } else {
        out.push("| Feature | Matched | Did not match | Failed | Saved | Last |".into());
        out.push("|---|---|---|---|---|---|".into());
        for (feature, w) in &writes {
            let counts: Vec<String> = COUNTS.iter().map(|k| w[*k].as_u64().unwrap_or(0).to_string()).collect();
            out.push(format!(
                "| {} | {} | {} ({}) |",
                feature_name(feature),
                counts.join(" | "),
                w["last"].as_str().unwrap_or("–"),
                w["date"].as_str().unwrap_or("–")
            ));
        }
    }
    out.join("\n") + "\n"
}

/// `text` for a URL query (RFC 3986 unreserved characters stay, everything else as %XX of its UTF-8 bytes).
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The link to the issue form with title, model, version, OS, report and feature lines filled in.
pub fn issue_url(model: &Device, facts: &Facts) -> String {
    let os = match facts.os {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    };
    let fields = [
        ("title", format!("Device report: {}", model.name())),
        ("model", model.name().to_owned()),
        ("squire_version", facts.version.to_owned()),
        ("os", os.to_owned()),
        ("report", text(model, facts)),
        ("features", features(model, facts)),
    ];
    let mut url = ISSUE_FORM.to_owned();
    for (key, value) in fields {
        url.push_str(&format!("&{key}={}", encode(&value)));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{Kind, Registry};

    fn result(status: &str, saved: bool) -> WriteResult {
        WriteResult {
            status: status.into(),
            sent: Vec::new(),
            before: None,
            after: None,
            saved,
            message: String::new(),
            after_settings: None,
            feature: None,
        }
    }

    #[test]
    fn the_log_counts_writes_per_model_and_feature() {
        let one = note_write(None, "keris-ii-ace", "dpi", &result("ok", true), "2026-12-23");
        let two = note_write(
            Some(&one),
            "keris-ii-ace",
            "dpi",
            &result("mismatch", false),
            "2026-12-24",
        );
        let three = note_write(
            Some(&two),
            "keris-ii-ace",
            "led_zones",
            &result("asleep", false),
            "2026-12-24",
        );
        let same = note_write(
            Some(&three),
            "keris-ii-ace",
            "dpi",
            &result("dry-run", false),
            "2026-12-25",
        );
        assert_eq!(same, three, "a dry run is not a write");
        let w = writes(Some(&three), "keris-ii-ace");
        assert_eq!(
            w["dpi"],
            json!({"matched": 1, "saved": 1, "last": "mismatch", "date": "2026-12-24", "mismatch": 1})
        );
        assert_eq!(w["led_zones"]["failed"], json!(1));
        assert!(writes(Some("not json"), "keris-ii-ace").is_empty());
        assert!(note_write(Some("[1]"), "x", "dpi", &result("ok", false), "d").contains("\"x\""));
    }

    #[test]
    fn dates() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(951_782_400), "2000-02-29");
        assert_eq!(date_of(1_797_984_000 + 86_399), "2026-12-23");
    }

    #[test]
    fn report_and_issue_link() {
        let registry = Registry::bundled().unwrap();
        let ace = registry.by_id("keris-ii-ace").unwrap();
        let log = note_write(None, "keris-ii-ace", "dpi", &result("ok", true), "2026-12-23");
        let mut settings = Settings::new(Kind::Mouse, ace.name(), "omni");
        settings.set_status("ok");
        settings
            .raw_mut()
            .insert("battery".into(), "12 07 00 00 50 02 14 00 00 00 00".into());
        let facts = Facts {
            version: "0.12.0",
            os: "linux",
            settings: Some(&settings),
            log: Some(&log),
        };
        let report = text(ace, &facts);
        assert!(report.starts_with("Model: ROG Keris II Ace (`keris-ii-ace`, g-helper)\nSquire 0.12.0 on linux\n"));
        assert!(report.contains("Read: ok over omni"));
        assert!(report.contains("| battery | `12 07 00 00 50 02 14` |"), "{report}");
        assert!(report.contains("| DPI | 1 | 0 | 0 | 1 | ok (2026-12-23) |"), "{report}");
        let lines = features(ace, &facts);
        assert!(lines.starts_with("- Battery level: works (read)\n- Profile and firmware: works (read)\n"));
        assert!(lines.contains("- DPI: works (read back matched)\n- Polling rate: not tried"));
        // #99: four mismatches, then a write that matched: the line goes by the last one, the table keeps all
        let mut later = log.clone();
        for status in ["mismatch", "mismatch", "ok"] {
            later = note_write(
                Some(&later),
                "keris-ii-ace",
                "led_zones",
                &result(status, false),
                "2026-12-24",
            );
        }
        let fixed = Facts {
            log: Some(&later),
            ..facts
        };
        assert!(features(ace, &fixed).contains("- Lights: works (read back matched)"));
        assert!(text(ace, &fixed).contains("| Lights | 1 | 2 | 0 | 0 | ok (2026-12-24) |"));
        let again = note_write(
            Some(&later),
            "keris-ii-ace",
            "led_zones",
            &result("mismatch", false),
            "2026-12-24",
        );
        let broken = Facts {
            log: Some(&again),
            ..facts
        };
        assert!(features(ace, &broken).contains("- Lights: did not read back as written"));
        let url = issue_url(ace, &facts);
        assert!(url.starts_with(ISSUE_FORM));
        assert!(url.contains("&title=Device%20report%3A%20ROG%20Keris%20II%20Ace&model=ROG%20Keris%20II%20Ace"));
        assert!(url.contains("&os=Linux&report=Model%3A%20"));
        assert!(url.len() < 8000, "GitHub takes the link: {}", url.len());
        let unread = Facts {
            settings: None,
            log: None,
            ..facts
        };
        assert!(text(ace, &unread).contains("Read: not read\n\nWrites: none logged on this computer"));
    }
}
