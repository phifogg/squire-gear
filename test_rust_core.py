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


if __name__ == "__main__":
    unittest.main()
