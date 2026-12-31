//! The devices.json checker: every problem of a parsed file at once, each with its path.
//!
//! It works on the untyped JSON, so a wrong type in one place does not hide the problems elsewhere. Messages show
//! values the way the file's readers know them from the Python tools (`'1b04'`, `None`, `True`), so one wording
//! serves both cores.

use serde_json::Value;

use super::SCHEMA;
use crate::text::{quote as repr_str, repr};

const KINDS: &[&str] = &["keyboard", "mouse", "gamepad"];
/// Also the route priority: receivers and cable first, Bluetooth last.
const CONNECTIONS: &[&str] = &["omni", "dongle", "wired", "bluetooth"];
const FIRMWARE_SOURCES: &[&str] = &["gearlink"];
/// Only "confirmed" is ever sent; the rest is `--dry-run` only.
const STATUSES: &[&str] = &["confirmed", "untested", "unconfirmed"];

/// Reply offsets a capability's parser reads, with how many bytes each covers (DPI: 4 stages).
const OFFSETS: &[(&str, &[(&str, i64)])] = &[
    (
        "led_zones",
        &[("mode", 1), ("brightness", 1), ("color", 3), ("speed", 1)],
    ),
    (
        "dpi",
        &[
            ("active_stage", 1),
            ("stage_count", 1),
            ("dpi", 8),
            ("dpi_xy", 16),
            ("dpi_colors", 12),
        ],
    ),
    ("polling", &[("polling", 1)]),
    ("sensor", &[("debounce", 1), ("angle_snapping", 1), ("angle_tuning", 2)]),
    ("surface", &[("surface", 1), ("liftoff", 1), ("params", 3)]),
    (
        "pad_lighting",
        &[
            ("effect", 1),
            ("brightness", 1),
            ("color", 3),
            ("direction", 1),
            ("random", 1),
            ("speed", 1),
        ],
    ),
];

/// Every problem in a parsed devices.json; empty = fine.
pub fn check(data: &Value) -> Vec<String> {
    if !data.is_object() {
        return vec!["top level is not an object".into()];
    }
    let mut c = Checker::default();
    let empty = Value::Object(serde_json::Map::new());
    let schema = c.field(data, "schema", "devices.json", Type::Int, Spec::REQUIRED);
    if schema.is_some_and(|s| s.as_u64() != Some(SCHEMA)) {
        c.fail("devices.json.schema", format!("Squire reads schema {SCHEMA}"));
    }
    c.field(
        data,
        "vendor_id",
        "devices.json",
        Type::Str,
        Spec::REQUIRED.pattern(hex4),
    );
    let mut pids: Vec<Option<&Value>> = Vec::new();

    let mut receivers: Dict<&Value> = Dict::default();
    for (i, r) in c
        .items(data, "receivers", "devices.json", true, 0)
        .into_iter()
        .enumerate()
    {
        let w = format!("receivers[{i}]");
        let rid = c.str_field(r, "id", &w, Spec::REQUIRED.pattern(model_id));
        c.field(r, "name", &w, Type::Str, Spec::REQUIRED);
        pids.push(c.field(r, "pid", &w, Type::Str, Spec::REQUIRED.pattern(hex4)));
        c.field(r, "interface", &w, Type::Int, Spec::REQUIRED.range(0, 15));
        c.report_lengths(r, &w);
        check_pair_list(&mut c, r, &w);
        if receivers.contains(&rid) {
            c.fail(&w, format!("duplicate receiver id {}", repr_opt_str(&rid)));
        }
        receivers.insert(rid, r);
    }

    let mut ids: Vec<Value> = Vec::new();
    let mut paired: Vec<Value> = Vec::new();
    for (i, d) in c
        .items(data, "devices", "devices.json", true, 1)
        .into_iter()
        .enumerate()
    {
        let did = c.str_field(d, "id", &format!("devices[{i}]"), Spec::REQUIRED.pattern(model_id));
        if let Some(id) = &did {
            ids.push(Value::String(id.clone()));
        }
        let w = format!("devices[{}]", did.clone().unwrap_or_else(|| i.to_string()));
        c.field(d, "name", &w, Type::Str, Spec::REQUIRED);
        if let Some(kind) = c.str_field(d, "kind", &w, Spec::REQUIRED) {
            if !KINDS.contains(&kind.as_str()) {
                c.fail(
                    &format!("{w}.kind"),
                    format!("{} is not one of {}", repr_str(&kind), tuple(KINDS)),
                );
            }
        }
        check_routes(&mut c, d, &w, &receivers, &mut pids, &mut paired);
        check_firmware_updates(&mut c, d, &w, &receivers);
        let commands = check_commands(&mut c, d, &w, &empty);

        let caps = c.field(d, "capabilities", &w, Type::Dict, Spec::REQUIRED);
        let caps = caps.and_then(Value::as_object);
        if !caps.is_some_and(|m| m.contains_key("battery")) {
            c.fail(&format!("{w}.capabilities"), "every device needs 'battery'");
        }
        for (name, cap) in caps.into_iter().flatten() {
            let at = format!("{w}.capabilities.{name}");
            match capability_checker(name) {
                None => c.fail(
                    &format!("{w}.capabilities"),
                    format!("unknown capability {}", repr_str(name)),
                ),
                Some(_) if !cap.is_object() => c.fail(&at, "is not an object"),
                Some(checker) => checker(&mut c, cap, &at, &commands),
            }
        }
    }
    c.unique(&ids, "devices", "id");
    c.unique(&paired, "devices", "paired pid of one receiver");
    let pids: Vec<Value> = pids.into_iter().flatten().cloned().collect();
    c.unique(&pids, "devices.json", "pid");
    c.problems
}

fn check_routes<'a>(
    c: &mut Checker,
    d: &'a Value,
    w: &str,
    receivers: &Dict<&Value>,
    pids: &mut Vec<Option<&'a Value>>,
    paired: &mut Vec<Value>,
) {
    let mut connections = Vec::new();
    let mut report_ids = Vec::new();
    for (j, r) in c.items(d, "routes", w, true, 1).into_iter().enumerate() {
        let rw = format!("{w}.routes[{j}]");
        let connection = c.str_field(r, "connection", &rw, Spec::REQUIRED);
        if let Some(name) = &connection {
            if !CONNECTIONS.contains(&name.as_str()) {
                c.fail(
                    &format!("{rw}.connection"),
                    format!("{} is not one of {}", repr_str(name), tuple(CONNECTIONS)),
                );
            }
        }
        if let Some(name) = connection.clone().filter(|n| !n.is_empty()) {
            connections.push(Value::String(name));
        }
        // the Omni is a receiver several models share; a dongle is the model's own: its own pid (unnumbered, like
        // the cable) or a receiver with report IDs of its own (the SpeedNova 8K)
        let omni = connection.as_deref() == Some("omni");
        let dongle = connection.as_deref() == Some("dongle");
        if (omni && r.get("receiver").is_none()) || (!omni && !dongle && r.get("receiver").is_some()) {
            c.fail(
                &rw,
                "an omni route names its receiver, a dongle route may, no other route does",
            );
        }
        if r.get("receiver").is_some() {
            let receiver = c.str_field(r, "receiver", &rw, Spec::REQUIRED);
            if !receivers.contains(&receiver) {
                c.fail(
                    &format!("{rw}.receiver"),
                    format!("no receiver {}", repr_opt_str(&receiver)),
                );
            }
            if let Some(id) = c.field(r, "report_id", &rw, Type::Str, Spec::REQUIRED.pattern(hex2)) {
                report_ids.push(id.clone());
            }
            if r.get("pid").is_some() {
                c.fail(&rw, "a receiver route has the receiver's pid, not its own");
            }
            // with a pair list, the receiver says which model is behind a report ID: each route names its pid there
            let listed = receiver
                .as_deref()
                .and_then(|id| receivers.get(id))
                .is_some_and(|x| x.get("pair_list").is_some());
            let pids = c.items(r, "paired_pids", &rw, listed, 1);
            if !pids.is_empty() && !listed {
                c.fail(&format!("{rw}.paired_pids"), "the receiver has no pair_list");
            }
            for (k, pid) in pids.into_iter().enumerate() {
                match pid.as_str().filter(|p| hex4(p)) {
                    Some(pid) => paired.push(Value::String(format!("{}:{pid}", receiver.clone().unwrap_or_default()))),
                    None => c.fail(&format!("{rw}.paired_pids[{k}]"), format!("{} is not a pid", repr(pid))),
                }
            }
        } else {
            if r.get("paired_pids").is_some() {
                c.fail(&rw, "paired_pids belong to a receiver route");
            }
            pids.push(c.field(r, "pid", &rw, Type::Str, Spec::REQUIRED.pattern(hex4)));
            if connection.as_deref() == Some("bluetooth") {
                c.field(r, "gatt_name", &rw, Type::Str, Spec::REQUIRED);
                if r.get("report_id").is_some() {
                    c.fail(&rw, "a bluetooth route has no report_id");
                }
            } else {
                // a cable or dongle that numbers its reports on its own interface (the Raikiri II: b0)
                c.field(r, "report_id", &rw, Type::Str, Spec::OPTIONAL.pattern(hex2));
                c.field(r, "interface", &rw, Type::Int, Spec::REQUIRED.range(0, 15));
                c.report_lengths(r, &rw);
            }
        }
    }
    c.unique(&connections, &format!("{w}.routes"), "connection");
    c.unique(&report_ids, &format!("{w}.routes"), "report id");
}

/// A receiver's optional read of the devices paired to it: fixed bytes, its own report ID, a status.
fn check_pair_list(c: &mut Checker, r: &Value, w: &str) {
    let Some(list) = c.field(r, "pair_list", w, Type::Dict, Spec::OPTIONAL) else {
        return;
    };
    let lw = format!("{w}.pair_list");
    c.field(list, "bytes", &lw, Type::Str, Spec::REQUIRED.pattern(hex_bytes));
    c.field(list, "report_id", &lw, Type::Str, Spec::REQUIRED.pattern(hex2));
    let status = c.str_field(list, "status", &lw, Spec::REQUIRED);
    if let Some(s) = &status {
        if !STATUSES.contains(&s.as_str()) {
            c.fail(
                &format!("{lw}.status"),
                format!("{} is not one of {}", repr_str(s), tuple(STATUSES)),
            );
        }
    }
    let approval = if status.as_deref() == Some("confirmed") {
        Spec::REQUIRED
    } else {
        Spec::OPTIONAL
    };
    c.field(list, "approved", &lw, Type::Str, approval.pattern(date));
}

fn check_firmware_updates(c: &mut Checker, d: &Value, w: &str, receivers: &Dict<&Value>) {
    let Some(updates) = c.field(d, "firmware_updates", w, Type::Dict, Spec::OPTIONAL) else {
        return;
    };
    let uw = format!("{w}.firmware_updates");
    if let Some(source) = c.str_field(updates, "source", &uw, Spec::REQUIRED) {
        if !FIRMWARE_SOURCES.contains(&source.as_str()) {
            c.fail(
                &format!("{uw}.source"),
                format!("{} is not one of {}", repr_str(&source), tuple(FIRMWARE_SOURCES)),
            );
        }
    }
    if let Some(pid) = c.field(updates, "pid", &uw, Type::Str, Spec::REQUIRED.pattern(hex4)) {
        let routes = d.get("routes").and_then(Value::as_array).into_iter().flatten();
        let own: Vec<Option<&Value>> = routes
            .filter(|r| r.is_object() && r.get("connection").and_then(Value::as_str) == Some("wired"))
            .map(|r| r.get("pid"))
            .collect();
        if !own.contains(&Some(pid)) {
            c.fail(
                &format!("{uw}.pid"),
                format!("{} is not this device's cable pid", repr(pid)),
            );
        }
    }
    if let Some(receiver) = c.str_field(updates, "receiver", &uw, Spec::OPTIONAL) {
        if !receivers.contains(&Some(receiver.clone())) {
            c.fail(
                &format!("{uw}.receiver"),
                format!("no receiver {}", repr_str(&receiver)),
            );
        }
    }
    for key in updates.as_object().into_iter().flat_map(|m| m.keys()) {
        if !["source", "pid", "receiver"].contains(&key.as_str()) {
            c.fail(&uw, format!("unknown key {}", repr_str(key)));
        }
    }
}

/// The device's commands by name (a command that is not an object counts as an empty one).
fn check_commands<'a>(c: &mut Checker, d: &'a Value, w: &str, empty: &'a Value) -> Dict<&'a Value> {
    let mut commands: Dict<&Value> = Dict::default();
    for (j, cmd) in c.items(d, "commands", w, true, 1).into_iter().enumerate() {
        let cw = format!("{w}.commands[{j}]");
        let name = c.str_field(cmd, "name", &cw, Spec::REQUIRED);
        let write = c.field(cmd, "write", &cw, Type::Bool, Spec::OPTIONAL) == Some(&Value::Bool(true));
        if write {
            for (k, p) in c.items(cmd, "prefixes", &cw, true, 1).into_iter().enumerate() {
                match p.as_str() {
                    Some(text) if hex_bytes(text) => {
                        if text.starts_with("12") {
                            c.fail(&format!("{cw}.prefixes[{k}]"), "12 xx is a get request, not a write");
                        }
                    }
                    _ => c.fail(&format!("{cw}.prefixes[{k}]"), format!("{} is not hex bytes", repr(p))),
                }
            }
            if cmd.get("bytes").is_some() {
                c.fail(&cw, "a write has prefixes, not bytes");
            }
        } else if let Some(exact) = c.str_field(cmd, "bytes", &cw, Spec::REQUIRED.pattern(hex_bytes)) {
            if !exact.starts_with("12 ") {
                c.fail(&format!("{cw}.bytes"), "a read must be a get request (12 xx)");
            }
        }
        let echo = c.field(cmd, "echo", &cw, Type::Int, Spec::OPTIONAL.range(2, 63));
        if let (Some(echo), false, Some(bytes)) = (echo.and_then(Value::as_i64), write, cmd["bytes"].as_str()) {
            let length = bytes.split_whitespace().count();
            if echo > length as i64 {
                c.fail(&format!("{cw}.echo"), format!("{echo} is longer than the read"));
            }
        }
        c.field(cmd, "reply", &cw, Type::Str, Spec::OPTIONAL.pattern(hex_bytes));
        let status = c.str_field(cmd, "status", &cw, Spec::REQUIRED);
        if let Some(s) = &status {
            if !STATUSES.contains(&s.as_str()) {
                c.fail(
                    &format!("{cw}.status"),
                    format!("{} is not one of {}", repr_str(s), tuple(STATUSES)),
                );
            }
        }
        let approval = if status.as_deref() == Some("confirmed") {
            Spec::REQUIRED
        } else {
            Spec::OPTIONAL
        };
        c.field(cmd, "approved", &cw, Type::Str, approval.pattern(date));
        // an untested command names where it comes from; a confirmed one may name the report that confirmed it
        let source = if status.as_deref() == Some("untested") {
            Spec::REQUIRED
        } else {
            Spec::OPTIONAL
        };
        c.field(cmd, "source", &cw, Type::Str, source);
        c.field(cmd, "confirmed_by", &cw, Type::Str, Spec::OPTIONAL.pattern(issue));
        if commands.contains(&name) {
            c.fail(&cw, format!("duplicate command {}", repr_opt_str(&name)));
        }
        commands.insert(name, if cmd.is_object() { cmd } else { empty });
    }
    let reads: Vec<Value> = commands
        .values()
        .filter(|cmd| !truthy(cmd.get("write")))
        .filter_map(|cmd| cmd.get("bytes"))
        .filter(|b| truthy(Some(b)))
        .cloned()
        .collect();
    c.unique(&reads, &format!("{w}.commands"), "read");
    let prefixes: Vec<Value> = commands
        .values()
        .filter(|cmd| truthy(cmd.get("write")))
        .flat_map(|cmd| cmd.get("prefixes").and_then(Value::as_array).into_iter().flatten())
        .cloned()
        .collect();
    c.unique(&prefixes, &format!("{w}.commands"), "write prefix");
    commands
}

type CapabilityCheck = fn(&mut Checker, &Value, &str, &Dict<&Value>);

fn capability_checker(name: &str) -> Option<CapabilityCheck> {
    Some(match name {
        "battery" => check_battery,
        "led_zones" => check_led_zones,
        "dpi" => check_dpi,
        "polling" => check_polling,
        "sensor" => check_sensor,
        "surface" => check_surface,
        "power" => check_power,
        "profile" => |c, cap, w, cmds| check_profile(c, cap, w, cmds, false),
        "kb_profile" => check_kb_profile,
        "kb_layout" => check_kb_layout,
        "kb_lighting" => check_kb_lighting,
        "kb_sleep" => check_kb_sleep,
        "kb_warning" => check_kb_warning,
        "per_key" => check_per_key,
        "pad_lighting" => check_pad_lighting,
        "pad_vibration" => check_pad_vibration,
        _ => return None,
    })
}

fn check_battery(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "read", w, commands, false, true);
    for (i, offset) in c.items(cap, "percent", w, true, 1).into_iter().enumerate() {
        if !int_of(offset).is_some_and(|n| (0..=63).contains(&n)) {
            c.fail(
                &format!("{w}.percent[{i}]"),
                format!("{} is not an offset 0..63", repr(offset)),
            );
        }
    }
    c.offset(cap, "charging", w, true);
    // without a warning level in the reply, neither
    let warning = cap.get("warning").is_some();
    c.offset(cap, "warning", w, false);
    c.field(cap, "warning_min", w, Type::Int, Spec::OPTIONAL.range(0, 100));
    if warning != cap.get("warning_min").is_some() {
        c.fail(w, "warning and warning_min go together");
    }
}

fn check_power_off(c: &mut Checker, cap: &Value, w: &str) {
    c.named_values(cap, "power_off", w, "minutes", Type::Int, true);
}

fn check_levels(c: &mut Checker, cap: &Value, key: &str, w: &str) {
    let levels: Vec<Value> = c.items(cap, key, w, true, 1).into_iter().cloned().collect();
    for (i, level) in levels.iter().enumerate() {
        if !int_of(level).is_some_and(|n| (0..=100).contains(&n)) {
            c.fail(
                &format!("{w}.{key}[{i}]"),
                format!("{} is not a percentage", repr(level)),
            );
        }
    }
    c.unique(&levels, &format!("{w}.{key}"), "level");
}

/// `{"min": .., "max": ..}` within low..high, min not above max. Returns the object for the caller's own checks.
fn check_range<'a>(c: &mut Checker, obj: &'a Value, key: &str, w: &str, low: i64, high: i64) -> Option<&'a Value> {
    let r = c.field(obj, key, w, Type::Dict, Spec::REQUIRED)?;
    let at = format!("{w}.{key}");
    let lo = c
        .field(r, "min", &at, Type::Int, Spec::REQUIRED.range(low, high))
        .and_then(int_of);
    let hi = c
        .field(r, "max", &at, Type::Int, Spec::REQUIRED.range(low, high))
        .and_then(int_of);
    if let (Some(lo), Some(hi)) = (lo, hi) {
        if lo > hi {
            c.fail(&at, "min is above max");
        }
    }
    Some(r)
}

/// `offsets` holds exactly the capability's names, each an index whose bytes fit in a 64-byte reply.
fn check_offsets(c: &mut Checker, cap: &Value, w: &str, name: &str) {
    let Some(offsets) = c.field(cap, "offsets", w, Type::Dict, Spec::REQUIRED) else {
        return;
    };
    let wanted = OFFSETS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, o)| *o)
        .unwrap_or_default();
    let at = format!("{w}.offsets");
    let mut unknown: Vec<&String> = offsets
        .as_object()
        .into_iter()
        .flat_map(|m| m.keys())
        .filter(|k| !wanted.iter().any(|(n, _)| n == k))
        .collect();
    unknown.sort();
    for key in unknown {
        c.fail(&at, format!("unknown offset {}", repr_str(key)));
    }
    for (key, width) in wanted {
        let spec = if OPTIONAL_OFFSETS.contains(&(name, *key)) {
            Spec::OPTIONAL
        } else {
            Spec::REQUIRED
        };
        c.field(offsets, key, &at, Type::Int, spec.range(0, 64 - width));
    }
}

/// Offsets a model may leave out: (capability, offset). Each goes together with the command of the same name.
const OPTIONAL_OFFSETS: [(&str, &str); 4] = [
    ("dpi", "stage_count"),
    ("dpi", "dpi_xy"),
    ("dpi", "dpi_colors"),
    ("sensor", "angle_tuning"),
];

/// An optional offset and the command of the same name: both or neither.
fn offset_with_command(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>, key: &str) {
    let offset = cap.get("offsets").and_then(|o| o.get(key)).is_some();
    if offset != commands.get(key).is_some() {
        c.fail(w, format!("offsets.{key} and the {key} command go together"));
    }
}

fn check_led_zones(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "led_zones");
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "save", w, commands, true, true);
    let zones = c.items(cap, "zones", w, true, 1);
    for (i, z) in zones.iter().enumerate() {
        let zw = format!("{w}.zones[{i}]");
        c.field(z, "name", &zw, Type::Str, Spec::REQUIRED);
        c.field(z, "index", &zw, Type::Str, Spec::REQUIRED.pattern(hex2));
        c.command_ref(z, "read", &zw, commands, false, true);
    }
    let names = values_of(&zones, "name");
    c.unique(&names, &format!("{w}.zones"), "name");
    for (i, m) in c
        .named_values(cap, "modes", w, "name", Type::Str, false)
        .into_iter()
        .enumerate()
    {
        c.field(m, "writable", &format!("{w}.modes[{i}]"), Type::Bool, Spec::REQUIRED);
    }
}

/// A controller's light zones: zones with an index (one, the shared zone, without a read), effects, speeds with a
/// default, directions.
fn check_pad_lighting(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "pad_lighting");
    c.command_ref(cap, "write", w, commands, true, true);
    let zones = c.items(cap, "zones", w, true, 2);
    for (i, z) in zones.iter().enumerate() {
        let zw = format!("{w}.zones[{i}]");
        c.field(z, "name", &zw, Type::Str, Spec::REQUIRED);
        c.field(z, "index", &zw, Type::Str, Spec::REQUIRED.pattern(hex2));
        c.command_ref(z, "read", &zw, commands, false, false);
    }
    if zones.iter().filter(|z| z.get("read").is_none()).count() != 1 {
        c.fail(&format!("{w}.zones"), "exactly one zone (the shared one) has no read");
    }
    c.unique(&values_of(&zones, "name"), &format!("{w}.zones"), "name");
    c.unique(&values_of(&zones, "index"), &format!("{w}.zones"), "index");
    for (i, e) in c
        .named_values(cap, "effects", w, "name", Type::Str, false)
        .into_iter()
        .enumerate()
    {
        let ew = format!("{w}.effects[{i}]");
        c.field(e, "writable", &ew, Type::Bool, Spec::REQUIRED);
        c.field(e, "all_only", &ew, Type::Bool, Spec::OPTIONAL);
        c.field(e, "direction", &ew, Type::Bool, Spec::OPTIONAL);
        c.field(e, "color", &ew, Type::Bool, Spec::OPTIONAL);
        c.field(e, "speed", &ew, Type::Bool, Spec::OPTIONAL);
    }
    let speeds = c.named_values(cap, "speeds", w, "name", Type::Str, false);
    if let Some(default) = c.str_field(cap, "default_speed", w, Spec::REQUIRED) {
        if !speeds
            .iter()
            .any(|s| s.get("name").and_then(Value::as_str) == Some(default.as_str()))
        {
            c.fail(w, format!("default_speed {} is not a speed", repr_str(&default)));
        }
    }
    c.named_values(cap, "directions", w, "name", Type::Str, false);
}

/// A controller's vibration motors: the read that shows them, the write, and motors with a unique name, index and
/// offset.
fn check_pad_vibration(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "read", w, commands, false, true);
    c.command_ref(cap, "write", w, commands, true, true);
    let motors = c.items(cap, "motors", w, true, 1);
    for (i, m) in motors.iter().enumerate() {
        let mw = format!("{w}.motors[{i}]");
        c.field(m, "name", &mw, Type::Str, Spec::REQUIRED);
        c.field(m, "index", &mw, Type::Str, Spec::REQUIRED.pattern(hex2));
        c.offset(m, "offset", &mw, true);
    }
    for key in ["name", "index", "offset"] {
        c.unique(&values_of(&motors, key), &format!("{w}.motors"), key);
    }
}

fn check_dpi(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "dpi");
    // a model that cannot change its stage count has neither the write nor the offset; one with a single value
    // per stage has no dpi_xy read, one without stage colours no dpi_colors read
    for key in ["stage_count", "dpi_xy", "dpi_colors"] {
        offset_with_command(c, cap, w, commands, key);
    }
    c.command_ref(cap, "write", w, commands, true, true);
    c.field(cap, "stages", w, Type::Int, Spec::REQUIRED.range(1, 8));
    let lo = c
        .field(cap, "min", w, Type::Int, Spec::REQUIRED.range(1, 100_000))
        .and_then(int_of);
    let hi = c
        .field(cap, "max", w, Type::Int, Spec::REQUIRED.range(1, 100_000))
        .and_then(int_of);
    let step = c
        .field(cap, "step", w, Type::Int, Spec::REQUIRED.range(1, 1000))
        .and_then(int_of);
    if let (Some(lo), Some(hi), Some(step)) = (lo, hi, step) {
        if lo > hi || lo % step != 0 || hi % step != 0 {
            c.fail(w, "min / max are not in order or not multiples of step");
        }
    }
}

fn check_polling(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "polling");
    c.command_ref(cap, "write", w, commands, true, true);
    let rates: Vec<Value> = c.items(cap, "read_rates_hz", w, true, 1).into_iter().cloned().collect();
    if rates.len() != 8 {
        c.fail(
            &format!("{w}.read_rates_hz"),
            "needs 8 entries (low 3 bits of 12 04 00 [12])",
        );
    }
    for (i, r) in c
        .named_values(cap, "rates", w, "hz", Type::Int, false)
        .into_iter()
        .enumerate()
    {
        if r.is_object() {
            let hz = r.get("hz").cloned().unwrap_or(Value::Null);
            if !rates.contains(&hz) {
                c.fail(
                    &format!("{w}.rates[{i}]"),
                    format!("{} Hz is not in read_rates_hz", repr(&hz)),
                );
            }
        }
    }
}

fn check_sensor(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "sensor");
    // a model without angle tuning has neither the write, the offset nor the range
    offset_with_command(c, cap, w, commands, "angle_tuning");
    if cap.get("angle_tuning").is_some() != commands.get("angle_tuning").is_some() {
        c.fail(w, "angle_tuning and the angle_tuning command go together");
    }
    if cap.get("angle_tuning").is_none() {
        return;
    }
    if let Some(tuning) = check_range(c, cap, "angle_tuning", w, -90, 90) {
        c.field(
            tuning,
            "step",
            &format!("{w}.angle_tuning"),
            Type::Int,
            Spec::REQUIRED.range(1, 90),
        );
    }
}

fn check_surface(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_offsets(c, cap, w, "surface");
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "read", w, commands, false, true);
    c.named_values(cap, "liftoff", w, "name", Type::Str, false);
    let none = c
        .field(cap, "no_surface", w, Type::Str, Spec::REQUIRED.pattern(hex2))
        .cloned();
    let surfaces = c.items(cap, "surfaces", w, true, 1);
    for (i, s) in surfaces.iter().enumerate() {
        let sw = format!("{w}.surfaces[{i}]");
        c.field(s, "id", &sw, Type::Str, Spec::REQUIRED.pattern(hex2));
        c.field(s, "name", &sw, Type::Str, Spec::REQUIRED);
        if let Some(params) = c.str_field(s, "params", &sw, Spec::REQUIRED.pattern(hex_bytes)) {
            if params.split_whitespace().count() != 3 {
                c.fail(&format!("{sw}.params"), "needs 3 bytes");
            }
        }
    }
    let ids = values_of(&surfaces, "id");
    c.unique(&ids, &format!("{w}.surfaces"), "id");
    if ids.contains(&none.unwrap_or(Value::Null)) {
        c.fail(&format!("{w}.no_surface"), "is also a surface id");
    }
}

fn check_power(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "read", w, commands, false, true);
    c.offset(cap, "offset", w, true);
    check_power_off(c, cap, w);
    check_levels(c, cap, "warning_levels", w);
}

/// The profile read: active profile offset, 0- or 1-based, optional profile count, and the firmware (3 bytes
/// build / minor / major) per connection, plus the receiver's.
fn check_profile(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>, profiles_required: bool) {
    c.command_ref(cap, "read", w, commands, false, true);
    let profiles = if profiles_required {
        Spec::REQUIRED
    } else {
        Spec::OPTIONAL
    };
    c.field(cap, "profiles", w, Type::Int, profiles.range(1, 16));
    c.offset(cap, "profile", w, true);
    c.field(cap, "profile_base", w, Type::Int, Spec::REQUIRED.range(0, 1));
    let at = format!("{w}.firmware");
    if let Some(firmware) = c.field(cap, "firmware", w, Type::Dict, Spec::REQUIRED) {
        for connection in firmware.as_object().into_iter().flat_map(|m| m.keys()) {
            if !["omni", "dongle", "wired"].contains(&connection.as_str()) {
                c.fail(&at, format!("unknown connection {}", repr_str(connection)));
            }
            c.field(firmware, connection, &at, Type::Int, Spec::REQUIRED.range(0, 61));
        }
    }
    c.field(cap, "receiver_firmware", w, Type::Int, Spec::REQUIRED.range(0, 61));
    if !profiles_required {
        // the generic profile read only (a controller's): 4-byte versions, a reported profile count
        c.field(cap, "firmware_bytes", w, Type::Int, Spec::OPTIONAL.range(3, 4));
        c.offset(cap, "profile_count", w, false);
    }
}

fn check_kb_profile(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    check_profile(c, cap, w, commands, true);
    c.offset(cap, "effect", w, true);
}

fn check_kb_layout(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "read", w, commands, false, true);
    c.offset(cap, "layout", w, true);
    let layouts = c.items(cap, "layouts", w, true, 1);
    for (i, layout) in layouts.iter().enumerate() {
        let lw = format!("{w}.layouts[{i}]");
        c.field(layout, "id", &lw, Type::Int, Spec::REQUIRED.range(0, 255));
        c.field(layout, "name", &lw, Type::Str, Spec::OPTIONAL);
        c.field(layout, "iso", &lw, Type::Bool, Spec::REQUIRED);
    }
    let ids = values_of(&layouts, "id");
    c.unique(&ids, &format!("{w}.layouts"), "id");
}

fn check_kb_lighting(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "save", w, commands, true, true);
    let effects = c.items(cap, "effects", w, true, 1);
    let mut names = Vec::new();
    for (i, e) in effects.iter().enumerate() {
        let ew = format!("{w}.effects[{i}]");
        names.push(
            c.field(e, "name", &ew, Type::Str, Spec::REQUIRED)
                .cloned()
                .unwrap_or(Value::Null),
        );
        c.field(e, "id", &ew, Type::Str, Spec::REQUIRED.pattern(hex2));
        let writable = c.field(e, "writable", &ew, Type::Bool, Spec::OPTIONAL);
        if writable == Some(&Value::Bool(false)) {
            if e.get("speeds").is_some() {
                c.fail(&ew, "a read-only effect has no speeds");
            }
        } else {
            c.named_values(e, "speeds", &ew, "name", Type::Str, false);
        }
    }
    c.unique(&names, &format!("{w}.effects"), "name");
    let ids = values_of(&effects, "id");
    c.unique(&ids, &format!("{w}.effects"), "id");
    c.field(cap, "off_brightness", w, Type::Int, Spec::REQUIRED.range(0, 100));
    c.named_values(cap, "colour_modes", w, "name", Type::Str, false);
    let stops = check_range(c, cap, "gradient_stops", w, 1, 16);
    let limits = stops
        .filter(|s| truthy(Some(s)))
        .and_then(|s| Some((int_of(s.get("min")?)?, int_of(s.get("max")?)?)));
    let gradients = c.items(cap, "gradients", w, true, 1);
    for (i, g) in gradients.iter().enumerate() {
        let gw = format!("{w}.gradients[{i}]");
        c.field(g, "name", &gw, Type::Str, Spec::REQUIRED);
        let points = c.items(g, "stops", &gw, true, 1);
        if let Some((min, max)) = limits {
            let n = points.len() as i64;
            if !(min..=max).contains(&n) {
                c.fail(&gw, format!("{n} stops, not {min}..{max}"));
            }
        }
        let mut last = 0;
        for (j, p) in points.iter().enumerate() {
            let stop = p.as_array().filter(|a| a.len() == 2).and_then(|a| {
                let position = int_of(&a[0])?;
                a[1].as_str().filter(|s| rgb(s)).map(|_| position)
            });
            match stop {
                None => c.fail(
                    &format!("{gw}.stops[{j}]"),
                    format!("{} is not [position %, \"rrggbb\"]", repr(p)),
                ),
                Some(position) if !(last < position && position <= 100) => {
                    c.fail(&format!("{gw}.stops[{j}]"), "positions must rise, 1..100")
                }
                Some(position) => last = position,
            }
        }
    }
    let gradient_names = values_of(&gradients, "name");
    c.unique(&gradient_names, &format!("{w}.gradients"), "name");
    for (i, d) in c.items(cap, "directions", w, true, 1).into_iter().enumerate() {
        let dw = format!("{w}.directions[{i}]");
        if let Some(effect) = c.field(d, "effect", &dw, Type::Str, Spec::REQUIRED) {
            if !names.contains(effect) {
                c.fail(&format!("{dw}.effect"), format!("no effect {}", repr(effect)));
            }
        }
        c.named_values(d, "values", &dw, "name", Type::Str, false);
    }
    c.named_values(cap, "thickness", w, "name", Type::Str, false);
    for (i, colour) in c.items(cap, "quicksand_scale", w, true, 1).into_iter().enumerate() {
        if !colour.as_str().is_some_and(rgb) {
            c.fail(
                &format!("{w}.quicksand_scale[{i}]"),
                format!("{} is not rrggbb", repr(colour)),
            );
        }
    }
    c.named_values(cap, "quicksand_modes", w, "name", Type::Str, false);
}

fn check_kb_sleep(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "read", w, commands, false, true);
    c.offset(cap, "offset", w, true);
    check_power_off(c, cap, w);
}

fn check_kb_warning(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "write", w, commands, true, true);
    c.command_ref(cap, "read", w, commands, false, true);
    c.offset(cap, "offset", w, true);
    check_levels(c, cap, "levels", w);
}

fn check_per_key(c: &mut Checker, cap: &Value, w: &str, commands: &Dict<&Value>) {
    c.command_ref(cap, "write", w, commands, true, true);
    c.field(cap, "per_packet", w, Type::Int, Spec::REQUIRED.range(1, 15));
    let columns = c
        .field(cap, "columns", w, Type::Int, Spec::REQUIRED.range(1, 32))
        .and_then(int_of);
    let rows = check_range(c, cap, "rows", w, 0, 7)
        .filter(|r| truthy(Some(r)))
        .and_then(|r| Some((int_of(r.get("min")?)?, int_of(r.get("max")?)?)));
    let Some(layouts) = c.field(cap, "layouts", w, Type::Dict, Spec::REQUIRED) else {
        return;
    };
    for (name, layout) in layouts.as_object().into_iter().flatten() {
        let lw = format!("{w}.layouts.{name}");
        let Some(layout) = layout.as_array().filter(|l| !l.is_empty()) else {
            c.fail(&lw, "is not a list of key rows");
            continue;
        };
        for (i, row) in layout.iter().enumerate() {
            let keys: Vec<&Value> = match row.as_array() {
                Some(keys) => keys.iter().collect(),
                None => vec![&Value::Null],
            };
            for (j, key) in keys.into_iter().enumerate() {
                let at = format!("{lw}[{i}][{j}]");
                let Some((text, k)) = key.as_str().and_then(|s| Some((s, i64::from(crate::hex::byte(s)?)))) else {
                    c.fail(&at, format!("{} is not a key id", repr(key)));
                    continue;
                };
                if let (Some(columns), Some((min, max))) = (columns, rows) {
                    if !(k / 8 < columns && (min..=max).contains(&(k % 8))) {
                        c.fail(&at, format!("key id {text} is outside the {columns} columns x rows"));
                    }
                }
            }
        }
    }
}

// --- the checker's tools --------------------------------------------------------------------------------------

/// JSON types as the checker names them.
#[derive(Clone, Copy)]
enum Type {
    Int,
    Str,
    Bool,
    List,
    Dict,
}

impl Type {
    fn matches(self, value: &Value) -> bool {
        match self {
            Type::Int => int_of(value).is_some(),
            Type::Str => value.is_string(),
            Type::Bool => value.is_boolean(),
            Type::List => value.is_array(),
            Type::Dict => value.is_object(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Type::Int => "int",
            Type::Str => "str",
            Type::Bool => "bool",
            Type::List => "list",
            Type::Dict => "dict",
        }
    }
}

/// What a field must be besides its type.
#[derive(Clone, Copy)]
struct Spec {
    required: bool,
    nullable: bool,
    pattern: Option<fn(&str) -> bool>,
    range: Option<(i64, i64)>,
}

impl Spec {
    const REQUIRED: Spec = Spec {
        required: true,
        nullable: false,
        pattern: None,
        range: None,
    };
    const OPTIONAL: Spec = Spec {
        required: false,
        ..Spec::REQUIRED
    };

    fn pattern(self, pattern: fn(&str) -> bool) -> Spec {
        Spec {
            pattern: Some(pattern),
            ..self
        }
    }

    fn range(self, low: i64, high: i64) -> Spec {
        Spec {
            range: Some((low, high)),
            ..self
        }
    }

    fn nullable(self) -> Spec {
        Spec { nullable: true, ..self }
    }
}

/// A map keyed like the file's names, where a name that failed its check is `None`: a later entry with the same
/// key replaces the earlier one in place, as in a JSON object.
struct Dict<V> {
    entries: Vec<(Option<String>, V)>,
}

impl<V> Default for Dict<V> {
    fn default() -> Self {
        Dict { entries: Vec::new() }
    }
}

impl<V: Copy> Dict<V> {
    fn contains(&self, key: &Option<String>) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    fn get(&self, key: &str) -> Option<V> {
        self.entries
            .iter()
            .find(|(k, _)| k.as_deref() == Some(key))
            .map(|&(_, v)| v)
    }

    fn insert(&mut self, key: Option<String>, value: V) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((key, value)),
        }
    }

    fn values(&self) -> impl Iterator<Item = V> + '_ {
        self.entries.iter().map(|&(_, v)| v)
    }
}

#[derive(Default)]
struct Checker {
    problems: Vec<String>,
}

impl Checker {
    fn fail(&mut self, at: &str, message: impl AsRef<str>) {
        self.problems.push(format!("{at}: {}", message.as_ref()));
    }

    /// `obj[key]` checked for type (a bool is never an int here), pattern and range; `None` if missing or wrong.
    fn field<'a>(&mut self, obj: &'a Value, key: &str, at: &str, kind: Type, spec: Spec) -> Option<&'a Value> {
        let Some(map) = obj.as_object() else {
            self.fail(at, "is not an object");
            return None;
        };
        let Some(value) = map.get(key) else {
            if spec.required {
                self.fail(at, format!("missing {}", repr_str(key)));
            }
            return None;
        };
        if value.is_null() && spec.nullable {
            return None;
        }
        let path = format!("{at}.{key}");
        if !kind.matches(value) {
            self.fail(&path, format!("{} is not {}", repr(value), kind.name()));
            return None;
        }
        if let (Some(pattern), Some(text)) = (spec.pattern, value.as_str()) {
            if !pattern(text) {
                self.fail(&path, format!("{} has the wrong format", repr(value)));
                return None;
            }
        }
        if let (Some((low, high)), Some(n)) = (spec.range, int_of(value)) {
            if n < low || n > high {
                self.fail(&path, format!("{n} is outside {low}..{high}"));
                return None;
            }
        }
        Some(value)
    }

    fn str_field(&mut self, obj: &Value, key: &str, at: &str, spec: Spec) -> Option<String> {
        self.field(obj, key, at, Type::Str, spec)
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// A list with at least `min_len` entries; empty if missing or not a list.
    fn items<'a>(&mut self, obj: &'a Value, key: &str, at: &str, required: bool, min_len: usize) -> Vec<&'a Value> {
        let spec = if required { Spec::REQUIRED } else { Spec::OPTIONAL };
        let Some(list) = self.field(obj, key, at, Type::List, spec).and_then(Value::as_array) else {
            return Vec::new();
        };
        if list.len() < min_len {
            self.fail(&format!("{at}.{key}"), format!("needs at least {min_len} entries"));
        }
        list.iter().collect()
    }

    fn unique(&mut self, values: &[Value], at: &str, what: &str) {
        for (i, v) in values.iter().enumerate() {
            if values[..i].contains(v) {
                self.fail(at, format!("duplicate {what} {}", repr(v)));
            }
        }
    }

    /// A list of `{name, value: "hh"}` pairs with unique names and unique values.
    fn named_values<'a>(
        &mut self,
        obj: &'a Value,
        key: &str,
        at: &str,
        name_key: &str,
        name_kind: Type,
        nullable_name: bool,
    ) -> Vec<&'a Value> {
        let entries = self.items(obj, key, at, true, 1);
        let mut names = Vec::new();
        let mut values = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            let ew = format!("{at}.{key}[{i}]");
            let name_spec = if nullable_name {
                Spec::REQUIRED.nullable()
            } else {
                Spec::REQUIRED
            };
            names.push(
                self.field(e, name_key, &ew, name_kind, name_spec)
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            if let Some(value) = self.field(e, "value", &ew, Type::Str, Spec::REQUIRED.pattern(hex2)) {
                values.push(value.clone());
            }
        }
        let list = format!("{at}.{key}");
        self.unique(&names, &list, name_key);
        self.unique(&values, &list, "value");
        entries
    }

    /// `cap[key]` names a command of the device, and a write or a read as asked.
    fn command_ref(&mut self, cap: &Value, key: &str, at: &str, commands: &Dict<&Value>, write: bool, required: bool) {
        let spec = if required { Spec::REQUIRED } else { Spec::OPTIONAL };
        let Some(name) = self.str_field(cap, key, at, spec) else {
            return;
        };
        let path = format!("{at}.{key}");
        match commands.get(&name) {
            None => self.fail(&path, format!("no command {}", repr_str(&name))),
            Some(command) if truthy(command.get("write")) != write => {
                let shape = if write { "write" } else { "read" };
                self.fail(&path, format!("command {} is not a {shape}", repr_str(&name)))
            }
            Some(_) => {}
        }
    }

    /// A reply offset: an index into a 64-byte reply.
    fn offset(&mut self, cap: &Value, key: &str, at: &str, required: bool) {
        let spec = if required { Spec::REQUIRED } else { Spec::OPTIONAL };
        self.field(cap, key, at, Type::Int, spec.range(0, 63));
    }

    fn report_lengths(&mut self, obj: &Value, at: &str) {
        for (k, n) in self.items(obj, "report_lengths", at, true, 1).into_iter().enumerate() {
            if !int_of(n).is_some_and(|n| (8..=1024).contains(&n)) {
                self.fail(
                    &format!("{at}.report_lengths[{k}]"),
                    format!("{} is not a report length", repr(n)),
                );
            }
        }
    }
}

/// Each object's `key` (null where it is missing); entries that are not objects are left out.
fn values_of(list: &[&Value], key: &str) -> Vec<Value> {
    list.iter()
        .filter(|v| v.is_object())
        .map(|v| v.get(key).cloned().unwrap_or(Value::Null))
        .collect()
}

/// An integer, not a bool and not a fraction.
fn int_of(value: &Value) -> Option<i64> {
    value.as_i64()
}

/// Whether a value counts as set: not missing, null, false, zero or empty.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn lower_hex(c: u8) -> bool {
    c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
}

fn hex2(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(lower_hex)
}

fn hex4(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(lower_hex)
}

/// "hh hh ...": one space between pairs.
fn hex_bytes(s: &str) -> bool {
    s.split(' ').all(hex2)
}

fn rgb(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(lower_hex)
}

/// A model or receiver id: lower-case words joined by single hyphens ("keris-ii-origin").
fn model_id(s: &str) -> bool {
    s.split('-')
        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
}

/// YYYY-MM-DD (digits only; the calendar is not checked).
/// A GitHub issue or pull request of this repository: `#123`.
fn issue(s: &str) -> bool {
    s.len() > 1 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_digit())
}

fn date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn repr_opt_str(s: &Option<String>) -> String {
    crate::text::quote_opt(s.as_deref())
}

/// `('a', 'b')`; one name gets the trailing comma, `('a',)`.
fn tuple(names: &[&str]) -> String {
    let inner: Vec<String> = names.iter().map(|n| repr_str(n)).collect();
    if inner.len() == 1 {
        format!("({},)", inner[0])
    } else {
        format!("({})", inner.join(", "))
    }
}
