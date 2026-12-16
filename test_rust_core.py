"""The Rust core behind squirelib (squirelib/rust.py, rust/crates/squire-py; docs/rust-core.md phase 7).

- The switch: which core answers (module, version, SQUIRE_CORE) and that squirelib.core routes reads, Apply and the
  firmware request to it, but never a fake device or a dry run. Runs without the module (a stand-in).
- Parity: every capability's Change carries an edit for which the Rust core builds the same packets as the Python
  builder (a grid over every model's parameters), and refuses what Python refuses. Needs the module
  (rust/scripts/build-linux-py.sh); skipped without it.
No hardware, nothing sent."""
# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")

import json
import os
import sys
import unittest
from dataclasses import asdict
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))
import squire  # noqa: E402
from squirelib import core, firmware, rust  # noqa: E402
from squirelib.capabilities import kb_lighting  # noqa: E402
from squirelib.session import Battery, WriteResult  # noqa: E402
from squirelib.settings import KeyboardSettings, MouseSettings  # noqa: E402

MC, KC = core.CAPABILITIES[core.MOUSE.id], core.CAPABILITIES[core.KEYBOARD.id]   # the mouse's / keyboard's capabilities


def fresh_switch(env: dict):
    """rust.module() decides again, under `env`."""
    return mock.patch.multiple(rust, _module=None, _checked=False, why_not=""), mock.patch.dict(os.environ, env)


def real_module():
    with mock.patch.object(rust, "_module", None), mock.patch.object(rust, "_checked", False), \
            mock.patch.dict(os.environ, {"SQUIRE_CORE": ""}):
        return rust.module()


RUST = real_module()


class SwitchTests(unittest.TestCase):
    def which(self, env, module=None, version=squire.__version__):
        stand_in = mock.Mock(version=mock.Mock(return_value=version))
        patches = fresh_switch(env)
        with patches[0], patches[1], mock.patch.dict(sys.modules, {"squire_rust": module or stand_in}):
            return rust.module(), rust.why_not, rust.name()

    def test_module_of_this_version_answers(self):
        found, why, name = self.which({"SQUIRE_CORE": ""})
        self.assertIsNotNone(found)
        self.assertEqual((why, name), ("", "rust"))

    def test_python_on_request(self):
        found, why, name = self.which({"SQUIRE_CORE": "python"})
        self.assertIsNone(found)
        self.assertEqual((why, name), ("SQUIRE_CORE=python", "python"))

    def test_a_stale_module_is_not_used(self):
        found, why, _ = self.which({"SQUIRE_CORE": ""}, version="0.0.1")
        self.assertIsNone(found)
        self.assertIn("rebuild", why)

    def test_without_the_module_python_answers(self):
        patches = fresh_switch({"SQUIRE_CORE": ""})
        with patches[0], patches[1], mock.patch.dict(sys.modules, {"squire_rust": None}):
            self.assertIsNone(rust.module())
            self.assertIn("not found", rust.why_not)


class RoutingTests(unittest.TestCase):
    """squirelib.core sends work to the Rust core when it answers; a fake device or a dry run stays in Python."""

    def setUp(self):
        self.stand_in = mock.Mock()
        patcher = mock.patch.object(rust, "module", return_value=self.stand_in)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_read_all(self):
        battery = {"device": core.MOUSE.id, "name": "Keris", "connection": "omni", "percent": 80, "charging": False,
                   "status": "ok", "low_warning": 20, "raw": "03 12 07", "kind": "mouse"}
        self.stand_in.read_all.return_value = json.dumps([battery])
        self.assertEqual(core.read_all(debug=True), [Battery(**battery)])
        self.stand_in.set_debug.assert_called_with(True)

    def test_settings(self):
        self.stand_in.read_settings.return_value = json.dumps({"name": "Keris", "connection": "omni", "leds": {}})
        self.assertEqual(core.read_mouse_settings(), MouseSettings("Keris", "omni"))
        self.stand_in.read_settings.assert_called_with(core.MOUSE.id)
        self.stand_in.read_settings.return_value = json.dumps({"name": "Falchion", "connection": "wired"})
        self.assertEqual(core.read_keyboard_settings(), KeyboardSettings("Falchion", "wired"))

    def test_apply_sends_the_edit(self):
        self.stand_in.write.return_value = json.dumps({
            "status": "ok", "sent": ["03 51 31 04 00 03"], "before": {"polling_hz": 500}, "after": {"polling_hz": 1000},
            "saved": True, "message": "", "settings": {"polling_hz": 1000}})
        result = core.apply_change(MC["polling"].change(1000), core.MOUSE.id, save=True)
        self.assertEqual(result, WriteResult("ok", ["03 51 31 04 00 03"], {"polling_hz": 500}, {"polling_hz": 1000},
                                             True, ""))
        device, edit, save = self.stand_in.write.call_args.args
        self.assertEqual((device, json.loads(edit), save), (core.MOUSE.id, {"kind": "polling", "hz": 1000}, True))

    def test_fake_device_and_dry_run_stay_in_python(self):
        with mock.patch.object(core.SESSIONS, "read_batteries", return_value=[]) as python_read:
            core.read_all(hid=object())
        python_read.assert_called_once()
        with mock.patch.object(core, "write_verified", return_value=WriteResult("dry-run")) as python_write:
            core.apply_change(MC["polling"].change(1000), core.MOUSE.id, dry_run=True)
            core.apply_change(MC["polling"].change(1000), core.MOUSE.id, hid=object())
        self.assertEqual(python_write.call_count, 2)
        self.stand_in.write.assert_not_called()
        self.stand_in.read_all.assert_not_called()

    def test_firmware_request(self):
        self.stand_in.fetch_gearlink.return_value = json.dumps([{"pid": "7180", "deviceFWVersion": "1.00.10"}])
        self.assertEqual(firmware.fetch_gearlink(["1c0c"])["1c0c"].device, "1.00.10")
        self.stand_in.fetch_gearlink.assert_called_with([0x1c0c])
        self.stand_in.fetch_gearlink.side_effect = RuntimeError("timed out")
        with self.assertRaises(OSError):   # firmware.run records a failed attempt for OSError
            firmware.fetch_gearlink(["1c0c"])


def edit_cases():
    """(model id, Change, value read before or None) over every model's parameters: what the windows send."""
    m, k = core.MOUSE.id, core.KEYBOARD.id
    led, power, polling, dpi = MC["led_zones"], MC["power"], MC["polling"], MC["dpi"]
    for zone in led.zones:
        for mode in led.write_modes:
            yield m, led.change(zone, mode, 50, "#3584E4"), None
    for minutes in power.power_off_codes:   # minutes -> code, None = never
        for level in power.warning_levels:
            yield m, power.change(minutes, level), None
    for hz in polling.write_hz:
        yield m, polling.change(hz), None
    yield m, MC["sensor"].snapping_change(True), None
    yield m, MC["sensor"].snapping_change(False), None
    for degrees in MC["sensor"].tuning_degrees:
        yield m, MC["sensor"].tuning_change(degrees), None
    surface = MC["surface"]
    on_a_surface = {"liftoff": "low", "surface_id": 0x0b, "surface_params": surface.surface_params[0x0b]}
    for liftoff in ("low", "high"):
        yield m, surface.liftoff_change(liftoff), on_a_surface
    for sid in surface.surface_params:
        yield m, surface.surface_change(sid), {**on_a_surface, "liftoff": "high"}
    for stage in range(1, dpi.stages + 1):
        for value, colour in ((dpi.min, None), (1600, "#00ff00"), (dpi.max, None)):
            yield m, dpi.change(stage, value, colour), {"dpi_xy": [800, 800], "color": "#ff0000"}
    stages = {"dpi_stage": 2, "dpi_stage_count": dpi.stages}
    for stage in range(1, dpi.stages + 1):
        yield m, dpi.active_stage_change(stage), stages
        yield m, dpi.stage_count_change(stage), {**stages, "dpi_stage": 1}
    for minutes in KC["kb_sleep"].codes:
        yield k, KC["kb_sleep"].change(minutes), None
    for percent in (0, 10, 20, 50):
        yield k, KC["kb_warning"].change(percent), None
    light = KC["kb_lighting"]
    for effect in [*light.speeds, kb_lighting.OFF]:
        for speed in light.speeds.get(effect, {None: 0}):
            yield k, light.change(light.value(effect, 75, "#e01b24", speed)), None
    for mode in light.colour_modes:
        yield k, light.change(light.value("starry-night", 60, "#112233", mode=mode, color2="#445566",
                                          background="#010203")), None
    for effect in ("rainbow", "ripple"):
        for name in light.gradients:
            for direction in light.directions[effect]:
                yield k, light.change(light.value(effect, 100, None, gradient=name, direction=direction,
                                                  thickness="low")), None
    for mode in light.quicksand_modes:
        for direction in light.directions["quicksand"]:
            yield k, light.change(light.value("quicksand", 40, None, direction=direction, mode=mode)), None
    keys = KC["per_key"].keys
    yield k, KC["per_key"].change({key: (0xff, 0, i) for i, key in enumerate(keys[:20])}), None
    yield k, KC["per_key"].change({keys[-1]: (1, 2, 3)}), None


@unittest.skipUnless(RUST, f"squire_rust not built ({rust.why_not}): rust/scripts/build-linux-py.sh")
class ParityTests(unittest.TestCase):
    def test_every_change_carries_an_edit_rust_builds_alike(self):
        count = 0
        for device, change, before in edit_cases():
            with self.subTest(edit=change.edit):
                self.assertIsNotNone(change.edit)
                with mock.patch.object(rust, "module", return_value=RUST):
                    got = rust.commands(device, change.edit, before)
                self.assertEqual([c.hex(" ") for c in got], [bytes(c).hex(" ") for c in change.commands(before)])
                count += 1
        self.assertGreaterEqual(count, 224)   # the grid above; a smaller count = a case lost

    def test_refusals_agree(self):
        refused = [(core.MOUSE.id, {"kind": "polling", "hz": 999}),
                   (core.MOUSE.id, {"kind": "led", "zone": "logo", "mode": "rainbow", "brightness": 50,
                                    "color": "#ffffff"}),
                   (core.MOUSE.id, {"kind": "power", "off_minutes": 4, "low_warning": 20}),
                   (core.KEYBOARD.id, {"kind": "kb_warning", "percent": 55}),
                   (core.MOUSE.id, {"kind": "kb_warning", "percent": 20}),   # not the mouse's
                   (core.MOUSE.id, {"kind": "switch_profile", "profile": 2})]
        for device, edit in refused:
            with self.subTest(edit=edit), mock.patch.object(rust, "module", return_value=RUST):
                with self.assertRaises(ValueError):
                    rust.commands(device, edit)

    def test_versions_agree(self):
        self.assertEqual(RUST.version(), squire.__version__)
        self.assertEqual(RUST.device_ids(), [d.id for d in core.DEVICES.devices])



@unittest.skipUnless(RUST, f"squire_rust not built ({rust.why_not}): rust/scripts/build-linux-py.sh")
class WindowParityTests(unittest.TestCase):
    """Phase 8 step 2: what the Linux window still takes from the Python core, answered alike by the Rust core."""

    def setUp(self):
        patcher = mock.patch.object(rust, "module", return_value=RUST)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_options_are_the_python_capabilities(self):
        m, k = rust.options(core.MOUSE.id), rust.options(core.KEYBOARD.id)
        self.assertEqual((m["id"], m["save_command"]), (core.MOUSE.id, MC.save_command.hex(" ")))
        self.assertEqual(k["save_command"], KC.save_command.hex(" "))
        self.assertEqual(m["led_zones"]["zones"], list(MC["led_zones"].zones))
        self.assertEqual(m["led_zones"]["write_modes"], list(MC["led_zones"].write_modes))
        dpi = MC["dpi"]
        self.assertEqual(m["dpi"], {"stages": dpi.stages, "min": dpi.min, "max": dpi.max, "step": dpi.step})
        self.assertEqual(m["polling"]["write_hz"], list(MC["polling"].write_hz))
        self.assertEqual(m["sensor"]["tuning_degrees"], list(MC["sensor"].tuning_degrees))
        surface = MC["surface"]
        self.assertEqual(m["surface"]["no_surface"], surface.no_surface)
        self.assertEqual([(x["id"], x["name"], x["params"]) for x in m["surface"]["surfaces"]],
                         [(i, name, surface.surface_params[i]) for i, name in surface.surfaces.items()])
        self.assertEqual(m["surface"]["liftoff"], list(surface.liftoff_codes))
        self.assertEqual(m["surface"]["no_surface_name"], surface.surface_name(surface.no_surface))
        self.assertEqual(m["power"]["power_off_minutes"], list(MC["power"].power_off_codes))
        self.assertEqual(m["power"]["warning_levels"], list(MC["power"].warning_levels))
        light = KC["kb_lighting"]
        self.assertEqual(k["kb_lighting"]["effects"], list(light.effects))
        for effect in light.effects:
            stored = light.effect_read(effect)   # "off" is a black static: static's speed
            self.assertEqual(k["kb_lighting"]["speeds"].get(effect, []), list(light.speeds.get(stored, {})), effect)
        self.assertEqual(k["kb_lighting"]["directions"], {e: list(d) for e, d in light.directions.items()})
        for key in ("thickness", "colour_modes", "quicksand_modes", "gradients"):
            self.assertEqual(k["kb_lighting"][key], list(getattr(light, key)), key)
        self.assertEqual(k["kb_sleep"]["minutes"], list(KC["kb_sleep"].codes))
        self.assertEqual(k["kb_warning"]["levels"], list(KC["kb_warning"].levels))
        per_key = KC["per_key"]
        self.assertEqual(k["per_key"]["keys"], list(per_key.keys))
        for name, iso in (("iso", True), ("ansi", False), ("unknown_layout", None)):
            self.assertEqual(k["per_key"][name], list(per_key.key_ids(iso)), name)
        self.assertNotIn("kb_lighting", m)
        self.assertNotIn("dpi", k)

    def test_demo_settings_parse_alike(self):
        """--demo: protocol.json's captures parsed by both cores (the window's demo_data / demo_keyboard)."""
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())
        for model, kind, section, cls, parse in (
                (core.MOUSE, "mouse", "mouse_settings", MouseSettings, core.parse_mouse_settings),
                (core.KEYBOARD, "keyboard", "keyboard_settings", KeyboardSettings, core.parse_keyboard_settings)):
            battery = next(v for v in data["vectors"] if v["device"] == kind and v["connection"] == "omni")
            replies = [("battery", bytes.fromhex(battery["reply"])[1:])]
            replies += [(c["command"], bytes.fromhex(c["reply"])[1:]) for c in data[section]["captures"]]
            python = cls(model.name, "omni")
            for name, payload in replies:
                parse(python, name, payload)
            self.assertEqual(asdict(rust.parse_settings(model.id, kind, "omni", replies)), asdict(python), kind)

    def test_show_bytes_frames_alike(self):
        cases = [(core.MOUSE.id, MC["polling"].change(1000)), (core.MOUSE.id, MC["power"].change(5, 20)),
                 (core.KEYBOARD.id, KC["kb_warning"].change(30)),
                 (core.KEYBOARD.id, KC["kb_lighting"].change(KC["kb_lighting"].value("rainbow", 80, None)))]
        for device, change in cases:
            for command in change.commands(None):
                for connection in ("omni", "wired"):
                    with self.subTest(device=device, connection=connection, command=command.hex(" ")):
                        route = core.target(device, connection)
                        python = core.packet(route.report_id, command, route.report_lens[0], write=True,
                                             device=device)
                        self.assertEqual(rust.packet(device, connection, command), bytes(python))
        with self.assertRaises(ValueError):
            rust.packet(core.MOUSE.id, "omni", bytes.fromhex("50 02"))

    def test_lighting_values_normalise_alike(self):
        light, device = KC["kb_lighting"], core.KEYBOARD.id
        stored = [light.value(e, 75, "#E01B24", sp) for e in light.speeds for sp in light.speeds[e]]
        stored += [light.value("starry-night", 60, "#112233", mode=mode, color2="#445566", background="#010203")
                   for mode in light.colour_modes]
        stored += [light.value(e, 100, None, gradient=g, direction=d, thickness="low")
                   for e in ("rainbow", "ripple") for g in light.gradients for d in light.directions[e]]
        stored += [light.value("quicksand", 40, None, direction=d, mode=m)
                   for m in light.quicksand_modes for d in light.directions["quicksand"]]
        stored.append(light.value(kb_lighting.OFF, 0, None))
        for value in stored:
            with self.subTest(value=value):
                self.assertEqual(rust.lighting_value(device, value), light.value_from(value))
        for bad in ({"effect": "lava", "brightness": 50}, {"effect": "static", "brightness": 101},
                    {"effect": "breathing", "brightness": 50, "speed": "warp"}):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    light.value_from(bad)
                with self.assertRaises(ValueError):
                    rust.lighting_value(device, bad)

    def test_key_presets_alike(self):
        from squirelib import presets
        device = core.KEYBOARD.id
        with _tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, {"SQUIRE_STATE_DIR": tmp}), \
                mock.patch.object(presets, "key_presets_file", lambda: Path(tmp) / "keyboard-keys.json"):
            for iso in (True, False, None):
                self.assertEqual(rust.key_presets(device, iso), presets.all_key_presets(iso), iso)
            rust.save_key_preset(device, "mine", {9: "#ff0000", 10: "#00FF00"})
            self.assertEqual(presets.key_presets(), {"mine": {9: "#ff0000", 10: "#00ff00"}})   # Python reads Rust's
            presets.save_key_preset("theirs", {17: "#0000ff"})
            self.assertEqual(rust.key_presets(device, True), presets.all_key_presets(True))   # and Rust Python's
            self.assertTrue(rust.delete_key_preset(device, "mine"))
            self.assertFalse(rust.delete_key_preset(device, "mine"))
            self.assertEqual(list(presets.key_presets()), ["theirs"])
            with self.assertRaises(ValueError):
                rust.save_key_preset(device, next(iter(presets.builtin_key_presets())), {9: "#ff0000"})

    def test_remembered_lighting_alike(self):
        from squirelib import lighting_memory
        light, device = KC["kb_lighting"], core.KEYBOARD.id
        value = light.value("starry-night", 100, "#ff0010", "slow", mode="single", background="#0000ff")
        with _tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, {"SQUIRE_STATE_DIR": tmp}), \
                mock.patch.object(lighting_memory, "keyboard_light_file", lambda: Path(tmp) / "keyboard-lighting.json"):
            self.assertIsNone(rust.remembered_lighting(device, 1, "starry-night"))
            rust.remember_lighting(device, 1, value)
            self.assertEqual(lighting_memory.remembered_keyboard_light(1, "starry-night"), value)   # Rust -> Python
            self.assertEqual(rust.remembered_lighting(device, 1, "starry-night"), value)
            self.assertIsNone(rust.remembered_lighting(device, 1, "breathing"))   # stale: another effect runs
            lighting_memory.remember_keyboard_light(2, light.value("static", 50, "#00ff00"))
            self.assertEqual(rust.remembered_lighting(device, 2, "static"),                    # Python -> Rust
                             lighting_memory.remembered_keyboard_light(2, "static"))

    def test_firmware_status_alike(self):
        Check = firmware.Check
        cases = [Check("keris-ii-origin", "Keris", "01.00.09", "1.00.10", True),
                 Check("keris-ii-origin", "Keris", "01.00.10", "1.00.10", False),
                 Check("rog-omni", "Omni", "07.00.08", "7.00.07", False, receiver_of="keris-ii-origin"),
                 Check("keris-ii-origin", "Keris", None, "1.00.10", False),
                 Check("keris-ii-origin", "Keris", "01.00.10", None, False)]
        for c in cases:
            with self.subTest(check=c):
                self.assertEqual(rust.firmware_status(asdict(c)), firmware.status(c))

    def test_firmware_daily_switch_and_due_alike(self):
        with _tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, {"SQUIRE_STATE_DIR": tmp}):
            path = Path(tmp) / "firmware.json"
            self.assertEqual(rust.firmware_state(), {})
            rust.set_firmware_daily(True)
            self.assertTrue(firmware.daily(firmware.load_state(path)))
            firmware.set_daily(False, path)
            self.assertEqual(rust.firmware_state(), {"daily": False})
            for checked, attempted, now in ((None, None, 0), (1000.0, 1000.0, 1000.0 + 3600), (0.0, 0.0, 24 * 3600),
                                            (0.0, 86000.0, 86400.0)):
                state = {k: v for k, v in (("checked", checked), ("attempted", attempted)) if v is not None}
                path.write_text(json.dumps(state))
                self.assertEqual(rust.firmware_due(now), firmware.is_due(state, now), (checked, attempted, now))


if __name__ == "__main__":
    unittest.main()
