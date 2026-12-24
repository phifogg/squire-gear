//! The firmware check's steps around the request: what is read and asked (`check`) and what firmware.json keeps
//! (`record`), against protocol.json's captured Gear Link answer.

use std::cell::RefCell;
use std::path::PathBuf;

use serde_json::{json, Map, Value};
use squire_core::firmware::{check, daily, record, Check, Installed};
use squire_core::registry::Registry;

fn gearlink_answer() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../protocol.json");
    let protocol: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    protocol["firmware"]["gearlink"]["answer"].clone()
}

fn installed(firmware: Option<&str>, receiver: Option<&str>) -> Installed {
    Installed {
        firmware: firmware.map(str::to_owned),
        receiver_firmware: receiver.map(str::to_owned),
    }
}

/// Run `check` with the captured answer, the Keris II Origin reading `reading` (other models: asleep); returns the
/// checks, the models read and the pids asked for.
fn run(reading: Installed) -> (Vec<Check>, Vec<String>, Vec<Vec<u16>>) {
    run_with("keris-ii-origin", reading)
}

/// Run `check` with `model` reading `reading` and every other model asleep.
fn run_with(model: &str, reading: Installed) -> (Vec<Check>, Vec<String>, Vec<Vec<u16>>) {
    let registry = Registry::bundled().unwrap();
    let read = RefCell::new(Vec::new());
    let asked = RefCell::new(Vec::new());
    let mut read_installed = |id: &str| {
        read.borrow_mut().push(id.to_owned());
        if id == model {
            reading.clone()
        } else {
            Installed::default()
        }
    };
    let fetch = |pids: &[u16]| {
        asked.borrow_mut().push(pids.to_vec());
        Ok(gearlink_answer())
    };
    let checks = check(&registry, &mut read_installed, &fetch).unwrap();
    (checks, read.into_inner(), asked.into_inner())
}

/// Only models with a source are read, and Gear Link is asked once, for their cable pids (1c0c = 7180, 1c69 = 7273).
#[test]
fn reads_models_with_a_source_and_asks_once() {
    let (checks, read, asked) = run(installed(Some("01.00.10"), Some("07.00.08")));
    assert_eq!(read, ["keris-ii-origin", "harpe-ii-ace"]);
    assert_eq!(asked, [vec![0x1c0c, 0x1c69]]);
    let devices: Vec<&str> = checks.iter().map(|c| c.device.as_str()).collect();
    assert_eq!(
        devices,
        ["keris-ii-origin", "rog-omni", "harpe-ii-ace", "rog-speednova-8k"]
    );
}

/// The reporter's Harpe II Ace (#99) on its SpeedNova 8K: mouse 08.00.17 and receiver 09.00.10 are the published ones.
#[test]
fn harpe_ii_ace_and_its_speednova_are_up_to_date() {
    let (checks, _, _) = run_with("harpe-ii-ace", installed(Some("08.00.17"), Some("09.00.10")));
    let row = |id: &str| checks.iter().find(|c| c.device == id).unwrap();
    assert_eq!(row("harpe-ii-ace").published.as_deref(), Some("8.00.17"));
    assert_eq!(row("rog-speednova-8k").published.as_deref(), Some("9.00.10"));
    assert!(!row("harpe-ii-ace").update && !row("rog-speednova-8k").update);
}

/// A failed request is an error, not "nothing published".
#[test]
fn a_failed_request_is_an_error() {
    let registry = Registry::bundled().unwrap();
    let fetch = |_: &[u16]| Err("no network".to_owned());
    let result = check(&registry, &mut |_| Installed::default(), &fetch);
    assert_eq!(result, Err("no network".to_owned()));
}

/// A check that read a version is kept with its time; an update is notified once per published version.
#[test]
fn record_keeps_a_successful_check_and_notifies_once() {
    let (checks, _, _) = run(installed(Some("01.00.09"), Some("07.00.07")));
    let mut state = Map::new();
    let fresh = record(&mut state, 100.0, Some(&checks));
    assert_eq!(
        fresh.iter().map(|c| c.device.as_str()).collect::<Vec<_>>(),
        ["keris-ii-origin"]
    );
    assert_eq!(state["attempted"], json!(100.0));
    assert_eq!(state["checked"], json!(100.0));
    assert_eq!(state["checks"], json!(checks));
    assert_eq!(state["notified"], json!({"keris-ii-origin": "1.00.10"}));
    assert!(record(&mut state, 200.0, Some(&checks)).is_empty());
    assert_eq!(state["checked"], json!(200.0));
}

/// Nothing read (asleep) or a failed request: only the attempt is kept, so the next try waits an hour, not a day.
#[test]
fn record_keeps_only_the_attempt_when_nothing_was_read() {
    let (checks, _, _) = run(Installed::default());
    let mut state = Map::new();
    state.insert("checked".into(), json!(50.0));
    assert!(record(&mut state, 100.0, Some(&checks)).is_empty());
    assert_eq!(state["checked"], json!(50.0));
    assert!(state.get("checks").is_none());
    record(&mut state, 150.0, None);
    assert_eq!(state["attempted"], json!(150.0));
    assert_eq!(state["checked"], json!(50.0));
}

/// The daily check is on only when the file says `true` (off by default: it is a web request).
#[test]
fn daily_is_off_unless_set() {
    let state = |v: Value| v.as_object().cloned().unwrap();
    assert!(!daily(&Map::new()));
    assert!(!daily(&state(json!({"daily": 1}))));
    assert!(daily(&state(json!({"daily": true}))));
}
