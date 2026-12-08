//! The golden snapshots (tests/golden/, written by tools/export_golden.py from the Python core): the Rust core
//! must give the same answers, command for command.

use std::path::PathBuf;

use serde_json::Value;
use squire_core::allowlist::Allowlist;
use squire_core::hex;
use squire_core::protocol;
use squire_core::registry::Registry;
use squire_core::routes::{build_targets, Target};

fn golden(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/golden")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    hex::parse(value.as_str().unwrap()).unwrap()
}

fn setup() -> (Registry, Vec<Target>, Allowlist) {
    let registry = Registry::bundled().unwrap();
    let targets = build_targets(&registry);
    let allowlist = Allowlist::new(&registry, &targets).unwrap();
    (registry, targets, allowlist)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

/// A JSON object of model id -> value, in model order, as the snapshot writes it.
fn per_model<T>(models: &[&str], value: impl Fn(&str) -> Option<T>) -> serde_json::Map<String, Value>
where
    T: Into<Value>,
{
    models
        .iter()
        .filter_map(|m| value(m).map(|v| (m.to_string(), v.into())))
        .collect()
}

/// Every command of allowlist.json: the models that accept it as a read / write, the capability owning it, its
/// echo length and the acknowledgement of a write that is not echoed.
#[test]
fn allowlist() {
    let (registry, _, allowlist) = setup();
    let snapshot = golden("allowlist.json");
    let models: Vec<&str> = registry.devices().iter().map(|d| d.id()).collect();

    for (model, prefixes) in snapshot["confirmed_write_prefixes"].as_object().unwrap() {
        let caps = allowlist.capabilities(model).unwrap();
        let ours: Vec<String> = caps.confirmed_prefixes().iter().map(|p| hex::format(p)).collect();
        assert_eq!(ours, strings(Some(prefixes)), "{model}: confirmed prefixes");
        let save = caps.save_command().map(hex::format).unwrap_or_default();
        assert_eq!(save, snapshot["save_command"][model].as_str().unwrap(), "{model}: save");
    }

    let rows = snapshot["commands"].as_array().unwrap();
    assert!(rows.len() > 1000, "the snapshot has every command");
    for row in rows {
        let command = bytes(&row["command"]);
        let shown = row["command"].as_str().unwrap();
        let reads: Vec<String> = models
            .iter()
            .filter(|m| allowlist.is_allowed_read(&command, m))
            .map(|m| m.to_string())
            .collect();
        assert_eq!(reads, strings(row.get("read")), "{shown}: read");
        let writes: Vec<String> = models
            .iter()
            .filter(|m| allowlist.is_allowed_write(&command, m))
            .map(|m| m.to_string())
            .collect();
        assert_eq!(writes, strings(row.get("write")), "{shown}: write");

        let owner = per_model(&models, |m| {
            let caps = allowlist.capabilities(m)?;
            caps.owner_of(&command).map(|c| c.name())
        });
        let want = row.get("owner").cloned().unwrap_or(Value::Object(Default::default()));
        assert_eq!(Value::Object(owner), want, "{shown}: owner");

        let echo = per_model(&models, |m| {
            let accepted = reads.iter().chain(&writes).any(|x| x == m);
            accepted.then(|| registry.by_id(m).unwrap().echo_length(&command))
        });
        let want = row.get("echo").cloned().unwrap_or(Value::Object(Default::default()));
        assert_eq!(Value::Object(echo), want, "{shown}: echo");

        let reply = per_model(&models, |m| {
            allowlist
                .capabilities(m)?
                .reply_expected(&command)
                .map(|r| hex::format(&r))
        });
        let want = row.get("reply").cloned().unwrap_or(Value::Object(Default::default()));
        assert_eq!(Value::Object(reply), want, "{shown}: reply");
    }
}

/// framing.json: the Targets, the packet per route and length, refused packets with their message, and the echo
/// search and error detection on every captured reply.
#[test]
fn framing() {
    let (_, targets, allowlist) = setup();
    let snapshot = golden("framing.json");
    let want = snapshot["targets"].as_array().unwrap();
    assert_eq!(targets.len(), want.len(), "number of targets");

    for (t, w) in targets.iter().zip(want) {
        let at = format!("{} {}", t.device, t.connection.as_str());
        assert_eq!(t.device, w["device"].as_str().unwrap());
        assert_eq!(t.connection.as_str(), w["connection"].as_str().unwrap(), "{at}");
        assert_eq!(format!("{:04x}", t.pid), w["pid"].as_str().unwrap(), "{at}: pid");
        assert_eq!(t.interface.map(u64::from), w["interface"].as_u64(), "{at}: interface");
        assert_eq!(t.report_id.map(u64::from), w["report_id"].as_u64(), "{at}: report id");
        let lengths: Vec<u64> = w["report_lens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(
            t.report_lengths.iter().map(|&n| n as u64).collect::<Vec<_>>(),
            lengths,
            "{at}"
        );
        assert_eq!(hex::format(&t.query), w["query"].as_str().unwrap(), "{at}: query");
        assert_eq!(t.kind.as_str(), w["kind"].as_str().unwrap(), "{at}: kind");

        for p in w["packets"].as_array().unwrap() {
            let length = p["length"].as_u64().unwrap() as usize;
            let write = p["write"].as_bool().unwrap();
            let packet = allowlist
                .packet(&t.device, t.report_id, &bytes(&p["command"]), length, write)
                .unwrap_or_else(|e| panic!("{at}: {} refused: {e}", p["command"]));
            assert_eq!(hex::format(&packet), p["packet"].as_str().unwrap(), "{at}");
        }
        for r in w["refusals"].as_array().unwrap() {
            let report_id = r["report_id"].as_u64().map(|id| id as u8);
            let write = r["write"].as_bool().unwrap();
            let got = allowlist.packet(&t.device, report_id, &bytes(&r["command"]), t.report_lengths[0], write);
            let message = got.expect_err(r["why"].as_str().unwrap()).0;
            assert_eq!(message, r["refused"].as_str().unwrap(), "{at}: {}", r["why"]);
        }
    }

    for e in snapshot["echo"].as_array().unwrap() {
        let reply = bytes(&e["reply"]);
        let query = bytes(&e["query"]);
        let report_id = e["report_id"].as_u64().map(|id| id as u8);
        let shown = e["reply"].as_str().unwrap();
        assert_eq!(
            protocol::find_echo(&reply, &query).map(|b| b as u64),
            e["find_echo"].as_u64(),
            "{shown}: find_echo"
        );
        assert_eq!(
            protocol::is_error(&reply, report_id),
            e["is_error"].as_bool().unwrap(),
            "{shown}: is_error"
        );
    }
}
