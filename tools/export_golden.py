#!/usr/bin/env python3
"""Golden snapshots: what the Python core answers today, written to tests/golden/*.json.

The Rust core (docs/rust-core.md) must give the same answers: its tests read these files. test_golden.py checks
that the files still equal what the Python core gives, so they cannot drift from the code that made them. A change in
behaviour shows up as a diff here: run this script, review the diff, commit it with the change.

    python3 tools/export_golden.py            # (re)write tests/golden/
    python3 tools/export_golden.py --check    # exit 1 if a file differs (CI runs test_golden.py instead)

Nothing is sent to any device: the CLI snapshots run against a fake receiver that answers with protocol.json's
captures. Inputs are built from each model's devices.json parameters, plus values just outside them (refusals).

Files (byte strings as hex, "51 37 00", like protocol.json):
  allowlist.json  per command: which models accept it as a read / write, the owning capability, echo length and
                  the acknowledgement of a write that is not echoed
  framing.json    the HID routes (Targets), the packet per route and length, refused packets, echo search
  builders.json   builder output (packets) or the refusal message, per model and capability, for a grid of inputs
  parses.json     every protocol.json reply parsed (battery, mouse and keyboard settings, BlueZ), firmware versions
  changes.json    typical edits: packets built on a read, the reads, and the read-back verdict for several answers
  state.json      key presets (built-in, file read / save), remembered keyboard lighting, low-battery notices
  cli.json        squire.py output (--json and text) against the fake receiver
"""
import contextlib
import copy
import io
import json
import os
import sys
import tempfile
from dataclasses import asdict
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
GOLDEN = ROOT / "tests" / "golden"
# Writes nothing to the real state folder (keyboard-lighting.json, the device lock).
os.environ.setdefault("SQUIRE_STATE_DIR", tempfile.mkdtemp(prefix="squire-golden-state-"))
# The snapshots are the Python core's answers, even where the Rust module (squirelib/rust.py) is built.
os.environ["SQUIRE_CORE"] = "python"
sys.path.insert(0, str(ROOT))

from squirelib import core, firmware, protocol, session  # noqa: E402
from squirelib.bluetooth import parse_bluez_objects  # noqa: E402
from squirelib.settings import KeyboardSettings, MouseSettings  # noqa: E402

PROTOCOL = json.loads((ROOT / "protocol.json").read_text())
MODELS = [d.id for d in core.DEVICES.devices]


def hx(data) -> str:
    return bytes(data).hex(" ")


def unhex(text: str) -> bytes:
    return bytes.fromhex(text)


def attempt(call):
    """{"ok": result} or {"refused": message}: a refusal is a ValueError with the message Squire shows. Inputs are
    chosen so the message is Squire's own, not one from Python's parsing (int(), bytes.fromhex()), which another
    language could not repeat; test_golden.py checks that."""
    try:
        return {"ok": call()}
    except ValueError as error:
        return {"refused": str(error)}


def entry(inputs: dict, call, render=lambda packets: [hx(p) for p in packets]) -> dict:
    result = attempt(call)
    return {**inputs, **({"packets": render(result["ok"])} if "ok" in result else result)}


def settings_dict(settings) -> dict:
    """A settings object without the fields that only label it (name, connection) or hold raw replies."""
    data = asdict(settings)
    for key in ("name", "connection", "raw"):
        data.pop(key, None)
    return data


# --- builders ----------------------------------------------------------------------------------------------------

def _power(cap):
    minutes = list(cap.power_off_codes) + [0, 4, 15]
    levels = list(cap.warning_levels) + [0, 5, 15, 60, 101]
    return {"command": [entry({"args": [m, w]}, lambda m=m, w=w: [cap.command(m, w)]) for m in minutes for w in levels]}


def _polling(cap):
    return {"command": [entry({"args": [hz]}, lambda hz=hz: [cap.command(hz)])
                        for hz in list(cap.write_hz) + [0, 333, 2000, 8000]]}


def _sensor(cap):
    low, high = min(cap.tuning_degrees), max(cap.tuning_degrees)
    return {"snapping_command": [entry({"args": [on]}, lambda on=on: [cap.snapping_command(on)]) for on in (True, False)],
            "tuning_command": [entry({"args": [d]}, lambda d=d: [cap.tuning_command(d)])
                               for d in range(low - 10, high + 11)]}


def _dpi(cap):
    stages = range(0, cap.stages + 2)
    values = [cap.min - 50, cap.min, cap.min + 25, cap.min + cap.step, 800, 1600, cap.max, cap.max + cap.step]
    colours = ["#ff0000", "ABCDEF", "#1234"]
    return {"command": [entry({"args": [s, d, c]}, lambda s=s, d=d, c=c: [cap.command(s, d, c)])
                        for s in stages for d in values for c in colours],
            "active_stage_command": [entry({"args": [s]}, lambda s=s: [cap.active_stage_command(s)]) for s in stages],
            "stage_count_command": [entry({"args": [s]}, lambda s=s: [cap.stage_count_command(s)]) for s in stages]}


def _led_zones(cap):
    modes = [m["name"] for m in cap.params["modes"]] + ["bogus"]
    calls = [(z, m, 50, "#ff8800") for z in list(cap.zones) + ["front"] for m in modes]
    calls += [("logo" if "logo" in cap.zones else cap.zones[0], "static", b, "#FF8800") for b in (-1, 0, 1, 100, 101)]
    calls += [(cap.zones[0], "static", 50, c) for c in ("#000000", "ff8800", "#1234", "#12345678")]
    return {"command": [entry({"args": list(a)}, lambda a=a: [cap.command(*a)]) for a in calls]}


def _surface(cap):
    presets = sorted(cap.surfaces)
    unknown = next(i for i in range(256) if i not in cap.surface_params)
    ids = [None, cap.no_surface] + presets[:2] + [unknown]
    calls = [(lo, i, p) for lo in list(cap.liftoff_codes) + ["mid"] for i in ids
             for p in (cap.surface_params.get(presets[0]), None, "1c 34")]
    return {"liftoff_command": [entry({"args": list(a)}, lambda a=a: [cap.liftoff_command(*a)]) for a in calls],
            "surface_command": [entry({"args": [i, lo]}, lambda i=i, lo=lo: [cap.surface_command(i, lo)])
                                for i in presets + [cap.no_surface, unknown] for lo in cap.liftoff_codes]}


def _kb_sleep(cap):
    return {"command": [entry({"args": [m]}, lambda m=m: [cap.command(m)]) for m in list(cap.codes) + [0, 4, 15]]}


def _kb_warning(cap):
    return {"command": [entry({"args": [p]}, lambda p=p: [cap.command(p)]) for p in list(cap.levels) + [5, 15, 60, 101]]}


def _kb_lighting(cap):
    """value() normalises the options, packets() builds the chunks: recorded together, as Squire calls them."""
    calls = []
    for effect in cap.effects:
        speeds = cap.speeds.get(cap.effect_read(effect), {})
        calls += [{"effect": effect, "brightness": 50, "color": "#00ff00", "speed": s} for s in [None, *speeds]]
    calls += [{"effect": "bogus", "brightness": 50}, {"effect": "breathing", "brightness": 50, "speed": "medium"},
              {"effect": "off", "brightness": 90, "color": "#ff0000"}]
    calls += [{"effect": "static", "brightness": b} for b in (-1, 0, 100, 101)]
    calls += [{"effect": "static", "brightness": 50, "color": c} for c in (None, "#ABCDEF", "abcdef", "#1234", "red")]
    for effect in ("rainbow", "ripple"):
        if effect not in cap.speeds:
            continue
        gradients = list(cap.gradients) + [
            "1:ff0000,50:00ff00,100:0000ff", "1:FF0000, 100:0000FF", "1:ff0000",
            ",".join(f"{p}:ff0000" for p in (1, 10, 20, 30, 40, 50, 60, 70)), "50:ff0000,10:00ff00",
            "0:ff0000,100:00ff00", "1:ff0000,101:00ff00", "1:ff0000,100:zz0000", "nope"]
        calls += [{"effect": effect, "brightness": 50, "gradient": g} for g in gradients]
        calls += [{"effect": effect, "brightness": 50, "direction": d}
                  for d in list(cap.directions[effect]) + ["left-to-right", "north"]]
        calls += [{"effect": effect, "brightness": 50, "thickness": t} for t in list(cap.thickness) + ["huge"]]
    if "quicksand" in cap.speeds:
        calls += [{"effect": "quicksand", "brightness": 50, "direction": d}
                  for d in list(cap.directions["quicksand"]) + ["left"]]
        calls += [{"effect": "quicksand", "brightness": 50, "mode": m} for m in list(cap.quicksand_modes) + ["double"]]
    for effect in ("starry-night", "current", "raindrop"):
        if effect not in cap.speeds:
            continue
        calls += [{"effect": effect, "brightness": 50, "color": "#00ff00", "mode": m, "color2": c2, "background": bg}
                  for m in list(cap.colour_modes) + ["twin"] for c2 in (None, "#112233")
                  for bg in (None, "#000000", "#334455")]
    rows = []
    for kwargs in calls:
        result = attempt(lambda kwargs=kwargs: cap.value(**kwargs))
        if "refused" in result:
            rows.append({"kwargs": kwargs, **result})
        else:
            rows.append({"kwargs": kwargs, "value": result["ok"], "packets": [hx(p) for p in cap.packets(result["ok"])]})
    return {"value+packets": rows}


def _per_key(cap):
    first, last = cap.keys[0], cap.keys[-1]
    specs = ["all=ff0000", f"{first:02x}=ff0000,{cap.keys[8]:02x}=00ff00", f"{first:02x}=FF0000, {last:02x}=0000ff",
             "00=ff0000", f"{last + 1:02x}=ff0000", f"{first:02x}=1234", f"{first:02x}", ""]
    keys_value = []
    for spec in specs:
        result = attempt(lambda spec=spec: cap.keys_value(spec))
        if "ok" in result:
            result = {"keys": {f"{k:02x}": hx(c).replace(" ", "") for k, c in sorted(result["ok"].items())}}
        keys_value.append({"spec": spec, **result})
    sets = {"one key": [first], "14 keys": list(cap.keys[:14]), "15 keys": list(cap.keys[:15]), "all keys": list(cap.keys)}
    packets = [{"keys": name, "packets": [hx(p) for p in cap.packets({k: (0x12, 0x34, 0x56) for k in keys})]}
               for name, keys in sets.items()]
    key_ids = {str(iso).lower(): [f"{k:02x}" for k in cap.key_ids(iso)] for iso in (True, False, None)}
    return {"keys_value": keys_value, "packets": packets, "key_ids (iso true / false / null)": key_ids}


GRIDS = {"power": _power, "polling": _polling, "sensor": _sensor, "dpi": _dpi, "led_zones": _led_zones,
         "surface": _surface, "kb_sleep": _kb_sleep, "kb_warning": _kb_warning, "kb_lighting": _kb_lighting,
         "per_key": _per_key}


def builders() -> dict:
    out = {}
    for model in MODELS:
        caps = core.CAPABILITIES[model]
        out[model] = {cap.name: GRIDS[cap.name](cap) for cap in caps if cap.name in GRIDS}
    return out


# --- allowlist ---------------------------------------------------------------------------------------------------

def _protocol_packets(node, found: list) -> None:
    """Every captured write in protocol.json (keys "packet" / "packets"), without its report ID."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "packet" and isinstance(value, str):
                found.append(unhex(value))
            elif key == "packets" and isinstance(value, list):
                found.extend(unhex(v) for v in value if isinstance(v, str))
            else:
                _protocol_packets(value, found)
    elif isinstance(node, list):
        for value in node:
            _protocol_packets(value, found)


def _strip_report_id(packet: bytes) -> bytes:
    return packet[1:] if packet and packet[0] in (0x00, 0x02, 0x03) else packet


def _built_commands(snapshot: dict) -> list:
    out = []
    for per_model in snapshot.values():
        for per_cap in per_model.values():
            for rows in per_cap.values():
                for row in rows if isinstance(rows, list) else ():
                    out.extend(unhex(p) for p in row.get("packets", []))
    return out


def allowlist(built: dict) -> dict:
    """Every command any model reads, any builder makes or protocol.json holds, and near misses of the reads, the
    write prefixes and one built command per capability and length: one byte changed (+1, ff), one byte short, one
    byte long. Plus commands never to be sent."""
    mutated = []
    for model in core.DEVICES.devices:
        mutated += list(model.reads(confirmed=False).values())
        for c in model.data["commands"]:
            mutated += [unhex(p) for p in c.get("prefixes", [])]
    samples = {}
    for command in _built_commands(built):
        for model in MODELS:
            owner = core.CAPABILITIES[model].owner_of(command)
            if owner is not None:
                samples.setdefault((model, owner.name, command[:4] if owner.name == "kb_lighting" else b"",
                                    len(command)), command)
    mutated += list(samples.values())
    captured = []
    _protocol_packets({k: v for k, v in PROTOCOL.items() if "writes" in k}, captured)
    seen, ordered = set(), []

    def add(command: bytes):
        if command not in seen:
            seen.add(command)
            ordered.append(command)

    for command in mutated:
        add(command)
    for command in _built_commands(built) + [_strip_report_id(p) for p in captured]:
        add(command)
    for command in mutated:
        add(command[:-1])
        add(command + b"\x00")
        for i in range(len(command)):
            add(command[:i] + bytes([(command[i] + 1) & 0xFF]) + command[i + 1:])
            add(command[:i] + b"\xff" + command[i + 1:])
    for command in (b"\x50\x02", b"\x50\x02\x00", b"\x51\x31\x05\x00\x01", b"\x51\x36\x00\x00\x01",
                    b"\x51\x29\x00\x00\xff\x00\x00", b"\x51", b""):   # switch profile, debounce, 51 36, 51 29
        add(command)
    # gradient stops at position 0 (positions are 1..100 %): no near miss above makes one
    for text in ("51 2c 04 02 3e 64 00 00 02 02 00 ff 00 00 64 00 00 ff",
                 "51 2c 04 02 3e 64 00 00 02 02 01 ff 00 00 64 00 00 ff",
                 "51 2c 04 01 00 ff 00 00", "51 2c 04 01 01 ff 00 00"):
        add(unhex(text))
    rows = []
    for command in ordered:
        row = {"command": hx(command), "read": [m for m in MODELS if command in core.ALLOWED_READS[m]],
               "write": [m for m in MODELS if core.is_allowed_write(command, m)]}
        owners = {m: core.CAPABILITIES[m].owner_of(command) for m in MODELS}
        row["owner"] = {m: cap.name for m, cap in owners.items() if cap is not None}
        row["echo"] = {m: core.DEVICES.by_id(m).echo_length(command) for m in set(row["read"] + row["write"])}
        row["echo"] = dict(sorted(row["echo"].items(), key=lambda kv: MODELS.index(kv[0])))
        row["reply"] = {m: hx(r) for m in MODELS if (r := core.CAPABILITIES[m].reply_expected(command)) is not None}
        rows.append({k: v for k, v in row.items() if v or k in ("command", "read", "write")})
    return {"_comment": "read / write: model ids that accept the command; owner: capability whose write prefix it "
                        "starts with (longest prefix); echo: bytes of the command the reply echoes; reply: the "
                        "acknowledgement of a write that is not echoed.",
            "confirmed_write_prefixes": {m: [hx(p) for p in core.CAPABILITIES[m].confirmed_prefixes] for m in MODELS},
            "save_command": {m: hx(core.CAPABILITIES[m].save_command or b"") for m in MODELS},
            "commands": rows}


# --- framing -----------------------------------------------------------------------------------------------------

def framing(built: dict) -> dict:
    targets = []
    for t in core.TARGETS:
        model = core.DEVICES.by_id(t.device)
        writes = [unhex(r["packets"][0]) for rows in built.get(t.device, {}).values() for rs in rows.values()
                  if isinstance(rs, list) for r in rs if r.get("packets")][:1]
        packets = [{"command": hx(c), "write": False, "length": n,
                    "packet": hx(core.packet(t.report_id, c, n, device=t.device))}
                   for c in model.reads().values() for n in t.report_lens]
        packets += [{"command": hx(c), "write": True, "length": n,
                     "packet": hx(core.packet(t.report_id, c, n, write=True, device=t.device))}
                    for c in writes for n in t.report_lens]
        other = next(m for m in core.DEVICES.devices if m.id != t.device)
        refusals = [(t.report_id, other.read("battery"), False, "the other model's read"),
                    (t.report_id, b"\x50\x02", True, "switch profile"),
                    (next(o.report_id for o in core.TARGETS if o.device == other.id and o.report_id is not None),
                     t.query, False, "the other model's report ID")]
        if writes:
            refusals += [(t.report_id, writes[0], False, "a write sent as a read"),
                         (t.report_id, t.query, True, "a read sent as a write")]
        refused = [{"why": why, "report_id": rid, "command": hx(c), "write": w,
                    **attempt(lambda rid=rid, c=c, w=w: core.packet(rid, c, t.report_lens[0], write=w,
                                                                    device=t.device))}
                   for rid, c, w, why in refusals]
        for r in refused:
            r.pop("ok", None)
        targets.append({"device": t.device, "connection": t.connection, "pid": f"{t.pid:04x}",
                        "interface": t.interface, "report_id": t.report_id, "report_lens": list(t.report_lens),
                        "query": hx(t.query), "kind": t.kind, "packets": packets, "refusals": refused})
    replies = [(v["reply"], v["query"], v["report_id"]) for v in PROTOCOL["vectors"]]
    for section, rid in (("mouse_settings", 3), ("mouse_settings_wired", None)):
        replies += [(c["reply"], hx(core.MOUSE.read(c["command"])), rid) for c in PROTOCOL[section]["captures"]]
    for section, rid in (("captures", 2), ("captures_wired", None)):
        replies += [(c["reply"], hx(core.KEYBOARD.read(c["command"])), rid)
                    for c in PROTOCOL["keyboard_settings"][section]]
    replies += [("03 ff aa 00", "12 07", 3), ("ff aa 00 00", "12 07", None), ("02 ff aa 00", "12 07", 3),
                ("03 12 07 00", "12 07", 3), ("00 00 12 07", "12 07", None)]
    echo = [{"reply": r if len(r) <= 60 else r[:60] + "…", "query": q, "report_id": rid,
             "find_echo": protocol.find_echo(unhex(r), unhex(q)), "is_error": protocol.is_error(unhex(r), rid)}
            for r, q, rid in replies]
    for e, (r, _, _) in zip(echo, replies):
        e["reply"] = r     # whole reply: the echo search looks at [0] and [1] only, but parses need all of it
    return {"_comment": "packets: core.packet() per route and length; refused: the message packet() raises; echo: "
                        "protocol.find_echo / is_error per reply.",
            "targets": targets, "echo": echo}


# --- parses ------------------------------------------------------------------------------------------------------

def _payload(reply: str, query: bytes) -> bytes:
    data = unhex(reply)
    base = protocol.find_echo(data, query)
    assert base is not None, reply
    return data[base:]


def parses() -> dict:
    battery = []
    for v in PROTOCOL["vectors"]:
        model = core.DEVICES.by_kind(v["device"])
        cap = core.CAPABILITIES[model.id]["battery"]
        reply = unhex(v["reply"])
        base = protocol.find_echo(reply, unhex(v["query"]))
        percent, charging = cap.reading(reply, base)
        battery.append({"device": model.id, "connection": v["connection"], "reply": v["reply"], "base": base,
                        "percent": percent, "charging": charging, "low_warning": cap.warning(reply, base)})

    def one(kind, name, reply):
        model = core.DEVICES.by_kind(kind)
        s = MouseSettings("", "") if kind == "mouse" else KeyboardSettings("", "")
        parse = core.parse_mouse_settings if kind == "mouse" else core.parse_keyboard_settings
        parse(s, name, _payload(reply, model.read(name)))
        return {"device": model.id, "read": name, "reply": reply, "settings": settings_dict(s)}

    mouse = [one("mouse", c["command"], c["reply"]) for section in ("mouse_settings", "mouse_settings_wired")
             for c in PROTOCOL[section]["captures"]]
    ks = PROTOCOL["keyboard_settings"]
    keyboard = [one("keyboard", c["command"], c["reply"]) for c in ks["captures"] + ks["captures_wired"]]
    keyboard += [one("keyboard", "battery", c["reply"]) for c in ks["sleep_captures"]]
    gearlink = firmware.parse_gearlink(PROTOCOL["firmware"]["gearlink"]["answer"])
    versions = ["1.00.10", "01.00.10", "1.00.11", "01.00.9", "7.00.07", "07.00.08", "1.0", "1.00.10.1", "", None, "x.1"]
    return {"_comment": "settings: one reply parsed into fresh settings (core.parse_*_settings); full_read: the "
                        "Omni captures in read order, as read_settings fills one object.",
            "battery": battery, "mouse": mouse, "keyboard": keyboard,
            "full_read": {core.MOUSE.id: settings_dict(mouse_before()),
                          core.KEYBOARD.id: settings_dict(keyboard_before())},
            "bluez": [asdict(b) for b in parse_bluez_objects(PROTOCOL["bluetooth"]["bluez_linux"]["objects"])],
            "firmware": {"parse_gearlink": {pid: asdict(p) for pid, p in gearlink.items()},
                         "is_newer (published, installed)": [[a, b, firmware.is_newer(a, b)]
                                                             for a in versions for b in versions],
                         "shown": [[v, firmware.shown(v)] for v in versions]}}


def mouse_before() -> MouseSettings:
    """The mouse as the Omni captures show it: the battery reply, then every settings read."""
    s = MouseSettings("", "")
    v = next(v for v in PROTOCOL["vectors"] if v["device"] == "mouse" and v["report_id"] == 3)
    core.parse_mouse_settings(s, "battery", _payload(v["reply"], unhex(v["query"])))
    for c in PROTOCOL["mouse_settings"]["captures"]:
        core.parse_mouse_settings(s, c["command"], _payload(c["reply"], core.MOUSE.read(c["command"])))
    return s


def keyboard_before() -> KeyboardSettings:
    s = KeyboardSettings("", "")
    ks = PROTOCOL["keyboard_settings"]
    v = next(v for v in PROTOCOL["vectors"] if v["device"] == "keyboard" and v["report_id"] == 2)
    core.parse_keyboard_settings(s, "battery", _payload(v["reply"], unhex(v["query"])))
    for c in (ks["captures"][0], next(c for c in ks["captures"] if c["command"] == "layout")):
        core.parse_keyboard_settings(s, c["command"], _payload(c["reply"], core.KEYBOARD.read(c["command"])))
    return s


# --- changes -----------------------------------------------------------------------------------------------------

def _set(**fields):
    def mutate(s):
        for key, value in fields.items():
            setattr(s, key, value)
    return mutate


def _led(zone, **fields):
    def mutate(s):
        s.leds[zone] = {**s.leds.get(zone, {}), **fields}
    return mutate


def _xy(stage, x, y=None, color=None):
    def mutate(s):
        s.dpi_xy[stage - 1] = [x, x if y is None else y]
        if color:
            s.dpi_colors[stage - 1] = color
    return mutate


def changes() -> dict:
    """Each case: an edit, the settings it is built on (`before`: the Omni captures, maybe altered), and answers
    the read-back might give (`after`: before with these fields changed). Recorded: the packets commands(before)
    gives or its refusal, the reads, extract(before) and matches(extract(after), extract(before)) per answer."""
    m, k = core.CAPABILITIES[core.MOUSE.id], core.CAPABILITIES[core.KEYBOARD.id]
    kbl = k["kb_lighting"]
    surface_id = sorted(m["surface"].surfaces)[0]
    unknown_surface = next(i for i in range(256) if i not in m["surface"].surface_params)
    preset = _set(surface_id=surface_id, surface_params=m["surface"].surface_params[surface_id])
    none = lambda s: None   # noqa: E731
    cases = [
        ("power 5 min, 30 %", "mouse", lambda: m["power"].change(5, 30), None,
         {"wanted": _set(power_off_minutes=5, low_warning=30), "only delay": _set(power_off_minutes=5),
          "unchanged": None}),
        ("power never, 10 %", "mouse", lambda: m["power"].change(None, 10), None,
         {"wanted": _set(power_off_minutes=None, low_warning=10), "unchanged": None}),
        ("polling 500 Hz", "mouse", lambda: m["polling"].change(500), None,
         {"wanted": _set(polling_hz=500), "unchanged": None}),
        ("angle snapping on", "mouse", lambda: m["sensor"].snapping_change(True), None,
         {"wanted": _set(angle_snapping=True), "unchanged": None}),
        ("angle tuning -10", "mouse", lambda: m["sensor"].tuning_change(-10), None,
         {"wanted": _set(angle_tuning=-10), "other value": _set(angle_tuning=10), "unchanged": None}),
        ("logo static 80 % green", "mouse", lambda: m["led_zones"].change("logo", "static", 80, "#00FF00"), None,
         {"wanted": _led("logo", mode="static", brightness=80, color="#00ff00"),
          "other colour": _led("logo", mode="static", brightness=80, color="#ff0000"),
          "other brightness": _led("logo", mode="static", brightness=79, color="#00ff00"), "unchanged": None}),
        ("side off", "mouse", lambda: m["led_zones"].change("side", "off", 0), None,
         {"off, any brightness": _led("side", mode="off", brightness=37, color="#123456"), "unchanged": None}),
        ("wheel colour cycle", "mouse", lambda: m["led_zones"].change("wheel", "color-cycle", 60, "#ff0000"), None,
         {"colour ignored": _led("wheel", mode="color-cycle", brightness=60, color="#000000"),
          "other brightness": _led("wheel", mode="color-cycle", brightness=61, color="#ff0000"), "unchanged": None}),
        ("dpi stage 2 = 1600, colour kept", "mouse", lambda: m["dpi"].change(2, 1600), None,
         {"wanted": _xy(2, 1600), "colour changed": _xy(2, 1600, color="#123456"), "only X": _xy(2, 1600, 800),
          "unchanged": None}),
        ("dpi stage 1 = 3200, blue", "mouse", lambda: m["dpi"].change(1, 3200, "#0000FF"), None,
         {"wanted": _xy(1, 3200, color="#0000ff"), "colour kept": _xy(1, 3200), "unchanged": None}),
        ("dpi stage 1 with X != Y", "mouse", lambda: m["dpi"].change(1, 3200), _xy(1, 800, 1600), {}),
        ("dpi not read", "mouse", lambda: m["dpi"].change(1, 3200), _set(dpi_xy=[], dpi_colors=[]), {}),
        ("active stage 2 of 4", "mouse", lambda: m["dpi"].active_stage_change(2), _set(dpi_stage=1, dpi_stage_count=4),
         {"wanted": _set(dpi_stage=2), "count changed too": _set(dpi_stage=2, dpi_stage_count=3), "unchanged": None}),
        ("active stage 3 of 2", "mouse", lambda: m["dpi"].active_stage_change(3), _set(dpi_stage=1, dpi_stage_count=2),
         {}),
        ("stage count 3, active 2", "mouse", lambda: m["dpi"].stage_count_change(3),
         _set(dpi_stage=2, dpi_stage_count=4), {"wanted": _set(dpi_stage_count=3), "unchanged": None}),
        ("stage count 1, active 2", "mouse", lambda: m["dpi"].stage_count_change(1),
         _set(dpi_stage=2, dpi_stage_count=4), {}),
        ("lift-off high, no surface", "mouse", lambda: m["surface"].liftoff_change("high"),
         _set(liftoff="low", surface_id=m["surface"].no_surface, surface_params=None),
         {"wanted": _set(liftoff="high"), "surface lost": _set(liftoff="high", surface_id=surface_id),
          "unchanged": None}),
        ("lift-off high, preset surface", "mouse", lambda: m["surface"].liftoff_change("high"), preset,
         {"wanted": _set(liftoff="high"), "unchanged": None}),
        ("lift-off high, unknown surface", "mouse", lambda: m["surface"].liftoff_change("high"),
         _set(surface_id=unknown_surface, surface_params="01 02 03"), {}),
        ("surface preset, keeps lift-off high", "mouse", lambda: m["surface"].surface_change(surface_id),
         _set(liftoff="high", surface_id=m["surface"].no_surface, surface_params=None),
         {"wanted": _set(surface_id=surface_id, surface_params=m["surface"].surface_params[surface_id]),
          "lift-off reset": _set(liftoff="low", surface_id=surface_id,
                                 surface_params=m["surface"].surface_params[surface_id]),
          "unchanged": None}),
        ("surface over an unknown one", "mouse", lambda: m["surface"].surface_change(surface_id),
         _set(surface_id=unknown_surface, surface_params="01 02 03"), {}),
        ("keyboard sleep 5 min", "keyboard", lambda: k["kb_sleep"].change(5), None,
         {"wanted": _set(sleep_minutes=5), "unchanged": None}),
        ("keyboard warning never", "keyboard", lambda: k["kb_warning"].change(0), None,
         {"wanted": _set(low_warning=0), "unchanged": None}),
        ("keyboard static red", "keyboard", lambda: kbl.change(kbl.value("static", 100, "#ff0000")), None,
         {"wanted": _set(light_mode="static"), "profile switched": _set(light_mode="static", profile=2),
          "unchanged": None}),
        ("keyboard rainbow", "keyboard", lambda: kbl.change(kbl.value("rainbow", 80, gradient="sunset")), None,
         {"wanted": _set(light_mode="rainbow"), "unchanged": None}),
        ("keyboard off", "keyboard", lambda: kbl.change(kbl.value("off", 100)), None,
         {"reads static": _set(light_mode="static"), "unchanged": None}),
        ("per-key colours", "keyboard", lambda: k["per_key"].change(k["per_key"].keys_value("01=ff0000,09=00ff00")),
         None, {"effect changed": _set(light_mode="static"), "profile switched": _set(profile=3), "not read": none}),
    ]
    rows = []
    for name, kind, make, alter, afters in cases:
        before_settings = mouse_before() if kind == "mouse" else keyboard_before()
        if alter:
            alter(before_settings)
        change = make()
        before = change.extract(before_settings)
        row = {"name": name, "device": core.DEVICES.by_kind(kind).id, "reads": list(change.reads),
               "before": before}
        result = attempt(lambda: change.commands(before))
        row.update({"packets": [hx(p) for p in result["ok"]]} if "ok" in result else result)
        verdicts = {}
        for label, mutate in afters.items():
            after_settings = copy.deepcopy(before_settings)
            after = None
            if mutate is not none:
                if mutate:
                    mutate(after_settings)
                after = change.extract(after_settings)
            verdicts[label] = {"after": after, "matches": change.matches(after, before)}
        if verdicts:
            row["read_back"] = verdicts
        rows.append(row)
    return {"_comment": "before: extract() of the settings the edit is built on; packets: commands(before) (or "
                        "refused); read_back: matches(after, before) for answers the read-back might give.",
            "changes": rows}


# --- state files and rules ---------------------------------------------------------------------------------------

def _with_file(text, call):
    """call(path) with a temporary file holding `text` (None: no file); returns (result, file text after)."""
    with tempfile.TemporaryDirectory(prefix="squire-golden-file-") as folder:
        path = Path(folder) / "state.json"
        if text is not None:
            path.write_text(text)
        result = call(path)
        return result, (path.read_text() if path.exists() else None)


def state() -> dict:
    """Squire's own files (key presets, remembered keyboard lighting) and the low-battery notice rule."""
    from squirelib import lighting_memory, notify, presets
    from squirelib.session import Battery

    def shown_keys(keys: dict) -> dict:
        return {f"{k:02x}": v for k, v in sorted(keys.items())}

    builtin = {str(iso).lower(): {name: shown_keys(keys) for name, keys in presets.builtin_key_presets(iso).items()}
               for iso in (True, False, None)}
    files = [
        json.dumps({"version": 1, "presets": {"Mine": {"keys": {"01": "#FF0000", "09": "00ff00"}},
                                              "  ": {"keys": {"01": "#ff0000"}},
                                              "Bad colour": {"keys": {"01": "red"}},
                                              "Outside": {"keys": {"00": "#ff0000"}},
                                              "No keys": {}}}),
        "not json", json.dumps({"presets": []}), json.dumps({"version": 1}), None]
    key_files = [{"file": text,
                  "presets": {n: shown_keys(k) for n, k in _with_file(text, presets.key_presets)[0].items()}}
                 for text in files]
    saved = []
    for name, keys in (("Mine", {0x01: "#FF0000", 0x09: "00ff00"}), ("  ", {0x01: "#ff0000"}),
                       ("gaming", {0x01: "#ff0000"}), ("Empty", {}), ("Outside", {0x00: "#ff0000"}),
                       ("Bad", {0x01: "#1234"})):
        result, after = _with_file(files[0], lambda path, n=name, k=keys: attempt(
            lambda: presets.save_key_preset(n, k, path)))
        saved.append({"name": name, "keys": shown_keys(keys), **({"file": after} if "ok" in result else result)})
    colours = {name: {f"{k:02x}": hx(c).replace(" ", "") for k, c in sorted(
        presets.key_preset_colours({0x01: "#ff0000", 0x12: "#00ff00"}, iso).items())}
        for name, iso in (("iso", True), ("ansi", False))}

    stored_v1 = json.dumps({"profiles": {
        "1": {"effect": "reactive", "brightness": 75, "color": "#E01B24", "speed": "fast"},
        "2": {"effect": "rainbow", "brightness": 80, "gradient": "1:FF0000,100:0000ff", "direction": "left-to-right"},
        "3": {"effect": "starry-night", "brightness": 50, "color": "#00ff00", "mode": "double"},
        "4": {"effect": "off", "brightness": 100},
        "5": {"effect": "bogus", "brightness": 50}}})
    stored_v2 = json.dumps({"version": 2, "profiles": {
        "1": {"effect": "reactive", "brightness": 75, "color": "#e01b24", "speed": "fast"},
        "2": {"effect": "static", "brightness": 101, "color": "#ffffff"}}})
    lookups = [(stored_v1, p, e) for p, e in ((1, "reactive"), (1, "static"), (2, "rainbow"), (3, "starry-night"),
                                              (4, "static"), (5, "bogus"), (6, "static"), (None, "static"),
                                              (1, None))]
    lookups += [(stored_v2, 1, "reactive"), (stored_v2, 2, "static"), ("not json", 1, "static"),
                (json.dumps({"version": 2}), 1, "static"), (None, 1, "static")]
    remembered = [{"file": text, "profile": p, "effect": e,
                   "value": _with_file(text, lambda path, p=p, e=e:
                                       lighting_memory.remembered_keyboard_light(p, e, path))[0]}
                  for text, p, e in lookups]
    value = core.CAPABILITIES[core.KEYBOARD.id]["kb_lighting"].value("breathing", 60, "#123456")
    remember = [{"file": text, "profile": 2, "value": value,
                 "after": json.loads(_with_file(text, lambda path: lighting_memory.remember_keyboard_light(
                     2, value, path))[1])}
                for text in (stored_v1, stored_v2, "not json", None)]

    def battery(device, percent, charging=False, warning=None):
        return Battery(device, device.title(), "omni", percent, charging, low_warning=warning)
    steps = [
        ("above the level", [battery("mouse", 50, warning=20), battery("keyboard", 30)]),
        ("falls to the level", [battery("mouse", 20, warning=20), battery("keyboard", 20)]),
        ("stays low: no second notice", [battery("mouse", 15, warning=20), battery("keyboard", 19)]),
        ("asleep keeps the flag", [battery("mouse", None), battery("keyboard", 19)]),
        ("charging resets", [battery("mouse", 15, charging=True, warning=20), battery("keyboard", 19)]),
        ("low again", [battery("mouse", 15, warning=20), battery("keyboard", 25)]),
        ("never warn (0)", [battery("mouse", 5, warning=0), battery("keyboard", 10, warning=0)]),
        ("own level 50", [battery("mouse", 45, warning=50), battery("keyboard", 45)]),
    ]
    low = []
    with tempfile.TemporaryDirectory(prefix="squire-golden-low-") as folder:
        path = Path(folder) / "notified.json"
        for label, results in steps:
            sent = []
            notified = notify.check_low_battery(results, path, lambda title, body: sent.append([title, body]))
            low.append({"step": label, "results": [asdict(b) for b in results], "notified": notified,
                        "notices": sent, "state": json.loads(path.read_text()) if path.exists() else None})
    return {"_comment": "key_presets: built-in per layout (iso true / false / null), the presets file read and "
                        "saved, the colours a preset sends; lighting_memory: the remembered keyboard lighting per "
                        "profile and effect, and the file after remembering one; low_battery: check_low_battery "
                        "step by step with one state file.",
            "key_presets": {"builtin": builtin, "read": key_files, "save": saved, "colours": colours},
            "lighting_memory": {"remembered": remembered, "remember": remember},
            "low_battery": low}


# --- CLI ---------------------------------------------------------------------------------------------------------

class _FakeReceiver:
    """An Omni receiver with both devices on it, answering each read with its protocol.json capture."""

    def __init__(self):
        self.replies = {}
        for kind, rid in (("mouse", 3), ("keyboard", 2)):
            model = core.DEVICES.by_kind(kind)
            v = next(v for v in PROTOCOL["vectors"] if v["device"] == kind and v["report_id"] == rid)
            self.replies[(rid, model.read("battery"))] = unhex(v["reply"])
        for c in PROTOCOL["mouse_settings"]["captures"]:
            self.replies.setdefault((3, core.MOUSE.read(c["command"])), unhex(c["reply"]))
        for c in PROTOCOL["keyboard_settings"]["captures"]:
            self.replies.setdefault((2, core.KEYBOARD.read(c["command"])), unhex(c["reply"]))

    def enumerate(self, vendor_id, pid):
        if pid != core.PID_OMNI:
            return []
        return [{"path": b"fake-omni", "vendor_id": vendor_id, "product_id": pid, "usage_page": 0xFF00,
                 "interface_number": core.HID_INTERFACES[pid]}]

    def device(self):
        receiver = self

        class Device:
            pending = []

            def open_path(self, path):
                pass

            def write(self, data):
                data = bytes(data)
                reply = next((r for (rid, cmd), r in receiver.replies.items()
                              if data[0] == rid and data[1:].rstrip(b"\0") == cmd.rstrip(b"\0")), None)
                self.pending = [reply] if reply else []
                return len(data)

            def read(self, size, timeout):
                assert timeout > 0
                return list(self.pending.pop(0)) if self.pending else []

            def close(self):
                pass

        return Device()


def cli() -> dict:
    import squire
    runs = []
    for argv in (["--json"], ["--settings", "--json"], ["--keyboard-settings", "--json"], [], ["--settings"],
                 ["--keyboard-settings"], ["--swiftbar"]):
        out = io.StringIO()
        # An empty state folder per run: nothing remembered (lighting, notices) from another run or test.
        state = {"SQUIRE_STATE_DIR": tempfile.mkdtemp(prefix="squire-golden-cli-")}
        with mock.patch.object(session, "load_backend", _FakeReceiver), mock.patch.object(sys, "argv", ["squire.py", *argv]), \
                mock.patch.object(core, "IS_LINUX", False), mock.patch.dict(os.environ, state), \
                contextlib.redirect_stdout(out):
            code = squire.main()
        text = out.getvalue()
        runs.append({"argv": argv, "exit": code,
                     **({"json": json.loads(text)} if "--json" in argv else {"stdout": text.splitlines()})})
    return {"_comment": "squire.py against a fake Omni receiver with both devices on it (protocol.json captures).",
            "runs": runs}


# --- files -------------------------------------------------------------------------------------------------------

def render(obj, indent: int = 0) -> str:
    """JSON that diffs well: a value on one line if it fits in 120 columns, else one item per line."""
    flat = json.dumps(obj, ensure_ascii=False)
    if not isinstance(obj, (dict, list)) or not obj or indent + len(flat) <= 120:
        return flat
    pad = " " * (indent + 2)
    if isinstance(obj, dict):
        items = [f"{pad}{json.dumps(k, ensure_ascii=False)}: {render(v, indent + 2)}" for k, v in obj.items()]
        return "{\n" + ",\n".join(items) + "\n" + " " * indent + "}"
    return "[\n" + ",\n".join(pad + render(v, indent + 2) for v in obj) + "\n" + " " * indent + "]"


def snapshots() -> dict:
    """{file name: text} of every golden file."""
    built = builders()
    data = {"allowlist.json": allowlist(built), "framing.json": framing(built), "builders.json": built,
            "parses.json": parses(), "changes.json": changes(), "state.json": state(), "cli.json": cli()}
    return {name: render(value) + "\n" for name, value in data.items()}


def main() -> int:
    check = "--check" in sys.argv[1:]
    differ = []
    for name, text in snapshots().items():
        path = GOLDEN / name
        if check:
            if not path.exists() or path.read_text() != text:
                differ.append(name)
        else:
            GOLDEN.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
    if differ:
        print(f"differs from the Python core: {', '.join(differ)} (run tools/export_golden.py, review the diff)")
        return 1
    print("tests/golden/ is up to date" if check else f"wrote {GOLDEN.relative_to(ROOT)}/")
    return 0


if __name__ == "__main__":
    sys.exit(main())
