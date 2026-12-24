//! The firmware page's wording: the last check's line and the table rows (Device | Installed | Published |
//! Status), from firmware.json (squire_io::firmware) and the versions the window read. The check, its schedule and
//! the comparison are the core's (squire_core::firmware); the window builds the page (window/info.rs).

use std::collections::HashMap;

use serde_json::{Map, Value};
use squire_core::firmware::{shown, status, Check, Status};

use squire_core::settings::Settings;

use crate::core::{Model, Reading};

/// One row of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub installed: String,
    pub published: String,
    pub status: Status,
    pub text: String,
}

/// What the page says about the check.
pub const DESCRIPTION: &str =
    "Squire asks ASUS Gear Link (gearlink.asus.com) for the newest firmware of each device. It \
sends the device's USB product id, nothing else.";

/// The firmware versions the window read, by model id.
pub fn installed(reading: &Reading) -> HashMap<String, String> {
    let version = |s: &Settings| match s {
        Settings::Mouse(m) => m.firmware.clone(),
        Settings::Keyboard(k) => k.firmware.clone(),
    };
    let read = reading.settings.iter();
    read.filter_map(|(id, s)| Some((id.clone(), version(s)?))).collect()
}

/// Check now (reads the devices, one request to Gear Link; in the demo nothing) and record it in firmware.json.
/// `Ok`: the new versions nobody was told about yet; `Err`: the line for the page.
pub fn check_now(demo: bool) -> Result<Vec<Check>, String> {
    let run = || {
        if demo {
            return Err("demo: nothing is sent".to_owned());
        }
        let transport = squire_io::system()?;
        squire_io::firmware::run(
            crate::core::sessions(),
            transport.as_ref(),
            squire_io::firmware::now(),
            &squire_io::net::fetch_gearlink,
        )
    };
    run().map(|(_, fresh)| fresh).map_err(|e| format!("Check failed: {e}"))
}

/// The checks of the last successful check (firmware.json "checks").
fn checks(state: &Map<String, Value>) -> Vec<Check> {
    state
        .get("checks")
        .and_then(|c| serde_json::from_value(c.clone()).ok())
        .unwrap_or_default()
}

/// Whether the daily check is on (off by default: it is a web request).
pub fn daily(state: &Map<String, Value>) -> bool {
    squire_core::firmware::daily(state)
}

/// One line for the page: what the last check found. `stamp` formats firmware.json's time (seconds since 1970).
pub fn status_line(state: &Map<String, Value>, stamp: impl Fn(f64) -> String) -> String {
    let Some(when) = state.get("checked").and_then(Value::as_f64) else {
        return "Firmware: not checked yet".into();
    };
    let updates: Vec<String> = checks(state)
        .iter()
        .filter(|c| c.update)
        .map(|c| format!("{} {}", c.name, shown(c.published.as_deref(), "?")))
        .collect();
    if updates.is_empty() {
        format!("Firmware up to date (checked {})", stamp(when))
    } else {
        format!("Firmware update: {}", updates.join(", "))
    }
}

/// The page's rows for the devices `reading` found (incl. asleep, no access, Bluetooth only): a model the read did
/// not find has no row.
pub fn found_rows(models: &[Model], reading: &Reading, state: &Map<String, Value>) -> Vec<Row> {
    page_rows(&reading.listed(models), state, &installed(reading))
}

/// The rows in devices.json's order, from the last successful check; `installed` (model id -> the version the
/// window read) fills in for a model without a source and before the first check.
pub fn page_rows(models: &[Model], state: &Map<String, Value>, installed: &HashMap<String, String>) -> Vec<Row> {
    let checks = checks(state);
    let read = |id: &str| shown(installed.get(id).map(String::as_str), "–");
    let mut rows = Vec::new();
    for m in models {
        let unknown = |text: &str| Row {
            name: m.name.clone(),
            installed: read(&m.id),
            published: "–".into(),
            status: Status::Unknown,
            text: text.into(),
        };
        if !m.firmware_source {
            rows.push(unknown("No source known yet"));
            continue;
        }
        let mine: Vec<&Check> = checks
            .iter()
            .filter(|c| c.device == m.id || c.receiver_of.as_deref() == Some(m.id.as_str()))
            .collect();
        if mine.is_empty() {
            rows.push(unknown("Not checked yet"));
        }
        for c in mine {
            let (kind, text) = status(c);
            rows.push(Row {
                name: c.name.clone(),
                installed: shown(c.installed.as_deref(), "–"),
                published: shown(c.published.as_deref(), "–"),
                status: kind,
                text: text.into(),
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn models() -> Vec<Model> {
        vec![
            Model {
                id: "falchion-rx-lp".into(),
                name: "ROG Falchion RX LP".into(),
                kind: "keyboard".into(),
                firmware_source: false,
                untested: Vec::new(),
                source: None,
            },
            Model {
                id: "keris-ii-origin".into(),
                name: "ROG Keris II Origin".into(),
                kind: "mouse".into(),
                firmware_source: true,
                untested: Vec::new(),
                source: None,
            },
        ]
    }

    fn state(update: bool) -> Map<String, Value> {
        let v = json!({"checked": 1765000000.0, "checks": [
            {"device": "keris-ii-origin", "name": "ROG Keris II Origin", "installed": "01.00.10",
             "published": if update { "1.00.11" } else { "1.00.10" }, "update": update, "note": "",
             "receiver_of": null},
            {"device": "omni", "name": "ROG Omni receiver", "installed": "07.00.08", "published": "7.00.07",
             "update": false, "note": "", "receiver_of": "keris-ii-origin"}]});
        v.as_object().unwrap().clone()
    }

    #[test]
    fn status_line_before_after_and_with_updates() {
        let stamp = |_: f64| "2026-12-16 10:00".to_string();
        assert_eq!(status_line(&Map::new(), stamp), "Firmware: not checked yet");
        assert_eq!(
            status_line(&state(false), stamp),
            "Firmware up to date (checked 2026-12-16 10:00)"
        );
        assert_eq!(
            status_line(&state(true), stamp),
            "Firmware update: ROG Keris II Origin 01.00.11"
        );
    }

    #[test]
    fn rows_follow_the_models_and_the_checks() {
        let installed = HashMap::from([("falchion-rx-lp".to_string(), "5.0.13".to_string())]);
        let rows = page_rows(&models(), &state(false), &installed);
        let cells: Vec<(&str, &str, &str, Status, &str)> = rows
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.installed.as_str(),
                    r.published.as_str(),
                    r.status,
                    r.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            cells,
            [
                (
                    "ROG Falchion RX LP",
                    "05.00.13",
                    "–",
                    Status::Unknown,
                    "No source known yet"
                ),
                ("ROG Keris II Origin", "01.00.10", "01.00.10", Status::Ok, "Up to date"),
                (
                    "ROG Omni receiver",
                    "07.00.08",
                    "07.00.07",
                    Status::Newer,
                    "Newer than published"
                ),
            ]
        );
        let rows = page_rows(&models(), &state(true), &installed);
        assert_eq!(rows[1].status, Status::Update);
    }

    #[test]
    fn only_the_devices_found_have_rows() {
        let battery = |device: &str| squire_core::battery::Battery {
            device: device.into(),
            name: String::new(),
            connection: "omni".into(),
            percent: Some(80),
            charging: false,
            status: "ok".into(),
            low_warning: None,
            raw: String::new(),
            kind: "mouse".into(),
        };
        let mut reading = Reading::default();
        assert!(found_rows(&models(), &reading, &state(false)).is_empty());
        reading
            .batteries
            .insert("keris-ii-origin".into(), battery("keris-ii-origin"));
        let names: Vec<String> = found_rows(&models(), &reading, &state(false))
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, ["ROG Keris II Origin", "ROG Omni receiver"]);
    }

    #[test]
    fn rows_before_the_first_check_show_what_was_read() {
        let installed = HashMap::from([("keris-ii-origin".to_string(), "1.0.10".to_string())]);
        let rows = page_rows(&models(), &Map::new(), &installed);
        assert_eq!(rows[1].installed, "01.00.10");
        assert_eq!(rows[1].text, "Not checked yet");
        assert_eq!(rows[0].installed, "–");
        assert!(!daily(&Map::new()));
    }
}
