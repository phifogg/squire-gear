"""The firmware page's wording (squirelib/firmware.py): versions as shown, the status of a check, the page rows and the
status line, and the daily switch in firmware.json. The request, the comparison, the schedule and the notices are
the Rust core's (rust/crates/squire-core/tests/firmware.rs, squire-io); nothing here goes online."""
# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")

import json
import time
import unittest
from pathlib import Path

from squirelib import core, firmware  # noqa: E402

MS = core.MOUSE.id


def state_file() -> Path:
    """firmware.json where the core looks now: each test module sets its own SQUIRE_STATE_DIR when imported."""
    return Path(_os.environ["SQUIRE_STATE_DIR"]) / "firmware.json"


def check(installed, published, update=False, device=MS, name="ROG Keris II Origin", receiver_of=None):
    return firmware.Check(device, name, installed, published, update, receiver_of=receiver_of)


class VersionTests(unittest.TestCase):
    def test_parts(self):
        self.assertEqual(firmware.version_parts("01.00.10"), (1, 0, 10))
        self.assertEqual(firmware.version_parts("v1.00.10"), (1, 0, 10))
        with self.assertRaises(ValueError):
            firmware.version_parts("1.0a")


class DailyTests(unittest.TestCase):
    """The switch lives in the firmware state: the window writes it, the tray reads it every tick."""

    def tearDown(self):
        state_file().unlink(missing_ok=True)

    def test_off_by_default_and_switchable(self):
        self.assertFalse(firmware.daily(firmware.load_state()))
        firmware.set_daily(True)
        self.assertTrue(firmware.daily(firmware.load_state()))
        self.assertFalse(firmware.daily({"daily": "yes"}))   # only a real true counts

    def test_due_daily_with_hourly_retry(self):
        self.assertTrue(firmware.is_due(1000))                        # never checked
        state_file().write_text(json.dumps({"checked": 1000, "attempted": 1000}))
        self.assertFalse(firmware.is_due(1000 + 23 * 3600))
        self.assertTrue(firmware.is_due(1000 + 24 * 3600))
        state_file().write_text(json.dumps({"checked": 1000, "attempted": 1000 + 24 * 3600}))   # a failed try
        self.assertFalse(firmware.is_due(1000 + 24 * 3600 + 1800))
        self.assertTrue(firmware.is_due(1000 + 25 * 3600))


class PageRowTests(unittest.TestCase):
    def test_before_the_first_check(self):
        rows = firmware.page_rows(core.DEVICES.devices, {}, {core.KEYBOARD.id: "05.00.13"})
        self.assertEqual(rows, [("ROG Falchion RX LP", "05.00.13", "–", "unknown", "No source known yet"),
                                ("ROG Keris II Origin", "–", "–", "unknown", "Not checked yet")])

    def test_after_a_check(self):
        checks = [check("01.00.09", "1.00.10", update=True),
                  check("07.00.08", "7.00.07", device="rog-omni", name="ROG Omni receiver", receiver_of=MS)]
        rows = firmware.page_rows(core.DEVICES.devices, {"checks": [vars(c) for c in checks]}, {})
        self.assertEqual(rows[1:], [("ROG Keris II Origin", "01.00.09", "01.00.10", "update", "Update available"),
                                    ("ROG Omni receiver", "07.00.08", "07.00.07", "newer", "Newer than published")])

    def test_status(self):
        self.assertEqual(firmware.status(check("01.00.10", "1.00.10")), ("ok", "Up to date"))
        self.assertEqual(firmware.status(check("01.00.11", "1.00.10")), ("newer", "Newer than published"))
        self.assertEqual(firmware.status(check("01.00.09", "1.00.10", update=True)), ("update", "Update available"))
        self.assertEqual(firmware.status(check(None, "1.00.10")), ("unknown", "Not read (asleep?)"))
        self.assertEqual(firmware.status(check("01.00.10", None)), ("unknown", "Nothing published"))


class TextTests(unittest.TestCase):
    def test_shown(self):   # Gear Link writes 1.00.10, the devices 01.00.10: shown alike
        self.assertEqual([firmware.shown(v) for v in ("1.00.10", "01.00.10", "v7.0.7", None, "", "beta")],
                         ["01.00.10", "01.00.10", "07.00.07", "–", "–", "beta"])
        self.assertEqual(firmware.shown(None, "?"), "?")

    def test_status_line_date(self):   # ISO date, not a German day.month
        line = firmware.status_line({"checked": time.mktime((2026, 12, 5, 21, 39, 0, 0, 0, -1)), "checks": []})
        self.assertEqual(line, "Firmware up to date (checked 2026-12-05 21:39)")

    def test_status_line(self):
        self.assertEqual(firmware.status_line({}), "Firmware: not checked yet")
        state = {"checked": 1000, "checks": [vars(check("01.00.09", "1.00.10", update=True))]}
        self.assertEqual(firmware.status_line(state), "Firmware update: ROG Keris II Origin 01.00.10")


if __name__ == "__main__":
    unittest.main()
