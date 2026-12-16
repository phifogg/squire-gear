"""Firmware update check (squirelib/firmware.py): versions, Gear Link's URL and answer, the checks, the daily
schedule and the notices. No network: the fetch returns protocol.json `firmware.gearlink.answer` (2026-12-04);
the Swift tests (FirmwareTests) read the same vectors."""
# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")
_os.environ["SQUIRE_CORE"] = "python"   # these tests check the Python core; test_rust_core.py the Rust one

import json
import time
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import parse_qsl, urlsplit

from squirelib import core, firmware  # noqa: E402

VECTORS = json.loads((Path(__file__).parent / "protocol.json").read_text())["firmware"]
ANSWER = VECTORS["gearlink"]["answer"]
MS = core.MOUSE.id
RECEIVERS = {rid: r["name"] for rid, r in core.DEVICES.receivers.items()}
DAY, HOUR = firmware.CHECK_INTERVAL_S, firmware.RETRY_INTERVAL_S


def reader(installed):
    """read_installed: {model id: [firmware, receiver firmware]}; records the models read."""
    asked = []

    def read(model):
        asked.append(model)
        mine, receiver = installed.get(model, (None, None))
        return SimpleNamespace(firmware=mine, receiver_firmware=receiver)
    read.asked = asked
    return read


def fetcher(answer=ANSWER, error=None):
    sent = []

    def fetch(pids):
        sent.append(pids)
        if error:
            raise error
        return firmware.parse_gearlink(answer)
    fetch.sent = sent
    return fetch


class VersionTests(unittest.TestCase):
    def test_parts(self):
        self.assertEqual(firmware.version_parts("01.00.10"), (1, 0, 10))
        self.assertEqual(firmware.version_parts("v1.00.10"), (1, 0, 10))
        with self.assertRaises(ValueError):
            firmware.version_parts("1.0a")

    def test_vectors(self):
        for published, installed, newer in VECTORS["versions"]:
            with self.subTest(published=published, installed=installed):
                self.assertEqual(firmware.is_newer(published, installed), newer)


class GearLinkTests(unittest.TestCase):
    def test_url_sends_only_decimal_pids_and_windows(self):
        url = firmware.gearlink_url(VECTORS["gearlink"]["pids"])
        self.assertEqual(url, VECTORS["gearlink"]["url"])   # literal brackets get a 400 from the server
        self.assertEqual(parse_qsl(urlsplit(url).query), [("pids[]", "7180"), ("os", "Windows")])

    def test_parse(self):
        p = firmware.parse_gearlink(ANSWER)
        self.assertEqual(list(p), ["1c0c"])
        self.assertEqual((p["1c0c"].device, p["1c0c"].receiver, p["1c0c"].tool), ("1.00.10", "7.00.07", "1.00.06"))
        self.assertEqual(firmware.parse_gearlink([]), {})
        self.assertEqual(firmware.parse_gearlink([{"pid": "x"}, "junk", {"pid": "6862", "deviceFWVersion": 5}]),
                         {"1ace": firmware.Published()})
        with self.assertRaises(ValueError):
            firmware.parse_gearlink({"error": "Bad Request"})

    def test_no_pids_no_request(self):
        self.assertEqual(firmware.fetch_gearlink([]), {})


class CheckTests(unittest.TestCase):
    def test_vectors(self):
        for case in VECTORS["cases"]:
            with self.subTest(case["notes"]):
                checks = firmware.check(core.DEVICES.devices, RECEIVERS, reader(case["installed"]), fetcher())
                self.assertEqual([[c.device, c.installed, c.published, c.update] for c in checks], case["expect"])

    def test_only_models_with_a_source_are_read_and_asked_for_once(self):
        read, fetch = reader({MS: ["01.00.10", "07.00.08"]}), fetcher()
        firmware.check(core.DEVICES.devices, RECEIVERS, read, fetch)
        self.assertEqual(read.asked, [MS])      # the keyboard has no source: not even read
        self.assertEqual(fetch.sent, [["1c0c"]])

    def test_notes(self):
        omni = firmware.check(core.DEVICES.devices, RECEIVERS, reader({MS: ["01.00.10", "07.00.08"]}), fetcher())[1]
        self.assertEqual(omni.receiver_of, MS)
        self.assertIn("newer", omni.note)
        asleep = firmware.check(core.DEVICES.devices, RECEIVERS, reader({}), fetcher())
        self.assertTrue(all("not read" in c.note for c in asleep))

    def test_nothing_published(self):
        checks = firmware.check(core.DEVICES.devices, RECEIVERS, reader({MS: ["01.00.10", "07.00.08"]}), fetcher([]))
        self.assertEqual(len(checks), 1)        # no receiver line without a published version
        self.assertEqual((checks[0].published, checks[0].update, checks[0].note), (None, False, "nothing published"))


class ScheduleTests(unittest.TestCase):
    def test_daily_with_hourly_retry(self):
        now = 1_800_000_000
        self.assertTrue(firmware.is_due({}, now))
        self.assertFalse(firmware.is_due({"checked": now - DAY + 60}, now))
        self.assertTrue(firmware.is_due({"checked": now - DAY}, now))
        self.assertFalse(firmware.is_due({"checked": now - 2 * DAY, "attempted": now - HOUR + 60}, now))
        self.assertTrue(firmware.is_due({"checked": now - 2 * DAY, "attempted": now - HOUR}, now))


class RunTests(unittest.TestCase):
    """firmware.run: the state file, the once-per-version notices and the retry after a failure."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = Path(self.tmp.name) / "firmware.json"

    def tearDown(self):
        self.tmp.cleanup()

    def run_check(self, installed, now, answer=ANSWER, error=None):
        return firmware.run(core.DEVICES.devices, RECEIVERS, reader(installed), now, fetcher(answer, error), self.path)

    def test_notify_once_per_published_version(self):
        old = {MS: ["01.00.09", "07.00.02"]}
        _, fresh = self.run_check(old, 1000)
        self.assertEqual([c.device for c in fresh], [MS, "rog-omni"])
        _, fresh = self.run_check(old, 1000 + DAY)
        self.assertEqual(fresh, [])                      # same versions: no second notice
        newer = [dict(ANSWER[0], deviceFWVersion="1.00.11")]
        _, fresh = self.run_check(old, 1000 + 2 * DAY, answer=newer)
        self.assertEqual([(c.device, c.published) for c in fresh], [(MS, "1.00.11")])

    def test_success_records_the_result(self):
        self.run_check({MS: ["01.00.10", "07.00.08"]}, 1000)
        state = firmware.load_state(self.path)
        self.assertEqual((state["checked"], state["attempted"]), (1000, 1000))
        self.assertFalse(firmware.is_due(state, 1000 + HOUR))
        self.assertTrue(firmware.status_line(state).startswith("Firmware up to date"))

    def test_asleep_retries_in_an_hour(self):
        checks, fresh = self.run_check({}, 1000)
        state = firmware.load_state(self.path)
        self.assertNotIn("checked", state)
        self.assertEqual(state["attempted"], 1000)
        self.assertFalse(firmware.is_due(state, 1000 + 60))
        self.assertTrue(firmware.is_due(state, 1000 + HOUR))
        self.assertFalse(firmware.succeeded(checks))

    def test_network_error_is_recorded_and_raised(self):
        with self.assertRaises(OSError):
            self.run_check({MS: ["01.00.10", "07.00.08"]}, 1000, error=OSError("offline"))
        self.assertEqual(firmware.load_state(self.path), {"attempted": 1000, "daily": False})


class DailyTests(unittest.TestCase):
    """The switch lives in the firmware state: the window writes it, the tray reads it every tick."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = Path(self.tmp.name) / "firmware.json"

    def tearDown(self):
        self.tmp.cleanup()

    def test_off_by_default_and_switchable(self):
        self.assertFalse(firmware.daily(firmware.load_state(self.path)))
        firmware.set_daily(True, self.path)
        self.assertTrue(firmware.daily(firmware.load_state(self.path)))
        self.assertFalse(firmware.daily({"daily": "yes"}))   # only a real true counts

    def test_a_check_keeps_the_switch(self):
        firmware.set_daily(True, self.path)
        firmware.run(core.DEVICES.devices, RECEIVERS, reader({MS: ["01.00.10", "07.00.08"]}), 1000, fetcher(),
                     self.path)
        self.assertTrue(firmware.daily(firmware.load_state(self.path)))
        with self.assertRaises(OSError):
            firmware.run(core.DEVICES.devices, RECEIVERS, reader({}), 2000, fetcher(error=OSError("offline")),
                         self.path)
        self.assertTrue(firmware.daily(firmware.load_state(self.path)))


class PageRowTests(unittest.TestCase):
    def test_before_the_first_check(self):
        rows = firmware.page_rows(core.DEVICES.devices, {}, {core.KEYBOARD.id: "05.00.13"})
        self.assertEqual(rows, [("ROG Falchion RX LP", "05.00.13", "–", "unknown", "No source known yet"),
                                ("ROG Keris II Origin", "–", "–", "unknown", "Not checked yet")])

    def test_after_a_check(self):
        checks = firmware.check(core.DEVICES.devices, RECEIVERS, reader({MS: ["01.00.09", "07.00.08"]}), fetcher())
        rows = firmware.page_rows(core.DEVICES.devices, {"checks": [vars(c) for c in checks]}, {})
        self.assertEqual(rows[1:], [("ROG Keris II Origin", "01.00.09", "01.00.10", "update", "Update available"),
                                    ("ROG Omni receiver", "07.00.08", "07.00.07", "newer", "Newer than published")])

    def test_status(self):
        def one(installed, answer=ANSWER):
            return firmware.status(firmware.check(core.DEVICES.devices, RECEIVERS, reader(installed),
                                                  fetcher(answer))[0])
        self.assertEqual(one({MS: ["01.00.10", None]}), ("ok", "Up to date"))
        self.assertEqual(one({MS: ["01.00.11", None]}), ("newer", "Newer than published"))
        self.assertEqual(one({MS: ["01.00.09", None]}), ("update", "Update available"))
        self.assertEqual(one({}), ("unknown", "Not read (asleep?)"))
        self.assertEqual(one({MS: ["01.00.10", None]}, answer=[]), ("unknown", "Nothing published"))


class TextTests(unittest.TestCase):
    def test_shown(self):   # Gear Link writes 1.00.10, the devices 01.00.10: shown alike
        self.assertEqual([firmware.shown(v) for v in ("1.00.10", "01.00.10", "v7.0.7", None, "", "beta")],
                         ["01.00.10", "01.00.10", "07.00.07", "–", "–", "beta"])
        self.assertEqual(firmware.shown(None, "?"), "?")

    def test_status_line_date(self):   # ISO date, not a German day.month
        line = firmware.status_line({"checked": time.mktime((2026, 12, 5, 21, 39, 0, 0, 0, -1)), "checks": []})
        self.assertEqual(line, "Firmware up to date (checked 2026-12-05 21:39)")

    def checks(self, installed):
        return firmware.check(core.DEVICES.devices, RECEIVERS, reader(installed), fetcher())

    def test_notice(self):
        mouse = self.checks({MS: ["01.00.09", "07.00.02"]})[0]
        self.assertEqual(firmware.notice(mouse), ("ROG Keris II Origin: firmware 01.00.10 available",
                                                  "Installed: 01.00.09. " + firmware.HOW_TO_UPDATE))

    def test_status_line(self):
        self.assertEqual(firmware.status_line({}), "Firmware: not checked yet")
        state = {"checked": 1000, "checks": [vars(c) for c in self.checks({MS: ["01.00.09", "07.00.08"]})]}
        self.assertEqual(firmware.status_line(state), "Firmware update: ROG Keris II Origin 01.00.10")


if __name__ == "__main__":
    unittest.main()
