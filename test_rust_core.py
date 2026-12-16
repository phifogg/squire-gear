"""squirelib as the shim over the Rust core (squirelib/rust.py, rust/crates/squire-py; docs/rust-core.md phase 8):

- the module: only the one built from this version answers; missing or stale is an ImportError naming the fix;
- routing: reads, Apply and the firmware check go to the module and come back as squirelib's dataclasses;
- capabilities: each one's choices come from the core's options, and each edit it builds gives the approved bytes
  (CLAUDE.md, protocol.json); the core refuses what it would refuse on a device.
Needs the module (rust/scripts/build-linux-py.sh). No hardware, nothing sent."""
# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")

import dataclasses
import json
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parent / "linux"))
import squire  # noqa: E402
import squire_settings as ui  # noqa: E402
from squirelib import core, firmware, notify, rust  # noqa: E402
from squirelib.results import Battery, WriteResult  # noqa: E402
from squirelib.settings import KeyboardSettings, MouseSettings  # noqa: E402

MC, KC = core.CAPABILITIES[core.MOUSE.id], core.CAPABILITIES[core.KEYBOARD.id]   # the mouse's / keyboard's capabilities
MS, KB = core.MOUSE.id, core.KEYBOARD.id
POLLING_1000 = MC["polling"].change(1000)   # built with the real module (RoutingTests stand one in)


class ModuleTests(unittest.TestCase):
    def which(self, module):
        with mock.patch.object(rust, "_module", None), mock.patch.dict(sys.modules, {"squire_rust": module}):
            return rust.module()

    def test_module_of_this_version_answers(self):
        stand_in = mock.Mock(version=mock.Mock(return_value=squire.__version__))
        self.assertIs(self.which(stand_in), stand_in)

    def test_a_stale_module_is_refused(self):
        with self.assertRaisesRegex(ImportError, "does not match Squire .*build-linux-py.sh"):
            self.which(mock.Mock(version=mock.Mock(return_value="0.0.1")))

    def test_a_missing_module_is_refused(self):
        with self.assertRaisesRegex(ImportError, "squire_rust not found.*build-linux-py.sh"):
            self.which(None)

    def test_the_built_module_is_this_version(self):
        self.assertEqual(rust.module().version(), squire.__version__)


class RoutingTests(unittest.TestCase):
    """squirelib.core hands reads, Apply and the firmware check to the module and turns its JSON into dataclasses."""

    def setUp(self):
        self.stand_in = mock.Mock()
        patcher = mock.patch.object(rust, "module", return_value=self.stand_in)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_read_all(self):
        battery = {"device": MS, "name": "Keris", "connection": "omni", "percent": 80, "charging": False,
                   "status": "ok", "low_warning": 20, "raw": "03 12 07", "kind": "mouse"}
        self.stand_in.read_all.return_value = json.dumps([battery])
        self.assertEqual(core.read_all(debug=True), [Battery(**battery)])
        self.stand_in.set_debug.assert_called_with(True)

    def test_settings(self):
        self.stand_in.read_settings.return_value = json.dumps({"name": "Keris", "connection": "omni", "leds": {}})
        self.assertEqual(core.read_mouse_settings(), MouseSettings("Keris", "omni"))
        self.stand_in.read_settings.assert_called_with(MS)
        self.stand_in.read_settings.return_value = json.dumps({"name": "Falchion", "connection": "wired"})
        self.assertEqual(core.read_keyboard_settings(), KeyboardSettings("Falchion", "wired"))

    def test_apply_sends_the_edit(self):
        self.stand_in.write.return_value = json.dumps({
            "status": "ok", "sent": ["03 51 31 04 00 03"], "before": {"polling_hz": 500}, "after": {"polling_hz": 1000},
            "saved": True, "message": "", "settings": {"polling_hz": 1000}})
        result = core.apply_change(POLLING_1000, MS, save=True)
        self.assertEqual(result, WriteResult("ok", ["03 51 31 04 00 03"], {"polling_hz": 500}, {"polling_hz": 1000},
                                             True, ""))
        device, edit, save = self.stand_in.write.call_args.args
        self.assertEqual((device, json.loads(edit), save), (MS, {"kind": "polling", "hz": 1000}, True))

    def test_firmware_run(self):
        check = {"device": MS, "name": "ROG Keris II Origin", "installed": "01.00.09", "published": "1.00.10",
                 "update": True, "note": "", "receiver_of": None}
        self.stand_in.firmware_run.return_value = json.dumps(
            {"checks": [check], "notices": [[MS, "ROG Keris II Origin: firmware 01.00.10 available", "Installed: …"]]})
        checks, notices = firmware.run()
        self.assertEqual(checks, [firmware.Check(**check)])
        self.assertEqual(notices, [(MS, "ROG Keris II Origin: firmware 01.00.10 available", "Installed: …")])
        self.stand_in.firmware_run.side_effect = RuntimeError("timed out")
        with self.assertRaises(OSError):   # the window and the tray show an OSError as a failed check
            firmware.run()

    def test_low_battery_notices_go_through_the_callers_notifier(self):
        self.stand_in.low_battery.return_value = [(KB, "ROG Falchion RX LP: battery low", "15% left")]
        shown = []
        told = notify.check_low_battery([Battery(KB, "ROG Falchion RX LP", "omni", 15)],
                                        notify=lambda *n: shown.append(n))
        self.assertEqual((told, shown), ([KB], [("ROG Falchion RX LP: battery low", "15% left")]))
        self.assertEqual(json.loads(self.stand_in.low_battery.call_args.args[0])[0]["percent"], 15)


class ModelTests(unittest.TestCase):
    def test_models_from_the_core(self):
        self.assertEqual([(m.id, m.kind) for m in core.DEVICES.devices],
                         [("falchion-rx-lp", "keyboard"), ("keris-ii-origin", "mouse")])
        self.assertTrue(core.MOUSE.has("led_zones") and core.MOUSE.firmware_source)
        self.assertFalse(core.KEYBOARD.has("dpi") or core.KEYBOARD.firmware_source)
        self.assertEqual((MC.save_command, KC.save_command), (b"\x50\x03", b"\x50\x55"))
        self.assertIn("kb_layout", KC)        # a capability without choices still answers `in`

    def test_choices_from_the_options(self):
        self.assertEqual(MC["led_zones"].zones, ("logo", "wheel", "side"))
        self.assertNotIn("rainbow", MC["led_zones"].write_modes)    # readable, not written
        self.assertEqual(MC["polling"].write_hz, {125: 0, 250: 1, 500: 2, 1000: 3})
        self.assertEqual(MC["power"].power_off_codes, (1, 2, 3, 5, 10, None))
        self.assertEqual(MC["surface"].surface_params[MC["surface"].no_surface], None)
        self.assertEqual(MC["surface"].surface_name(0x01), "ROG Sheath")
        self.assertEqual(MC["surface"].surface_name(0x63), "unknown (0x63)")
        self.assertEqual(KC["kb_sleep"].codes, {1: 0, 2: 1, 3: 2, 5: 3, 10: 4, None: 0xff})
        self.assertEqual(KC["kb_lighting"].speeds["static"], ("none",))
        self.assertEqual(KC["kb_lighting"].gradients["red"], ((14, "ff0029"), (100, "ff0029")))
        self.assertEqual(len(KC["per_key"].key_ids(True)), 69)    # ISO
        self.assertEqual(len(KC["per_key"].key_ids(False)), 68)   # ANSI
        self.assertEqual([len(row) for row in KC["per_key"].layouts["iso"]], [15, 15, 15, 15, 10])

    def test_surface_keeps_only_a_known_one(self):
        surface = MC["surface"]
        self.assertTrue(surface.keeps(surface.no_surface, None))
        self.assertTrue(surface.keeps(0x0b, "1a 32 20"))
        self.assertFalse(surface.keeps(0x63, "1a 32 20"))      # unknown: may be a calibration
        self.assertFalse(surface.keeps(0x0b, None))


class EditTests(unittest.TestCase):
    """Each capability's edit gives the bytes approved and confirmed on the devices (CLAUDE.md, protocol.json)."""

    def mouse(self, **fields):
        return dataclasses.replace(ui.demo_data()[1], **fields)

    def assertSends(self, change, *expected, settings=None):
        self.assertEqual([c.hex(" ") for c in change.commands(settings)], list(expected))

    def test_fixed_writes(self):
        self.assertSends(MC["led_zones"].change("logo", "static", 100, "#FF0000"), "51 28 00 00 00 64 ff 00 00 00 00 00")
        self.assertSends(MC["power"].change(5, 20), "51 37 00 00 03 00 14")
        self.assertSends(MC["polling"].change(500), "51 31 04 00 02")
        self.assertSends(MC["sensor"].snapping_change(True), "51 31 06 00 01")
        self.assertSends(MC["sensor"].tuning_change(-5), "51 31 0b 00 fb ff")
        self.assertSends(KC["kb_sleep"].change(5), "51 38 00 00 03")
        self.assertSends(KC["kb_warning"].change(0), "51 3a 00 00 00")
        light = KC["kb_lighting"]
        self.assertSends(light.change(light.value("off", 100)), "51 2c 00 00 ff 04 00 ff ff 00 00 00")
        self.assertSends(KC["per_key"].change({0x01: "#FF0000"}), "c0 81 01 00 01 ff 00 00")

    def test_writes_built_on_a_read(self):
        on_balteus = self.mouse(surface_id=0x0b, surface_params="1a 32 20", liftoff="low")
        self.assertSends(MC["surface"].liftoff_change("high"), "51 35 00 00 0b 01 00 1a 32 20", settings=on_balteus)
        self.assertSends(MC["surface"].surface_change(0x01), "51 35 00 00 01 00 00 1c 34 16", settings=on_balteus)
        s = self.mouse(dpi_stage=1, dpi_stage_count=4)
        self.assertSends(MC["dpi"].change(2, 1600, "#00FF00"), "51 31 01 00 1f 00 00 ff 00", settings=s)
        self.assertSends(MC["dpi"].active_stage_change(2), "51 31 09 00 02", settings=s)
        self.assertSends(MC["dpi"].stage_count_change(3), "51 31 0a 00 03", settings=s)
        with self.assertRaisesRegex(ValueError, "read first"):
            MC["dpi"].active_stage_change(2).commands()

    def test_refused_by_the_core(self):
        for build in (lambda: MC["polling"].change(333), lambda: MC["dpi"].change(1, 123),
                      lambda: MC["surface"].surface_change(0x63), lambda: KC["kb_warning"].change(15),
                      lambda: KC["kb_lighting"].value("static", 101), lambda: KC["per_key"].change({0x00: "#ffffff"})):
            with self.subTest(build=build), self.assertRaises(ValueError):
                build()
        unknown = self.mouse(surface_id=0x63, surface_params="00 00 00")
        with self.assertRaisesRegex(ValueError, "calibration"):
            MC["surface"].surface_change(0x01).commands(unknown)

    def test_show_bytes_framing(self):
        self.assertEqual(core.frame(MS, "omni", bytes.fromhex("51 31 04 00 02"))[:6].hex(" "), "03 51 31 04 00 02")
        self.assertEqual(len(core.frame(KB, "wired", bytes.fromhex("51 38 00 00 03"))), 65)
        with self.assertRaises(ValueError):    # a mouse command never reaches the keyboard
            core.frame(KB, "omni", bytes.fromhex("51 31 04 00 02"))


if __name__ == "__main__":
    unittest.main()
