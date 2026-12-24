//! The golden snapshots (tests/golden/): fixed vectors the Rust core must answer, command for command. They were
//! exported from the retired Python core; a deliberate behaviour change now edits them by hand in the same PR.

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

/// The models the snapshots were taken of (the tested ones); the models taken from other sources since are
/// checked by tests/registry.rs and tests/session.rs, not here.
const SNAPSHOT_MODELS: [&str; 2] = ["falchion-rx-lp", "keris-ii-origin"];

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
    let models: Vec<&str> = registry
        .devices()
        .iter()
        .map(|d| d.id())
        .filter(|id| SNAPSHOT_MODELS.contains(id))
        .collect();

    for (model, prefixes) in snapshot["confirmed_write_prefixes"].as_object().unwrap() {
        let caps = allowlist.capabilities(model).unwrap();
        let ours: Vec<String> = caps.sendable_prefixes().iter().map(|p| hex::format(p)).collect();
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
    let targets: Vec<Target> = targets
        .into_iter()
        .filter(|t| SNAPSHOT_MODELS.contains(&t.device.as_str()))
        .collect();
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

// --- builders, parses, changes (phase 2) ---------------------------------------------------------------------------

use squire_core::capabilities::kb_lighting::LightingOptions;
use squire_core::capabilities::{Change, DeviceCapabilities, Refused};
use squire_core::settings::{KeyboardSettings, MouseSettings, Settings};

fn protocol_json() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../protocol.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an int: {v}"))
}

fn opt_int(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}

/// A builder's result as the snapshot writes it: {"packets": [...]} or {"refused": message}.
fn outcome(result: Result<Vec<Vec<u8>>, Refused>) -> Value {
    match result {
        Ok(packets) => serde_json::json!({"packets": packets.iter().map(|p| hex::format(p)).collect::<Vec<_>>()}),
        Err(Refused(message)) => serde_json::json!({"refused": message}),
    }
}

/// The part of a row that is the result: packets or refused.
fn expected(row: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in ["packets", "refused"] {
        if let Some(v) = row.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    Value::Object(out)
}

fn one(result: Result<Vec<u8>, Refused>) -> Result<Vec<Vec<u8>>, Refused> {
    result.map(|p| vec![p])
}

/// builders.json: every builder's packets or refusal for the grid of inputs the snapshot holds.
#[test]
fn builders() {
    let (_, _, allowlist) = setup();
    let snapshot = golden("builders.json");
    let mut checked = 0;
    for (model, caps) in snapshot.as_object().unwrap() {
        let c = allowlist.capabilities(model).unwrap();
        for (cap, functions) in caps.as_object().unwrap() {
            for (function, rows) in functions.as_object().unwrap() {
                let at = format!("{model} {cap}.{function}");
                if cap == "per_key" {
                    per_key_rows(c, function, rows, &at);
                    checked += 1;
                    continue;
                }
                for row in rows.as_array().unwrap() {
                    let a = row.get("args").cloned().unwrap_or(Value::Null);
                    let got = match (cap.as_str(), function.as_str()) {
                        ("power", "command") => one(c.power().unwrap().command(opt_int(&a[0]), int(&a[1]))),
                        ("polling", "command") => one(c.polling().unwrap().command(int(&a[0]))),
                        ("sensor", "snapping_command") => {
                            one(c.sensor().unwrap().snapping_command(a[0].as_bool().unwrap()))
                        }
                        ("sensor", "tuning_command") => one(c.sensor().unwrap().tuning_command(int(&a[0]))),
                        ("dpi", "command") => one(c.dpi().unwrap().command(int(&a[0]), int(&a[1]), Some(s(&a[2])))),
                        ("dpi", "active_stage_command") => one(c.dpi().unwrap().active_stage_command(int(&a[0]))),
                        ("dpi", "stage_count_command") => one(c.dpi().unwrap().stage_count_command(int(&a[0]))),
                        ("led_zones", "command") => {
                            one(c.led_zones().unwrap().command(s(&a[0]), s(&a[1]), int(&a[2]), s(&a[3])))
                        }
                        ("surface", "liftoff_command") => {
                            one(c
                                .surface()
                                .unwrap()
                                .liftoff_command(a[0].as_str(), opt_int(&a[1]), a[2].as_str()))
                        }
                        ("surface", "surface_command") => {
                            one(c.surface().unwrap().surface_command(int(&a[0]), a[1].as_str()))
                        }
                        ("kb_sleep", "command") => one(c.kb_sleep().unwrap().command(opt_int(&a[0]))),
                        ("kb_warning", "command") => one(c.kb_warning().unwrap().command(int(&a[0]))),
                        ("kb_lighting", "value+packets") => {
                            lighting_row(c, row, &at);
                            continue;
                        }
                        _ => panic!("{at}: no mapping for this builder"),
                    };
                    assert_eq!(outcome(got), expected(row), "{at} {a}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 400, "only {checked} rows checked");
}

/// One kb_lighting row: value() normalises the options, packets() builds the chunks.
fn lighting_row(c: &DeviceCapabilities, row: &Value, at: &str) {
    let light = c.kb_lighting().unwrap();
    let kwargs = &row["kwargs"];
    let options: LightingOptions = serde_json::from_value(kwargs.clone()).unwrap();
    match light.value(s(&kwargs["effect"]), int(&kwargs["brightness"]), &options) {
        Err(Refused(message)) => assert_eq!(Some(message.as_str()), row["refused"].as_str(), "{at} {kwargs}"),
        Ok(value) => {
            assert!(
                row.get("refused").is_none(),
                "{at} {kwargs}: refused in Python, not here"
            );
            assert_eq!(
                serde_json::to_value(&value).unwrap(),
                row["value"],
                "{at} {kwargs}: value"
            );
            let packets = light.packets(&value);
            assert_eq!(
                outcome(packets),
                serde_json::json!({"packets": row["packets"]}),
                "{at} {kwargs}: packets"
            );
        }
    }
}

/// per_key: the key spec parser, packets for sets of keys, the key ids per layout.
fn per_key_rows(c: &DeviceCapabilities, function: &str, rows: &Value, at: &str) {
    let per_key = c.per_key().unwrap();
    match function {
        "keys_value" => {
            for row in rows.as_array().unwrap() {
                let spec = s(&row["spec"]);
                match per_key.keys_value(spec) {
                    Err(Refused(message)) => assert_eq!(Some(message.as_str()), row["refused"].as_str(), "{at} {spec}"),
                    Ok(keys) => {
                        let shown: serde_json::Map<String, Value> = keys
                            .iter()
                            .map(|(k, c)| (format!("{k:02x}"), Value::String(hex::format(c).replace(' ', ""))))
                            .collect();
                        assert_eq!(Value::Object(shown), row["keys"], "{at} {spec}");
                    }
                }
            }
        }
        "packets" => {
            let keys = per_key.keys();
            for row in rows.as_array().unwrap() {
                let set: &[u8] = match s(&row["keys"]) {
                    "one key" => &keys[..1],
                    "14 keys" => &keys[..14],
                    "15 keys" => &keys[..15],
                    "all keys" => keys,
                    other => panic!("{at}: unknown key set {other}"),
                };
                let colours = set.iter().map(|&k| (k, [0x12, 0x34, 0x56])).collect();
                assert_eq!(
                    outcome(Ok(per_key.packets(&colours))),
                    expected(row),
                    "{at} {}",
                    row["keys"]
                );
            }
        }
        _ => {
            for (iso, want) in rows.as_object().unwrap() {
                let iso = match iso.as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
                let ids: Vec<String> = per_key.key_ids(iso).iter().map(|k| format!("{k:02x}")).collect();
                assert_eq!(ids, strings(Some(want)), "{at} iso {iso:?}");
            }
        }
    }
}

/// Fresh settings of a model's kind.
fn fresh(c: &DeviceCapabilities, registry: &Registry) -> Settings {
    match registry.by_id(c.id()).unwrap().kind() {
        squire_core::registry::Kind::Mouse => Settings::Mouse(MouseSettings::new("", "")),
        squire_core::registry::Kind::Keyboard => Settings::Keyboard(KeyboardSettings::new("", "")),
    }
}

/// One reply parsed from its echo on.
fn parse_reply(c: &DeviceCapabilities, registry: &Registry, settings: &mut Settings, read: &str, reply: &str) {
    let device = registry.by_id(c.id()).unwrap();
    let data = hex::parse(reply).unwrap();
    let base = protocol::find_echo(&data, device.read(read).unwrap()).expect(reply);
    c.parse(settings, read, &data[base..]);
}

/// The settings the Omni captures show, read in the order a session reads them (the snapshots' *_before).
fn full_read(kind: &str, registry: &Registry, allowlist: &Allowlist) -> Settings {
    let p = protocol_json();
    let device = registry.devices().iter().find(|d| d.kind().as_str() == kind).unwrap();
    let c = allowlist.capabilities(device.id()).unwrap();
    let mut settings = fresh(c, registry);
    let rid = if kind == "mouse" { 3 } else { 2 };
    let vector = p["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["device"] == kind && v["report_id"] == rid)
        .unwrap();
    parse_reply(c, registry, &mut settings, "battery", s(&vector["reply"]));
    let captures: Vec<&Value> = if kind == "mouse" {
        p["mouse_settings"]["captures"].as_array().unwrap().iter().collect()
    } else {
        let all = p["keyboard_settings"]["captures"].as_array().unwrap();
        vec![&all[0], all.iter().find(|c| c["command"] == "layout").unwrap()]
    };
    for capture in captures {
        parse_reply(c, registry, &mut settings, s(&capture["command"]), s(&capture["reply"]));
    }
    settings
}

/// Whether `expect` is part of `actual`: every key of an object, recursively; anything else equal.
fn contains(actual: &Value, expect: &Value) -> bool {
    match (actual, expect) {
        (Value::Object(a), Value::Object(e)) => e.iter().all(|(k, v)| a.get(k).is_some_and(|x| contains(x, v))),
        _ => actual == expect,
    }
}

/// protocol.json `user_reports`: each reply a user posted parses, with the reporting model's own capabilities and
/// over the connection it came from, to what the user saw on the device.
#[test]
fn user_reports_parse_as_reported() {
    let (registry, _, allowlist) = setup();
    let p = protocol_json();
    let mut checked = 0;
    for (model, report) in p["user_reports"].as_object().unwrap() {
        if model.starts_with('_') {
            continue;
        }
        let c = allowlist.capabilities(model).unwrap();
        let device = registry.by_id(model).unwrap();
        for capture in report["captures"].as_array().unwrap() {
            let (read, expect) = (s(&capture["read"]), capture["expect"].as_object().unwrap());
            let mut reply = bytes(&capture["reply"]);
            reply.resize(reply.len().max(64), 0);
            let base = protocol::find_echo(&reply, device.read(read).unwrap()).expect(model);
            let mut rest = expect.clone();
            if read == "battery" {
                let battery = c.battery().unwrap();
                let (percent, charging) = battery.reading(&reply, base);
                assert_eq!(
                    percent.map(u64::from),
                    rest.remove("percent").and_then(|v| v.as_u64()),
                    "{model}"
                );
                assert_eq!(
                    Some(charging),
                    rest.remove("charging").and_then(|v| v.as_bool()),
                    "{model}"
                );
                let warning = rest.remove("low_warning").and_then(|v| v.as_u64());
                assert_eq!(battery.warning(&reply, base).map(u64::from), warning, "{model}");
            }
            let mut settings = Settings::new(device.kind(), "", s(&capture["connection"]));
            c.parse(&mut settings, read, &reply[base..]);
            let values = settings.values_json();
            assert!(
                contains(&values, &Value::Object(rest.clone())),
                "{model} {read}: {values} lacks {rest:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 7, "captures in user_reports");
}

/// parses.json: the battery reading of every vector, every settings reply into fresh settings, the full read.
#[test]
fn parses() {
    let (registry, _, allowlist) = setup();
    let snapshot = golden("parses.json");
    for row in snapshot["battery"].as_array().unwrap() {
        let c = allowlist.capabilities(s(&row["device"])).unwrap();
        let battery = c.battery().unwrap();
        let reply = bytes(&row["reply"]);
        let base = row["base"].as_u64().unwrap() as usize;
        let (percent, charging) = battery.reading(&reply, base);
        assert_eq!(percent.map(u64::from), row["percent"].as_u64(), "{}", row["reply"]);
        assert_eq!(charging, row["charging"].as_bool().unwrap(), "{}", row["reply"]);
        assert_eq!(
            battery.warning(&reply, base).map(u64::from),
            row["low_warning"].as_u64()
        );
    }
    for kind in ["mouse", "keyboard"] {
        for row in snapshot[kind].as_array().unwrap() {
            let c = allowlist.capabilities(s(&row["device"])).unwrap();
            let mut settings = fresh(c, &registry);
            parse_reply(c, &registry, &mut settings, s(&row["read"]), s(&row["reply"]));
            assert_eq!(
                settings.values_json().to_string(),
                row["settings"].to_string(),
                "{} {}",
                row["read"],
                row["reply"]
            );
        }
    }
    for (model, want) in snapshot["full_read"].as_object().unwrap() {
        let kind = registry.by_id(model).unwrap().kind().as_str();
        assert_eq!(
            full_read(kind, &registry, &allowlist).values_json().to_string(),
            want.to_string(),
            "{model}"
        );
    }
}

/// The edit of a changes.json case, by its name.
fn change_of(name: &str, mouse: &DeviceCapabilities, keyboard: &DeviceCapabilities) -> Change {
    let surface = mouse.surface().unwrap();
    let first_surface = surface.surfaces().iter().map(|(id, _)| i64::from(*id)).min().unwrap();
    let light = keyboard.kb_lighting().unwrap();
    let lighting = |effect: &str, brightness: i64, options: LightingOptions| {
        light
            .change(&light.value(effect, brightness, &options).unwrap())
            .unwrap()
    };
    let rgb = |c: &str| LightingOptions {
        color: Some(c.into()),
        ..Default::default()
    };
    let dpi = mouse.dpi().unwrap();
    match name {
        "power 5 min, 30 %" => mouse.power().unwrap().change(Some(5), 30),
        "power never, 10 %" => mouse.power().unwrap().change(None, 10),
        "polling 500 Hz" => mouse.polling().unwrap().change(500),
        "angle snapping on" => mouse.sensor().unwrap().snapping_change(true),
        "angle tuning -10" => mouse.sensor().unwrap().tuning_change(-10),
        "logo static 80 % green" => mouse.led_zones().unwrap().change("logo", "static", 80, "#00FF00"),
        "side off" => mouse.led_zones().unwrap().change("side", "off", 0, "#000000"),
        "wheel colour cycle" => mouse.led_zones().unwrap().change("wheel", "color-cycle", 60, "#ff0000"),
        "dpi stage 2 = 1600, colour kept" => dpi.change(2, 1600, None),
        "dpi stage 1 = 3200, blue" => dpi.change(1, 3200, Some("#0000FF")),
        "dpi stage 1 with X != Y" | "dpi not read" => dpi.change(1, 3200, None),
        "active stage 2 of 4" => dpi.active_stage_change(2),
        "active stage 3 of 2" => dpi.active_stage_change(3),
        "stage count 3, active 2" => dpi.stage_count_change(3),
        "stage count 1, active 2" => dpi.stage_count_change(1),
        n if n.starts_with("lift-off high") => surface.liftoff_change("high"),
        n if n.starts_with("surface ") => surface.surface_change(first_surface),
        "keyboard sleep 5 min" => keyboard.kb_sleep().unwrap().change(Some(5)),
        "keyboard warning never" => keyboard.kb_warning().unwrap().change(0),
        "keyboard static red" => Ok(lighting("static", 100, rgb("#ff0000"))),
        "keyboard rainbow" => Ok(lighting(
            "rainbow",
            80,
            LightingOptions {
                gradient: Some("sunset".into()),
                ..Default::default()
            },
        )),
        "keyboard off" => Ok(lighting("off", 100, LightingOptions::default())),
        "per-key colours" => {
            let per_key = keyboard.per_key().unwrap();
            Ok(per_key.change(&per_key.keys_value("01=ff0000,09=00ff00").unwrap()))
        }
        other => panic!("changes.json case {other:?} has no Rust counterpart"),
    }
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Cases whose `before` is the full read with some fields altered by the export script.
const ALTERED: &[&str] = &[
    "dpi stage 1 with X != Y",
    "dpi not read",
    "active stage 2 of 4",
    "active stage 3 of 2",
    "stage count 3, active 2",
    "stage count 1, active 2",
    "lift-off high, no surface",
    "lift-off high, preset surface",
    "lift-off high, unknown surface",
    "surface preset, keeps lift-off high",
    "surface over an unknown one",
];

/// changes.json: per edit the reads, extract() of the full read, the packets built on `before` (or the refusal),
/// and the read-back verdict for each answer.
#[test]
fn changes() {
    let (registry, _, allowlist) = setup();
    let snapshot = golden("changes.json");
    let mouse_id = registry
        .devices()
        .iter()
        .find(|d| d.kind().as_str() == "mouse")
        .unwrap()
        .id();
    let keyboard_id = registry
        .devices()
        .iter()
        .find(|d| d.kind().as_str() == "keyboard")
        .unwrap()
        .id();
    let mouse = allowlist.capabilities(mouse_id).unwrap();
    let keyboard = allowlist.capabilities(keyboard_id).unwrap();
    let full = [
        (mouse_id, full_read("mouse", &registry, &allowlist)),
        (keyboard_id, full_read("keyboard", &registry, &allowlist)),
    ];
    for row in snapshot["changes"].as_array().unwrap() {
        let name = s(&row["name"]);
        let change = change_of(name, mouse, keyboard);
        assert_eq!(change.reads(), strings(Some(&row["reads"])), "{name}: reads");
        let before = &row["before"];
        let settings = &full.iter().find(|(id, _)| *id == s(&row["device"])).unwrap().1;
        if !ALTERED.contains(&name) {
            assert_eq!(change.extract(settings), *before, "{name}: extract");
        }
        assert_eq!(outcome(change.commands(before)), expected(row), "{name}: packets");
        for (label, verdict) in row.get("read_back").and_then(Value::as_object).into_iter().flatten() {
            let after = &verdict["after"];
            assert_eq!(
                change.matches(after, before),
                verdict["matches"].as_bool().unwrap(),
                "{name}: read-back {label}"
            );
        }
    }
}

/// parses.json: BlueZ batteries and the firmware manifest, version comparison and display.
#[test]
fn bluez_and_firmware() {
    use squire_core::{bluez, firmware};
    let (registry, _, _) = setup();
    let snapshot = golden("parses.json");
    let p = protocol_json();
    let batteries = bluez::parse_bluez_objects(&p["bluetooth"]["bluez_linux"]["objects"], &registry);
    assert_eq!(serde_json::to_value(&batteries).unwrap(), snapshot["bluez"]);

    let f = &snapshot["firmware"];
    let parsed = firmware::parse_gearlink(&p["firmware"]["gearlink"]["answer"]).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), f["parse_gearlink"]);
    for row in f["is_newer (published, installed)"].as_array().unwrap() {
        let got = firmware::is_newer(row[0].as_str(), row[1].as_str());
        assert_eq!(got, row[2].as_bool().unwrap(), "is_newer({}, {})", row[0], row[1]);
    }
    for row in f["shown"].as_array().unwrap() {
        assert_eq!(firmware::shown(row[0].as_str(), "–"), s(&row[1]), "shown({})", row[0]);
    }
}

/// state.json: key presets (built-in, the file read and saved, what a preset sends), the remembered keyboard
/// lighting, and the low-battery notices step by step.
#[test]
fn state_files() {
    use squire_core::{battery, lighting_memory, presets};
    let (registry, _, allowlist) = setup();
    let snapshot = golden("state.json");
    let keyboard_id = registry
        .devices()
        .iter()
        .find(|d| d.kind().as_str() == "keyboard")
        .unwrap()
        .id();
    let caps = allowlist.capabilities(keyboard_id).unwrap();
    let per_key = caps.per_key().unwrap();
    let shown = |keys: &presets::KeyPreset| -> Value {
        Value::Object(
            keys.iter()
                .map(|(k, c)| (format!("{k:02x}"), Value::String(c.clone())))
                .collect(),
        )
    };
    let iso_of = |name: &str| match name {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };

    let k = &snapshot["key_presets"];
    for (iso, want) in k["builtin"].as_object().unwrap() {
        let built = presets::builtin_key_presets(per_key, iso_of(iso));
        let names: Vec<&str> = built.iter().map(|(n, _)| n.as_str()).collect();
        let want_names: Vec<&str> = want.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(names, want_names, "iso {iso}: preset order");
        for (name, keys) in &built {
            assert_eq!(shown(keys), want[name], "iso {iso}: {name}");
        }
    }
    for row in k["read"].as_array().unwrap() {
        let got = presets::key_presets(row["file"].as_str(), per_key);
        let got: serde_json::Map<String, Value> = got.iter().map(|(n, keys)| (n.clone(), shown(keys))).collect();
        assert_eq!(Value::Object(got), row["presets"], "read {}", row["file"]);
    }
    let first_file = k["read"][0]["file"].as_str();
    for row in k["save"].as_array().unwrap() {
        let keys = row["keys"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, c)| (u8::from_str_radix(id, 16).unwrap(), s(c).to_owned()))
            .collect();
        match presets::save_key_preset(first_file, s(&row["name"]), &keys, per_key) {
            Ok(text) => {
                let ours: Value = serde_json::from_str(&text).unwrap();
                let want: Value = serde_json::from_str(s(&row["file"])).unwrap();
                assert_eq!(ours, want, "save {}", row["name"]);
            }
            Err(Refused(message)) => {
                assert_eq!(Some(message.as_str()), row["refused"].as_str(), "save {}", row["name"])
            }
        }
    }
    for (layout, want) in k["colours"].as_object().unwrap() {
        let keys = [(0x01, "#ff0000".to_owned()), (0x12, "#00ff00".to_owned())]
            .into_iter()
            .collect();
        let colours = presets::key_preset_colours(&keys, per_key, Some(layout == "iso"));
        let got: serde_json::Map<String, Value> = colours
            .iter()
            .map(|(k, c)| (format!("{k:02x}"), Value::String(hex::format(c).replace(' ', ""))))
            .collect();
        assert_eq!(Value::Object(got), *want, "colours {layout}");
    }

    let light = caps.kb_lighting().unwrap();
    let m = &snapshot["lighting_memory"];
    for row in m["remembered"].as_array().unwrap() {
        let got = lighting_memory::remembered(
            row["file"].as_str(),
            row["profile"].as_i64(),
            row["effect"].as_str(),
            light,
        );
        assert_eq!(
            serde_json::to_value(&got).unwrap(),
            row["value"],
            "remembered {} {} in {}",
            row["profile"],
            row["effect"],
            row["file"]
        );
    }
    for row in m["remember"].as_array().unwrap() {
        let value = serde_json::from_value(row["value"].clone()).unwrap();
        let text = lighting_memory::remember(row["file"].as_str(), int(&row["profile"]), &value);
        let ours: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(ours, row["after"], "remember in {}", row["file"]);
    }

    let mut state = battery::Notified::new();
    for step in snapshot["low_battery"].as_array().unwrap() {
        let results: Vec<battery::Battery> = serde_json::from_value(step["results"].clone()).unwrap();
        let notices = battery::check_low_battery(&results, &mut state);
        let at = s(&step["step"]);
        let devices: Vec<&str> = notices.iter().map(|n| n.device.as_str()).collect();
        assert_eq!(devices, strings(Some(&step["notified"])), "{at}: notified");
        let texts: Vec<Value> = notices.iter().map(|n| serde_json::json!([n.title, n.body])).collect();
        assert_eq!(Value::Array(texts), step["notices"], "{at}: notices");
        let want = if step["state"].is_null() {
            serde_json::json!({})
        } else {
            step["state"].clone()
        };
        assert_eq!(serde_json::to_value(&state).unwrap(), want, "{at}: state");
    }
}

/// Every protocol.json write recorded with the builder that made it (`function`, `args`): the Rust builder gives
/// the same packet, and it passes the allowlist gate on the receiver.
#[test]
fn protocol_writes() {
    let (_, _, allowlist) = setup();
    let p = protocol_json();
    let (mouse_id, keyboard_id) = ("keris-ii-origin", "falchion-rx-lp");
    let mouse = allowlist.capabilities(mouse_id).unwrap();
    let keyboard = allowlist.capabilities(keyboard_id).unwrap();
    let mut writes = Vec::new();
    fn walk<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
        match node {
            Value::Object(map) if map.contains_key("function") => out.push(node),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    walk(&p, &mut writes);
    assert!(writes.len() >= 30, "only {} writes found", writes.len());
    for w in writes {
        let a = &w["args"];
        let name = s(&w["name"]);
        let (model, report_id, packets) = match s(&w["function"]) {
            "power_command" => (
                mouse_id,
                3,
                one(mouse.power().unwrap().command(opt_int(&a[0]), int(&a[1]))),
            ),
            "angle_snapping_command" => (
                mouse_id,
                3,
                one(mouse.sensor().unwrap().snapping_command(a[0].as_bool().unwrap())),
            ),
            "angle_tuning_command" => (mouse_id, 3, one(mouse.sensor().unwrap().tuning_command(int(&a[0])))),
            "liftoff_command" => (
                mouse_id,
                3,
                one(mouse
                    .surface()
                    .unwrap()
                    .liftoff_command(a[0].as_str(), opt_int(&a[1]), a[2].as_str())),
            ),
            "surface_command" => (
                mouse_id,
                3,
                one(mouse.surface().unwrap().surface_command(int(&a[0]), a[1].as_str())),
            ),
            "polling_command" => (mouse_id, 3, one(mouse.polling().unwrap().command(int(&a[0])))),
            "dpi_command" => (
                mouse_id,
                3,
                one(mouse.dpi().unwrap().command(int(&a[0]), int(&a[1]), Some(s(&a[2])))),
            ),
            "active_stage_command" => (mouse_id, 3, one(mouse.dpi().unwrap().active_stage_command(int(&a[0])))),
            "stage_count_command" => (mouse_id, 3, one(mouse.dpi().unwrap().stage_count_command(int(&a[0])))),
            "keyboard_sleep_command" => (
                keyboard_id,
                2,
                one(keyboard.kb_sleep().unwrap().command(opt_int(&a[0]))),
            ),
            "keyboard_warning_command" => (keyboard_id, 2, one(keyboard.kb_warning().unwrap().command(int(&a[0])))),
            "keyboard_light_command" | "keyboard_light_commands" => {
                // positional: effect, brightness, color, speed, gradient, direction; then keyword options
                let mut options: LightingOptions =
                    serde_json::from_value(w.get("kwargs").cloned().unwrap_or(serde_json::json!({}))).unwrap();
                let arg = |i: usize| a.get(i).and_then(Value::as_str).map(str::to_owned);
                options.color = a
                    .get(2)
                    .map_or(Some("#ffffff".into()), |c| c.as_str().map(str::to_owned));
                options.speed = arg(3);
                options.gradient = arg(4);
                options.direction = arg(5);
                let light = keyboard.kb_lighting().unwrap();
                let value = light.value(s(&a[0]), int(&a[1]), &options).unwrap();
                (keyboard_id, 2, light.packets(&value))
            }
            other => panic!("{name}: no Rust builder for {other}"),
        };
        let packets = packets.unwrap_or_else(|e| panic!("{name}: {e}"));
        let want: Vec<String> = match (w.get("packets"), w.get("packet")) {
            (Some(list), _) => strings(Some(list)),
            (None, Some(one)) => vec![s(one).to_owned()],
            _ => panic!("{name}: no packet"),
        };
        assert_eq!(packets.len(), want.len(), "{name}: number of packets");
        for (command, head) in packets.iter().zip(&want) {
            let packet = allowlist
                .packet(model, Some(report_id), command, 64, true)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let head = hex::parse(head).unwrap();
            assert_eq!(packet[..head.len()], head[..], "{name}");
            assert!(packet[head.len()..].iter().all(|&b| b == 0), "{name}: padding");
        }
    }
}

/// tests/golden/ui.json: what the Mac app's Swift tests take from the core (the model list, each model's options and
/// the `--demo` data from protocol.json), so they run without linking it. It must equal what the core gives;
/// `SQUIRE_WRITE_UI=1 cargo test -p squire-core --test golden` rewrites it after a deliberate change.
#[test]
fn ui_fixture() {
    use squire_core::api;
    use squire_core::session::Sessions;
    let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
    let parse = |text: String| -> Value { serde_json::from_str(&text).unwrap() };
    let protocol: Value = serde_json::from_str(
        &std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../protocol.json")).unwrap(),
    )
    .unwrap();
    let options: serde_json::Map<String, Value> = sessions
        .registry()
        .devices()
        .iter()
        .map(|d| (d.id().to_owned(), parse(api::options_with(&sessions, d.id()).unwrap())))
        .collect();
    let ours = serde_json::json!({
        "devices": parse(api::devices_with(&sessions).unwrap()),
        "options": options,
        "demo": parse(api::demo_with(&sessions, &protocol).unwrap()),
    });
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/golden/ui.json");
    if std::env::var_os("SQUIRE_WRITE_UI").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&ours).unwrap() + "\n").unwrap();
    }
    assert_eq!(
        ours,
        golden("ui.json"),
        "tests/golden/ui.json is out of date (SQUIRE_WRITE_UI=1 rewrites it)"
    );
}
