//! devices.json: the checker accepts the real file and refuses broken ones; the model, the targets and the
//! allowlist come from it.

use serde_json::{json, Value};
use squire_core::allowlist::Allowlist;
use squire_core::capabilities::{Capability, DeviceCapabilities};
use squire_core::hex;
use squire_core::registry::{check, Connection, Kind, Registry, BUNDLED};
use squire_core::routes::build_targets;

const KB: &str = "falchion-rx-lp";
const MS: &str = "keris-ii-origin";

fn data() -> Value {
    serde_json::from_str(BUNDLED).unwrap()
}

fn device<'a>(data: &'a mut Value, kind: &str) -> &'a mut Value {
    data["devices"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["kind"] == kind)
        .unwrap()
}

fn command<'a>(data: &'a mut Value, kind: &str, name: &str) -> &'a mut Value {
    device(data, kind)["commands"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["name"] == name)
        .unwrap()
}

fn caps<'a>(data: &'a mut Value, kind: &str, name: &str) -> &'a mut Value {
    &mut device(data, kind)["capabilities"][name]
}

fn h(text: &str) -> Vec<u8> {
    hex::parse(text).unwrap()
}

#[track_caller]
fn assert_problem(data: &Value, fragment: &str) {
    let problems = check(data);
    assert!(
        problems.iter().any(|p| p.contains(fragment)),
        "{fragment:?} not in {problems:?}"
    );
}

/// Applies `edit` to a copy of the real file and expects a problem containing `fragment`.
#[track_caller]
fn broken(edit: impl FnOnce(&mut Value), fragment: &str) {
    let mut d = data();
    edit(&mut d);
    assert_problem(&d, fragment);
}

// --- checker ----------------------------------------------------------------------------------------------------

/// The real file passes, and its models load in file order: the tested ones first, then the ones from a source
/// (G-Helper, ASUS Gear Link's web page), whose every command names it and is untested, or confirmed by a user's
/// report.
#[test]
fn devices_json_is_valid() {
    assert_eq!(check(&data()), Vec::<String>::new());
    let registry = Registry::bundled().unwrap();
    let ids: Vec<&str> = registry.devices().iter().map(|d| d.id()).collect();
    assert_eq!(ids[..2], [KB, MS]);
    for d in &registry.devices()[2..] {
        assert!(
            d.commands()
                .iter()
                .all(|c| matches!(c.source(), Some("g-helper" | "gear-link"))
                    && (c.is_untested() || (c.is_confirmed() && c.confirmed_by().is_some()))),
            "{}",
            d.id()
        );
    }
}

/// Loading reports every problem at once, not only the first.
#[test]
fn load_lists_every_problem() {
    let mut d = data();
    d["vendor_id"] = json!("B05");
    device(&mut d, "mouse")["kind"] = json!("trackball");
    let error = Registry::from_value(d).unwrap_err();
    assert_eq!(error.problems.len(), 2, "{:?}", error.problems);
    assert!(error.to_string().starts_with("devices.json: "));
}

/// An unknown key is refused by the typed model even where the checker does not look.
#[test]
fn unknown_keys_are_refused() {
    let mut d = data();
    command(&mut d, "mouse", "battery")["timeout"] = json!(5);
    assert_eq!(check(&d), Vec::<String>::new(), "the checker does not know every key");
    let error = Registry::from_value(d).unwrap_err();
    assert!(error.problems[0].contains("timeout"), "{:?}", error.problems);
}

/// firmware_updates: a known source, the device's own cable pid, a known receiver, nothing else.
#[test]
fn firmware_updates() {
    let registry = Registry::bundled().unwrap();
    let updates = registry.by_id(MS).unwrap().firmware_updates().unwrap();
    assert_eq!((updates.pid(), updates.receiver()), (0x1c0c, Some("rog-omni")));
    for (key, value, fragment) in [
        ("source", "armoury-crate", "is not one of ('gearlink',)"),
        ("pid", "1b04", "is not this device's cable pid"),
        ("receiver", "rog-booster", "no receiver 'rog-booster'"),
        ("url", "https://example.org", "unknown key 'url'"),
    ] {
        broken(|d| device(d, "mouse")["firmware_updates"][key] = json!(value), fragment);
    }
}

/// An echo length longer than the read it belongs to, or below 2.
#[test]
fn echo_must_fit() {
    broken(
        |d| command(d, "mouse", "led_wheel")["echo"] = json!(4),
        "longer than the read",
    );
    broken(
        |d| command(d, "keyboard", "lighting")["echo"] = json!(1),
        "outside 2..63",
    );
}

/// A string or a bool is not a number, and the path names the field.
#[test]
fn wrong_types() {
    broken(
        |d| caps(d, "mouse", "dpi")["stages"] = json!("4"),
        "dpi.stages: '4' is not int",
    );
    broken(
        |d| caps(d, "mouse", "dpi")["stages"] = json!(true),
        "dpi.stages: True is not int",
    );
    broken(
        |d| caps(d, "keyboard", "battery")["percent"] = json!([10, "5"]),
        "percent[1]",
    );
}

/// Hex fields have exactly one spelling.
#[test]
fn hex_formats() {
    broken(
        |d| device(d, "keyboard")["routes"][1]["pid"] = json!("0x1b04"),
        "routes[1].pid",
    );
    broken(|d| command(d, "mouse", "battery")["bytes"] = json!("1207"), "bytes");
}

/// Ranges, step multiples, gradient stops, key ids and reply offsets that do not fit.
#[test]
fn ranges() {
    broken(|d| caps(d, "mouse", "dpi")["min"] = json!(125), "multiples of step");
    broken(
        |d| caps(d, "keyboard", "kb_lighting")["gradients"][0]["stops"] = json!([[14, "ff0029"]]),
        "1 stops, not 2..7",
    );
    broken(
        |d| caps(d, "keyboard", "kb_lighting")["gradients"][2]["stops"][1][0] = json!(10),
        "positions must rise",
    );
    broken(
        |d| caps(d, "keyboard", "per_key")["layouts"]["iso"][0][0] = json!("00"),
        "key id 00 is outside the 15 columns",
    );
    broken(
        |d| caps(d, "mouse", "profile")["firmware"]["omni"] = json!(62),
        "profile.firmware.omni",
    );
    broken(
        |d| caps(d, "mouse", "profile")["firmware"]["bluetooth"] = json!(4),
        "unknown connection 'bluetooth'",
    );
    broken(
        |d| caps(d, "keyboard", "kb_profile")["profile_base"] = json!(2),
        "kb_profile.profile_base",
    );
    broken(
        |d| caps(d, "mouse", "dpi")["offsets"]["dpi_xy"] = json!(49),
        "dpi.offsets.dpi_xy",
    );
    broken(
        |d| caps(d, "mouse", "sensor")["offsets"]["debounce_ms"] = json!(14),
        "unknown offset 'debounce_ms'",
    );
    broken(
        |d| {
            caps(d, "mouse", "surface")["offsets"]
                .as_object_mut()
                .unwrap()
                .remove("params");
        },
        "missing 'params'",
    );
}

/// Pids, model ids, reads and surface ids are unique.
#[test]
fn unique_pids_ids_and_commands() {
    broken(
        |d| device(d, "mouse")["routes"][1]["pid"] = json!("1b04"),
        "duplicate pid '1b04'",
    );
    broken(|d| device(d, "mouse")["id"] = json!(KB), "duplicate id");
    broken(
        |d| {
            let again = json!({"name": "again", "bytes": "12 07", "status": "confirmed", "approved": "2026-11-27"});
            device(d, "mouse")["commands"].as_array_mut().unwrap().push(again);
        },
        "duplicate read '12 07'",
    );
    broken(
        |d| caps(d, "mouse", "surface")["surfaces"][1]["id"] = json!("00"),
        "duplicate id '00'",
    );
}

/// Removing any key of any capability is a problem.
#[test]
fn every_capability_has_its_parameters() {
    let real = data();
    for kind in ["keyboard", "mouse"] {
        let d = real["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["kind"] == kind)
            .unwrap();
        for (name, cap) in d["capabilities"].as_object().unwrap() {
            for key in cap.as_object().unwrap().keys() {
                let mut d = data();
                caps(&mut d, kind, name).as_object_mut().unwrap().remove(key);
                assert_ne!(check(&d), Vec::<String>::new(), "{kind} {name} without {key}");
            }
        }
    }
}

/// An unknown capability, and a device without a battery.
#[test]
fn unknown_capability_and_no_battery() {
    broken(
        |d| device(d, "mouse")["capabilities"]["teleport"] = json!({}),
        "unknown capability 'teleport'",
    );
    broken(
        |d| {
            device(d, "mouse")["capabilities"]
                .as_object_mut()
                .unwrap()
                .remove("battery");
        },
        "needs 'battery'",
    );
}

/// Names that point elsewhere must exist and be of the right shape.
#[test]
fn references() {
    broken(
        |d| device(d, "mouse")["routes"][0]["receiver"] = json!("other-dongle"),
        "no receiver 'other-dongle'",
    );
    broken(
        |d| caps(d, "mouse", "led_zones")["write"] = json!("led_logo"),
        "command 'led_logo' is not a write",
    );
    broken(
        |d| caps(d, "keyboard", "kb_lighting")["directions"][0]["effect"] = json!("lava"),
        "no effect 'lava'",
    );
}

/// A read is a get request (12 xx); a write never is.
#[test]
fn reads_are_get_requests_and_writes_are_not() {
    broken(
        |d| command(d, "keyboard", "layout")["bytes"] = json!("50 02"),
        "get request",
    );
    broken(
        |d| command(d, "keyboard", "save")["prefixes"] = json!(["12 01"]),
        "not a write",
    );
}

/// A confirmed command carries its approval date, and the status is one of two.
#[test]
fn confirmed_commands_need_an_approval_date() {
    broken(
        |d| {
            command(d, "mouse", "led").as_object_mut().unwrap().remove("approved");
        },
        "missing 'approved'",
    );
    broken(
        |d| command(d, "mouse", "led")["status"] = json!("maybe"),
        "'maybe' is not one of ('confirmed', 'untested', 'unconfirmed')",
    );
}

/// The checker does not stop at a top level that is not an object.
#[test]
fn top_level() {
    assert_eq!(check(&json!([])), ["top level is not an object"]);
    assert_problem(&json!({"schema": 2}), "Squire reads schema 1");
}

// --- model ------------------------------------------------------------------------------------------------------

/// How much of a command its reply echoes: whole reads, 2 bytes of a write, 4 for lighting.
#[test]
fn echo_lengths() {
    let registry = Registry::bundled().unwrap();
    let (kb, mouse) = (registry.by_id(KB).unwrap(), registry.by_id(MS).unwrap());
    let lengths = |cmds: &[&str]| cmds.iter().map(|c| mouse.echo_length(&h(c))).collect::<Vec<_>>();
    assert_eq!(
        lengths(&["12 07", "12 00", "12 04 02", "12 03 01", "12 06"]),
        [2, 2, 3, 3, 2]
    );
    assert_eq!(
        lengths(&["51 28 01 00 00 64 ff 00 00", "51 31 04 00 03", "50 03"]),
        [2, 2, 2]
    );
    assert_eq!(
        kb.echo_length(&h("51 2c 04 02 3e 64 00 00 02")),
        4,
        "lighting: effect + chunk index"
    );
    assert_eq!(kb.echo_length(&h("51 38 00 00 02")), 2);
    assert_eq!(kb.echo_length(&h("12 12")), 2);
}

/// An unconfirmed read is not on the read list, an unconfirmed write prefix not on the write list.
#[test]
fn unconfirmed_commands_are_not_sent() {
    let mut d = data();
    command(&mut d, "mouse", "liftoff")["status"] = json!("unconfirmed");
    command(&mut d, "mouse", "polling")["status"] = json!("unconfirmed");
    let registry = Registry::from_value(d).unwrap();
    let mouse = registry.by_id(MS).unwrap();
    let names = |confirmed_only| {
        mouse
            .reads(confirmed_only)
            .into_iter()
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    assert!(!names(true).contains(&"liftoff"));
    assert!(names(false).contains(&"liftoff"));
    assert!(!mouse.confirmed_write_prefixes().contains(&h("51 31 04")));
}

/// The same bytes are refused once the model no longer marks their prefix confirmed; the rest is unaffected.
#[test]
fn write_must_have_a_confirmed_prefix() {
    let polling_500 = h("51 31 04 00 02");
    let real = Registry::bundled().unwrap();
    assert!(DeviceCapabilities::new(real.by_id(MS).unwrap())
        .unwrap()
        .is_allowed_write(&polling_500));
    let mut d = data();
    command(&mut d, "mouse", "polling")["status"] = json!("unconfirmed");
    let registry = Registry::from_value(d).unwrap();
    let caps = DeviceCapabilities::new(registry.by_id(MS).unwrap()).unwrap();
    assert!(!caps.is_allowed_write(&polling_500));
    assert!(caps.is_allowed_write(&h("51 31 06 00 01")), "angle snapping on");
}

/// Every confirmed prefix belongs to a capability, and writes go to the capability with the longest prefix.
#[test]
fn allowlist_is_the_capabilities() {
    let registry = Registry::bundled().unwrap();
    for device in registry.devices() {
        let caps = DeviceCapabilities::new(device).unwrap();
        for prefix in caps.sendable_prefixes() {
            assert!(
                caps.owner_of(prefix).is_some(),
                "{} {}",
                device.id(),
                hex::format(prefix)
            );
        }
    }
    let mouse = DeviceCapabilities::new(registry.by_id(MS).unwrap()).unwrap();
    let keyboard = DeviceCapabilities::new(registry.by_id(KB).unwrap()).unwrap();
    let owner = |command: &str| mouse.owner_of(&h(command)).map(|c| c.name());
    assert_eq!(owner("51 31 04 00 02"), Some("polling"));
    assert_eq!(
        owner("51 31 01 00 0f 00 ff 00 00"),
        Some("dpi"),
        "stage 2: 800 DPI, red"
    );
    assert_eq!(owner("51 31 0b 00 05 00"), Some("sensor"), "angle tuning +5");
    assert!(keyboard.owner_of(&h("51 31 04 00 02")).is_none());
    assert_eq!(mouse.save_command(), Some(&h("50 03")[..]));
    assert_eq!(keyboard.save_command(), Some(&h("50 55")[..]));
}

/// Never the profile switch (50 02) and never debounce (51 31 05), for any model.
#[test]
fn never_switch_profile_or_debounce() {
    let registry = Registry::bundled().unwrap();
    for device in registry.devices() {
        let caps = DeviceCapabilities::new(device).unwrap();
        let switch = h("50 02");
        assert!(!caps
            .sendable_prefixes()
            .iter()
            .any(|p| switch.starts_with(p) || p.starts_with(&switch)));
        assert!(!caps.is_allowed_write(&switch));
    }
    let mouse = DeviceCapabilities::new(registry.by_id(MS).unwrap()).unwrap();
    assert!(!mouse.is_allowed_write(&h("51 31 05 00 01")));
}

/// Routes are tried receiver, cable, Bluetooth; a receiver route carries the receiver's pid, interface, lengths.
#[test]
fn routes_in_priority_order() {
    let registry = Registry::bundled().unwrap();
    let mouse = registry.by_id(MS).unwrap();
    let order: Vec<Connection> = mouse.routes().iter().map(|r| r.connection).collect();
    assert_eq!(order, [Connection::Omni, Connection::Wired, Connection::Bluetooth]);
    let omni = &mouse.routes()[0];
    assert_eq!(
        (omni.pid, omni.interface, omni.report_lengths.clone()),
        (0x1ace, Some(2), vec![64])
    );
}

/// The HID targets: receiver first, then cable, with pid, report ID, battery read, lengths and interface.
#[test]
fn targets_unchanged() {
    let registry = Registry::bundled().unwrap();
    let targets: Vec<_> = build_targets(&registry)
        .into_iter()
        .filter(|t| [KB, MS].contains(&t.device.as_str()))
        .map(|t| {
            (
                t.device,
                t.kind,
                t.name,
                t.pid,
                t.report_id,
                hex::format(&t.query),
                t.report_lengths,
                t.connection,
                t.interface,
            )
        })
        .collect();
    let omni = Connection::Omni;
    let wired = Connection::Wired;
    let (kb, ms) = (KB.to_owned(), MS.to_owned());
    let (falchion, keris) = ("ROG Falchion RX LP".to_owned(), "ROG Keris II Origin".to_owned());
    assert_eq!(
        targets,
        [
            (
                kb.clone(),
                Kind::Keyboard,
                falchion.clone(),
                0x1ace,
                Some(2),
                "12 01".into(),
                vec![64],
                omni,
                Some(2)
            ),
            (
                ms.clone(),
                Kind::Mouse,
                keris.clone(),
                0x1ace,
                Some(3),
                "12 07".into(),
                vec![64],
                omni,
                Some(2)
            ),
            (
                kb,
                Kind::Keyboard,
                falchion,
                0x1b04,
                None,
                "12 01".into(),
                vec![65],
                wired,
                Some(1)
            ),
            (
                ms,
                Kind::Mouse,
                keris,
                0x1c0c,
                None,
                "12 07".into(),
                vec![65, 64],
                wired,
                Some(0)
            ),
        ]
    );
}

/// The Bluetooth routes carry their own pids (BlueZ and IOKit find the devices by them).
#[test]
fn bluetooth_pids() {
    let registry = Registry::bundled().unwrap();
    let pids: Vec<(u16, &str)> = registry
        .devices()
        .iter()
        .filter_map(|d| Some((d.route(Connection::Bluetooth)?.pid, d.id())))
        .collect();
    assert_eq!(pids, [(0x1b08, KB), (0x1c0f, MS), (0x1c6c, "harpe-ii-ace")]);
}

// --- the gate ---------------------------------------------------------------------------------------------------

/// A read sent as a write and a write sent as a read are both refused; a mouse write never reaches the keyboard.
#[test]
fn reads_and_writes_do_not_cross() {
    let registry = Registry::bundled().unwrap();
    let gate = Allowlist::new(&registry, &build_targets(&registry)).unwrap();
    let led = h("51 28 00 00 00 64 ff 00 00 00 00 00");
    assert!(gate.packet(MS, Some(3), &led, 64, true).is_ok());
    assert!(
        gate.packet(MS, Some(3), &led, 64, false).is_err(),
        "a write on the read path"
    );
    assert!(
        gate.packet(MS, Some(3), &h("12 07"), 64, true).is_err(),
        "a read on the write path"
    );
    assert!(
        gate.packet(KB, Some(2), &led, 64, true).is_err(),
        "a mouse write to the keyboard"
    );
    assert_eq!(
        gate.packet("nope", None, &h("12 07"), 65, false).unwrap_err().0,
        "unknown device 'nope'"
    );
}

/// Capabilities keep the order of the file (it decides prefix ties and which save command counts).
#[test]
fn capabilities_in_file_order() {
    let registry = Registry::bundled().unwrap();
    for device in registry.devices() {
        let names: Vec<&str> = device.capabilities().iter().map(|c| c.name()).collect();
        let mut positions: Vec<usize> = names
            .iter()
            .map(|n| BUNDLED.find(&format!("\"{n}\": {{")).unwrap())
            .collect();
        let in_text = positions.clone();
        positions.sort();
        assert_eq!(in_text, positions, "{}: {names:?}", device.id());
    }
}

// --- untested commands -------------------------------------------------------------------------------------------

/// An untested command names its source; confirmed_by is an issue number.
#[test]
fn untested_commands_name_their_source() {
    broken(
        |d| command(d, "mouse", "led")["status"] = json!("untested"),
        "missing 'source'",
    );
    let mut d = data();
    let led = command(&mut d, "mouse", "led");
    led["status"] = json!("untested");
    led["source"] = json!("g-helper");
    assert_eq!(check(&d), Vec::<String>::new());
    broken(
        |d| command(d, "mouse", "led")["confirmed_by"] = json!("123"),
        "confirmed_by",
    );
    let mut d = data();
    command(&mut d, "mouse", "led")["confirmed_by"] = json!("#123");
    assert_eq!(check(&d), Vec::<String>::new());
}

/// Untested reads and writes are sendable: the capabilities build them; confirmed stays confirmed.
#[test]
fn untested_commands_are_sendable() {
    let mut d = data();
    for name in ["led", "led_logo"] {
        let c = command(&mut d, "mouse", name);
        c["status"] = json!("untested");
        c["source"] = json!("g-helper");
    }
    let registry = Registry::from_value(d).unwrap();
    let mouse = registry.by_id(MS).unwrap();
    assert!(mouse.reads(true).iter().any(|(name, _)| *name == "led_logo"));
    assert!(mouse.sendable_write_prefixes().contains(&h("51 28")));
    assert!(!mouse.confirmed_write_prefixes().contains(&h("51 28")));
    assert!(mouse.is_untested(&h("51 28 00 00 00 64 ff 00 00 00 00 00")));
    assert!(mouse.is_untested(&h("12 03 00")));
    assert!(!mouse.is_untested(&h("12 03 01")));
    assert!(!mouse.is_untested(&h("51 31 04 00 03")));
    assert!(mouse.has_untested());
    assert!(!registry.by_id(KB).unwrap().has_untested());
    let caps = DeviceCapabilities::new(mouse).unwrap();
    assert!(caps.is_allowed_write(&h("51 28 00 00 00 64 ff 00 00 00 00 00")));
}

// --- receiver pair list -------------------------------------------------------------------------------------------

/// A receiver's pair list: hex bytes, its report ID, a status with an approval date. With one, every route through
/// the receiver names its paired pid, once per receiver; other routes have none.
#[test]
fn pair_list_and_paired_pids() {
    broken(
        |d| d["receivers"][0]["pair_list"]["bytes"] = json!("a0 0"),
        "pair_list.bytes",
    );
    broken(
        |d| d["receivers"][0]["pair_list"]["report_id"] = json!("1"),
        "pair_list.report_id",
    );
    broken(
        |d| d["receivers"][0]["pair_list"]["status"] = json!("maybe"),
        "pair_list.status",
    );
    broken(
        |d| {
            d["receivers"][0]["pair_list"]
                .as_object_mut()
                .unwrap()
                .remove("approved");
        },
        "pair_list: missing 'approved'",
    );
    broken(
        |d| {
            device(d, "mouse")["routes"][0]
                .as_object_mut()
                .unwrap()
                .remove("paired_pids");
        },
        "paired_pids",
    );
    broken(
        |d| device(d, "mouse")["routes"][0]["paired_pids"] = json!(["1b06"]),
        "paired pid of one receiver",
    );
    broken(
        |d| device(d, "mouse")["routes"][1]["paired_pids"] = json!(["1c0e"]),
        "belong to a receiver route",
    );
    broken(
        |d| device(d, "mouse")["routes"][0]["paired_pids"] = json!(["1c0"]),
        "is not a pid",
    );
    broken(
        |d| {
            d["receivers"][0].as_object_mut().unwrap().remove("pair_list");
        },
        "the receiver has no pair_list",
    );
}

#[test]
fn paired_pids_reach_the_targets() {
    let registry = Registry::bundled().unwrap();
    let omni: Vec<_> = build_targets(&registry)
        .into_iter()
        .filter(|t| t.connection == Connection::Omni && [KB, MS].contains(&t.device.as_str()))
        .map(|t| (t.device, t.receiver, t.paired_pids))
        .collect();
    let omni_id = Some("rog-omni".to_owned());
    assert_eq!(
        omni,
        [
            (KB.to_owned(), omni_id.clone(), vec![0x1b06]),
            (MS.to_owned(), omni_id, vec![0x1c0e])
        ]
    );
    let list = registry.receiver("rog-omni").unwrap().pair_list().unwrap();
    assert_eq!((list.bytes(), list.report_id()), (&h("a0 00 00")[..], 0x01));
}

/// The receiver's gate frames only its confirmed read, only with its report ID; devices cannot send it.
#[test]
fn receiver_gate() {
    let registry = Registry::bundled().unwrap();
    let gate = Allowlist::new(&registry, &build_targets(&registry)).unwrap();
    let list = h("a0 00 00");
    let packet = gate.receiver_packet("rog-omni", Some(1), &list, 64).unwrap();
    assert_eq!(&packet[..4], &h("01 a0 00 00")[..]);
    assert_eq!(packet.len(), 64);
    assert!(
        gate.receiver_packet("rog-omni", Some(3), &list, 64).is_err(),
        "a device's report ID"
    );
    assert!(
        gate.receiver_packet("rog-omni", Some(1), &h("a0 00 01"), 64).is_err(),
        "other bytes"
    );
    assert!(
        gate.receiver_packet("rog-omni", Some(1), &h("12 07"), 64).is_err(),
        "a device read"
    );
    assert!(gate.receiver_packet("nope", Some(1), &list, 64).is_err());
    assert!(gate.packet(MS, Some(3), &list, 64, false).is_err(), "not a mouse read");
    // an unconfirmed pair list is never sent
    let mut d = data();
    d["receivers"][0]["pair_list"]["status"] = json!("unconfirmed");
    let registry = Registry::from_value(d).unwrap();
    let gate = Allowlist::new(&registry, &build_targets(&registry)).unwrap();
    assert!(gate.pair_list("rog-omni").is_none());
    assert!(gate.receiver_packet("rog-omni", Some(1), &list, 64).is_err());
}

// --- models from G-Helper -----------------------------------------------------------------------------------------

/// G-Helper changes the DPI stage count on a few mice only: the others have neither the write nor the offset, the
/// count reads as every stage, and the window is told there is nothing to change.
#[test]
fn dpi_without_stage_count() {
    use squire_core::{api, session::Sessions};
    let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
    let dpi = sessions
        .allowlist()
        .capabilities("keris-ii-ace")
        .unwrap()
        .dpi()
        .unwrap();
    assert!(!dpi.has_stage_count());
    assert!(dpi.stage_count_command(2).is_err());
    assert_eq!(hex::format(&dpi.active_stage_command(2).unwrap()), "51 31 09 00 02");
    assert!(sessions
        .allowlist()
        .capabilities(MS)
        .unwrap()
        .dpi()
        .unwrap()
        .has_stage_count());

    let options: Value = serde_json::from_str(&api::options_with(&sessions, "keris-ii-ace").unwrap()).unwrap();
    assert_eq!(options["dpi"]["stage_count"], json!(false));
    let mut profile = vec![0u8; 63];
    profile[..2].copy_from_slice(&[0x12, 0x00]);
    (profile[11], profile[18]) = (2, 7);
    let replies = json!([["profile", hex::format(&profile)]]).to_string();
    let settings: Value =
        serde_json::from_str(&api::parse_settings_with(&sessions, "keris-ii-ace", "omni", &replies).unwrap()).unwrap();
    assert_eq!(
        (&settings["dpi_stage"], &settings["dpi_stage_count"]),
        (&json!(2), &json!(4))
    );

    // the offset and the command go together
    broken(
        |d| {
            caps(d, "mouse", "dpi")["offsets"]
                .as_object_mut()
                .unwrap()
                .remove("stage_count");
        },
        "offsets.stage_count and the stage_count command go together",
    );
}

/// Tier B mice (G-Helper): the Gladius III Wireless reports one DPI value per stage in its `12 04 00` reply and has no
/// stage colours, the Spatha X has colours but one value; neither has angle tuning.
#[test]
fn dpi_with_one_value_and_without_colours() {
    use squire_core::{api, session::Sessions};
    let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
    let gladius = sessions.allowlist().capabilities("gladius-iii-wireless").unwrap();
    let dpi = gladius.dpi().unwrap();
    assert!(!dpi.has_xy() && !dpi.has_colors());
    // (1600 - 50) / 50 = 31 = 1f, and no colour
    assert_eq!(hex::format(&dpi.command(1, 1600, None).unwrap()), "51 31 00 00 1f 00");
    assert!(dpi.command(1, 1600, Some("#ff0000")).is_err(), "no stage colours");
    assert!(dpi.change(1, 1600, Some("#ff0000")).is_err());
    assert!(dpi.allows(&h("51 31 00 00 1f 00")));
    assert!(
        !dpi.allows(&h("51 31 00 00 1f 00 ff 00 00")),
        "a colour it does not have"
    );
    assert!(dpi.command(1, 26_050, None).is_err(), "above its 26000");

    let spatha = sessions.allowlist().capabilities("spatha-x").unwrap();
    let dpi = spatha.dpi().unwrap();
    assert!(!dpi.has_xy() && dpi.has_colors());
    assert_eq!(
        hex::format(&dpi.command(2, 800, Some("#00ff00")).unwrap()),
        "51 31 01 00 0f 00 00 ff 00"
    );
    assert!(dpi.command(2, 800, None).is_err(), "the colour travels with the stage");

    // one value per stage: dpi from 12 04 00, X and Y alike
    let mut settings = vec![0u8; 63];
    settings[..3].copy_from_slice(&[0x12, 0x04, 0x00]);
    for (i, raw) in [7u16, 15, 31, 63].iter().enumerate() {
        settings[4 + 2 * i..6 + 2 * i].copy_from_slice(&raw.to_le_bytes());
    }
    settings[16] = 1;
    let replies = json!([["settings", hex::format(&settings)]]).to_string();
    let parsed: Value =
        serde_json::from_str(&api::parse_settings_with(&sessions, "gladius-iii-wireless", "wired", &replies).unwrap())
            .unwrap();
    assert_eq!(parsed["dpi"], json!([400, 800, 1600, 3200]));
    assert_eq!(
        parsed["dpi_xy"],
        json!([[400, 400], [800, 800], [1600, 1600], [3200, 3200]])
    );
    assert_eq!(parsed["dpi_colors"], json!([]));
    assert_eq!(
        (&parsed["angle_snapping"], &parsed["angle_tuning"]),
        (&json!(true), &Value::Null)
    );

    // no angle tuning: no write, no choices
    let sensor = gladius.sensor().unwrap();
    assert!(sensor.tuning_degrees().is_empty());
    assert!(sensor.tuning_command(0).is_err());
    assert!(!sensor.allows(&h("51 31 0b 00 00 00")));
    assert_eq!(hex::format(&sensor.snapping_command(true).unwrap()), "51 31 06 00 01");
    let options: Value = serde_json::from_str(&api::options_with(&sessions, "gladius-iii-wireless").unwrap()).unwrap();
    assert_eq!(
        (&options["dpi"]["colors"], &options["sensor"]["tuning_degrees"]),
        (&json!(false), &json!([]))
    );
    let options: Value = serde_json::from_str(&api::options_with(&sessions, MS).unwrap()).unwrap();
    assert_eq!(options["dpi"]["colors"], json!(true));

    // each optional offset goes together with its read or write
    for key in ["dpi_xy", "dpi_colors"] {
        broken(
            |d| {
                caps(d, "mouse", "dpi")["offsets"].as_object_mut().unwrap().remove(key);
            },
            &format!("offsets.{key} and the {key} command go together"),
        );
    }
    broken(
        |d| {
            caps(d, "mouse", "sensor")
                .as_object_mut()
                .unwrap()
                .remove("angle_tuning");
        },
        "angle_tuning and the angle_tuning command go together",
    );
}

/// A model's own dongle: a route with its own pid, interface and lengths (no receiver, no report ID), tried after the
/// Omni and before the cable; or a receiver of its own with report IDs (the Harpe II Ace's SpeedNova 8K). An omni
/// route always names its receiver, a cable route never.
#[test]
fn own_dongle_routes() {
    let registry = Registry::bundled().unwrap();
    let gladius = registry.by_id("gladius-iii-wireless").unwrap();
    let order: Vec<Connection> = gladius.routes().iter().map(|r| r.connection).collect();
    assert_eq!(order, [Connection::Dongle, Connection::Wired]);
    let dongle = gladius.route(Connection::Dongle).unwrap();
    assert_eq!(
        (
            dongle.pid,
            dongle.interface,
            dongle.report_id,
            dongle.receiver.as_deref()
        ),
        (0x197f, Some(0), None, None)
    );
    let aimpoint = registry.by_id("gladius-iii-aimpoint").unwrap();
    let order: Vec<Connection> = aimpoint.routes().iter().map(|r| r.connection).collect();
    assert_eq!(order, [Connection::Omni, Connection::Dongle, Connection::Wired]);
    assert_eq!(Connection::Dongle.as_str(), "dongle");

    // the SpeedNova 8K: the Harpe II Ace's own receiver, numbered like the Omni, no pair list
    let harpe = registry.by_id("harpe-ii-ace").unwrap();
    let order: Vec<Connection> = harpe.routes().iter().map(|r| r.connection).collect();
    assert_eq!(order, [Connection::Dongle, Connection::Wired, Connection::Bluetooth]);
    let speednova = harpe.route(Connection::Dongle).unwrap();
    assert_eq!(
        (
            speednova.pid,
            speednova.interface,
            speednova.report_id,
            speednova.receiver.as_deref(),
            speednova.report_lengths.clone()
        ),
        (0x1ad0, Some(2), Some(0x03), Some("rog-speednova-8k"), vec![64])
    );
    assert!(registry.receiver("rog-speednova-8k").unwrap().pair_list().is_none());
    // its wheel is zone 00 for reads and writes (#99: 51 28 01 did not stay), unlike G-Helper's 01
    let gate = Allowlist::new(&registry, &build_targets(&registry)).unwrap();
    let leds = gate.capabilities("harpe-ii-ace").unwrap().led_zones().unwrap();
    let change = leds.change("wheel", "static", 100, "#ff0000").unwrap();
    assert_eq!(
        change.fixed_commands().unwrap(),
        [h("51 28 00 00 00 64 ff 00 00 00 00 00")]
    );

    broken(
        |d| {
            device(d, "mouse")["routes"][1]["connection"] = json!("dongle"); // the Keris' cable route
            device(d, "mouse")["routes"][1]["receiver"] = json!("rog-omni");
        },
        "a receiver route has the receiver's pid, not its own",
    );
    broken(
        |d| device(d, "mouse")["routes"][1]["receiver"] = json!("rog-omni"), // the Keris' cable route
        "an omni route names its receiver, a dongle route may, no other route does",
    );
    broken(
        |d| {
            let route = &mut device(d, "mouse")["routes"][0];
            route.as_object_mut().unwrap().remove("receiver");
        },
        "an omni route names its receiver, a dongle route may, no other route does",
    );
}

/// The Raikiri II numbers its reports on its own dongle and its cable (report ID b0 on interface 4); Bluetooth has
/// no report ID.
/// The power write's layout comes from devices.json: the mice' default `00 00 delay 00 warning`, the Raikiri II's
/// `00 00 delay warning keep`; a layout without one of its values, or a kept byte nobody names, is refused.
#[test]
fn power_layouts() {
    let registry = Registry::bundled().unwrap();
    let mouse = DeviceCapabilities::new(registry.by_id(MS).unwrap()).unwrap();
    assert!(mouse.is_allowed_write(&h("51 37 00 00 03 00 1e")));
    assert!(
        !mouse.is_allowed_write(&h("51 37 00 00 03 1e 00")),
        "the mice' warning is at [6]"
    );
    let pad = DeviceCapabilities::new(registry.by_id("raikiri-ii").unwrap()).unwrap();
    assert!(pad.is_allowed_write(&h("51 05 00 00 03 1e 01")));
    assert!(
        pad.is_allowed_write(&h("51 05 00 00 ff 00 00")),
        "never sleep, never warn, light off"
    );
    assert!(
        !pad.is_allowed_write(&h("51 05 00 00 03 1e 02")),
        "a light value Gear Link does not send"
    );
    assert!(!pad.is_allowed_write(&h("51 05 00 00 03 1e")), "too short");
    assert!(pad.is_allowed_write(&h("52 01")), "its save");
    assert_eq!(pad.save_command(), Some(&h("52 01")[..]));
    assert_eq!(mouse.save_command(), Some(&h("50 03")[..]));

    let pad_power = |edit: &dyn Fn(&mut Value)| {
        let mut d = data();
        let raikiri = d["devices"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|m| m["id"] == "raikiri-ii")
            .unwrap();
        edit(&mut raikiri["capabilities"]["power"]);
        let registry = Registry::from_value(d).unwrap();
        DeviceCapabilities::new(registry.by_id("raikiri-ii").unwrap())
            .err()
            .map(|e| e.0)
    };
    assert_eq!(
        pad_power(&|p| p["layout"] = json!(["00", "00", "delay", "keep"])),
        Some("power: the layout needs one delay and one warning".into())
    );
    assert_eq!(
        pad_power(&|p| p["layout"] = json!(["00", "00", "delay", "warning"])),
        Some("power: a layout keeps one byte exactly when `keep` names it".into())
    );
    assert!(pad_power(&|p| p["layout"] = json!(["00", "zz", "delay", "warning", "keep"])).is_some());
}

#[test]
fn numbered_cable_and_dongle_routes() {
    let registry = Registry::bundled().unwrap();
    let pad = registry.by_id("raikiri-ii").unwrap();
    assert_eq!(pad.kind(), squire_core::registry::Kind::Gamepad);
    assert_eq!((pad.kind().as_str(), pad.kind().noun()), ("gamepad", "controller"));
    let route = |c| {
        let r = pad.route(c).unwrap();
        (
            r.pid,
            r.interface,
            r.report_id,
            r.receiver.clone(),
            r.report_lengths.clone(),
        )
    };
    assert_eq!(route(Connection::Dongle), (0x1c92, Some(4), Some(0xb0), None, vec![64]));
    assert_eq!(route(Connection::Wired), (0x1c91, Some(4), Some(0xb0), None, vec![64]));
    // the cables known so far stay unnumbered
    let keris = registry.by_id(MS).unwrap();
    assert_eq!(keris.route(Connection::Wired).unwrap().report_id, None);

    broken(
        |d| device(d, "mouse")["routes"][2]["report_id"] = json!("03"), // the Keris' Bluetooth route
        "a bluetooth route has no report_id",
    );
    broken(
        |d| device(d, "mouse")["routes"][1]["report_id"] = json!("3"),
        "report_id",
    );
}

/// The DPI value is (DPI - step) / step: G-Helper's TUF mice count in steps of 100.
#[test]
fn dpi_step_encodes_the_value() {
    use squire_core::session::Sessions;
    let mut d = data();
    let dpi = caps(&mut d, "mouse", "dpi");
    (dpi["min"], dpi["max"], dpi["step"]) = (json!(100), json!(16_000), json!(100));
    let sessions = Sessions::new(Registry::from_value(d).unwrap()).unwrap();
    let dpi = sessions.allowlist().capabilities(MS).unwrap().dpi().unwrap().clone();
    // (1600 - 100) / 100 = 15
    assert_eq!(
        hex::format(&dpi.command(1, 1600, Some("#000000")).unwrap()),
        "51 31 00 00 0f 00 00 00 00"
    );
    assert!(dpi.command(1, 1650, Some("#000000")).is_err(), "not a step of 100");
}

/// A keyboard whose battery reply has no warning level: no warning_min either, and no power capability can keep a
/// level it cannot read.
#[test]
fn battery_without_warning() {
    let registry = Registry::bundled().unwrap();
    let azoth = registry.by_id("azoth").unwrap();
    assert_eq!(azoth.capabilities().len(), 1);
    broken(
        |d| {
            caps(d, "keyboard", "battery")
                .as_object_mut()
                .unwrap()
                .remove("warning");
        },
        "warning and warning_min go together",
    );
}

/// A model can show one of several pids in the pair list (G-Helper: the Keris II Ace as 1b1a or 1b18).
#[test]
fn a_model_with_two_paired_pids() {
    let registry = Registry::bundled().unwrap();
    let ace = registry.by_id("keris-ii-ace").unwrap();
    assert_eq!(ace.route(Connection::Omni).unwrap().paired_pids, [0x1b1a, 0x1b18]);
    broken(
        |d| device(d, "mouse")["routes"][0]["paired_pids"] = json!([]),
        "needs at least 1 entries",
    );
}
