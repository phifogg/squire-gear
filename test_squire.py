# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")
_os.environ["SQUIRE_CORE"] = "python"   # these tests check the Python core; test_rust_core.py the Rust one

import json
import os
import sys
import tempfile
import types
import unittest
import unittest.mock
from pathlib import Path

import squire as rb
from squirelib import (  # noqa: E402,F401
    capabilities, core, lighting_memory, notify, protocol, registry, routes, session, settings, swiftbar, transport)
from squirelib.capabilities import kb_lighting  # noqa: E402,F401
from squirelib.transport import bluez  # noqa: E402,F401
import squirelib.bluetooth  # noqa: E402,F401  (bluetooth, presets, state, writes: fully qualified, the tests use
import squirelib.presets  # noqa: E402,F401   these names for locals)
import squirelib.state  # noqa: E402,F401
import squirelib.writes  # noqa: E402,F401
import squirelib.board as board_mod  # noqa: E402

MC, KC = core.CAPABILITIES[core.MOUSE.id], core.CAPABILITIES[core.KEYBOARD.id]   # the mouse's / keyboard's capabilities
# protocol.json names the builder of each write vector (the names Squire has always used; the Swift tests map them too)
BUILDERS = {
    "active_stage_command": MC["dpi"].active_stage_command, "dpi_command": MC["dpi"].command,
    "stage_count_command": MC["dpi"].stage_count_command, "angle_snapping_command": MC["sensor"].snapping_command,
    "angle_tuning_command": MC["sensor"].tuning_command, "liftoff_command": MC["surface"].liftoff_command,
    "surface_command": MC["surface"].surface_command, "polling_command": MC["polling"].command,
    "power_command": MC["power"].command, "keyboard_sleep_command": KC["kb_sleep"].command,
    "keyboard_warning_command": KC["kb_warning"].command,
    "keyboard_light_command": squirelib.writes.keyboard_light_command,
    "keyboard_light_commands": squirelib.writes.keyboard_light_commands,
}


# Devices are named by their model id (devices.json); the tests name them by kind and map here.
KB, MS = core.KEYBOARD.id, core.MOUSE.id
ID = {"keyboard": KB, "mouse": MS}


def battery(kind, *args, **kwargs):
    """A Battery for the one model of this kind (device = model id)."""
    return session.Battery(ID[kind], *args, kind=kind, **kwargs)


class FakeDevice:
    def __init__(self, replies, write_result=None, fail_lengths=()):
        self.replies = list(replies)
        self.written = []
        self.write_result = write_result
        self.fail_lengths = fail_lengths
        self.closed = False

    def open_path(self, path):
        self.path = path

    def write(self, data):
        self.written.append(bytes(data))
        if len(data) in self.fail_lengths:
            return -1
        return len(data) if self.write_result is None else self.write_result

    def read(self, size, timeout):
        assert timeout > 0, "hidapi treats timeout 0 as blocking forever"
        if timeout == transport.DRAIN_TIMEOUT_MS:
            return []  # nothing stale
        return self.replies.pop(0) if self.replies else []

    def close(self):
        self.closed = True


def kb_reply(pct, charging=0, rid=0x02):
    payload = bytearray(63)
    payload[0:2] = b"\x12\x01"
    payload[5] = pct
    payload[8] = charging
    payload[10] = pct
    return list(([rid] if rid is not None else []) + list(payload))


def mouse_reply(pct, charging=0, rid=0x03):
    payload = bytearray(63)
    payload[0:2] = b"\x12\x07"
    payload[4] = pct
    payload[9] = charging
    return list(([rid] if rid is not None else []) + list(payload))


OMNI_KB, OMNI_MOUSE, WIRED_KB, WIRED_MOUSE = core.TARGETS


class EchoTests(unittest.TestCase):
    """A reply counts only when it echoes as much of the command as devices.json says, so a late reply to the
    previous command is not taken for this one."""

    @staticmethod
    def reply(rid, *head):
        return [rid] + list(head) + [0] * (63 - len(head))

    def test_a_late_zone_reply_is_not_taken_for_the_next_zone(self):
        logo = self.reply(0x03, 0x12, 0x03, 0x00, 0x00, 0x02, 0x32, 0xFF, 0x00, 0x10)
        wheel = self.reply(0x03, 0x12, 0x03, 0x01, 0x00, 0x00, 0x48, 0x00, 0x00, 0xFF)
        ex = core.exchange(FakeDevice([logo, wheel]), OMNI_MOUSE, core.MOUSE_SETTINGS_QUERIES["led_wheel"])
        self.assertEqual((ex.status, ex.payload[:3].hex(" ")), ("ok", "12 03 01"))

    def test_a_late_lighting_echo_is_not_taken_for_the_next_write(self):
        static = squirelib.writes.keyboard_light_command("static", 50, "#00ff00")
        late = self.reply(0x02, 0x51, 0x2C, 0x03, 0x00)                 # the reactive write sent before
        echo = [0x02] + list(static) + [0] * (63 - len(static))
        ex = core.exchange(FakeDevice([late, echo]), OMNI_KB, static, write=True)
        self.assertEqual((ex.status, ex.payload[:4].hex(" ")), ("ok", "51 2c 00 00"))


class PacketTests(unittest.TestCase):
    def test_omni_keyboard_packet(self):
        p = core.build_packet(OMNI_KB, 64)
        self.assertEqual(len(p), 64)
        self.assertEqual(p[:3], b"\x02\x12\x01")
        self.assertEqual(set(p[3:]), {0})

    def test_omni_mouse_packet(self):
        self.assertEqual(core.build_packet(OMNI_MOUSE, 64)[:3], b"\x03\x12\x07")

    def test_wired_keyboard_packet_matches_falchion_light_framing(self):
        p = core.build_packet(WIRED_KB, 65)
        self.assertEqual(len(p), 65)
        self.assertEqual(p[:3], b"\x00\x12\x01")

    def test_only_query_commands_are_ever_built(self):
        for t in core.TARGETS:
            self.assertIn(t.query, (b"\x12\x01", b"\x12\x07"))


class QueryTests(unittest.TestCase):
    def test_keyboard_omni(self):
        b = core.query(FakeDevice([kb_reply(82)]), OMNI_KB)
        self.assertEqual((b.percent, b.charging, b.status), (82, False, "ok"))

    def test_keyboard_without_report_id_in_reply(self):
        b = core.query(FakeDevice([kb_reply(55, 1, rid=None)]), OMNI_KB)
        self.assertEqual((b.percent, b.charging), (55, True))

    def test_keyboard_fallback_to_byte5(self):
        r = kb_reply(70)
        r[1 + 10] = 0xFF  # invalid percentage byte
        self.assertEqual(core.query(FakeDevice([r]), OMNI_KB).percent, 70)

    def test_mouse_omni_charging(self):
        b = core.query(FakeDevice([mouse_reply(64, 1)]), OMNI_MOUSE)
        self.assertEqual((b.percent, b.charging), (64, True))

    def test_skips_unrelated_reports(self):
        event = [0x03, 0x12, 0x01, 0x05] + [0] * 60   # button event, not our echo
        b = core.query(FakeDevice([event, mouse_reply(40)]), OMNI_MOUSE)
        self.assertEqual(b.percent, 40)

    def test_error_reply_means_asleep(self):
        b = core.query(FakeDevice([[0x03, 0xFF, 0xAA] + [0] * 61]), OMNI_MOUSE)
        self.assertEqual((b.percent, b.status), (None, "asleep"))

    def test_error_followed_by_valid_reply_is_ok(self):
        # seen on real hardware: 02 ff aa immediately followed by the real reply
        b = core.query(FakeDevice([[0x02, 0xFF, 0xAA] + [0] * 61, kb_reply(78)]), OMNI_KB)
        self.assertEqual((b.percent, b.status), (78, "ok"))

    def test_zero_and_not_charging_means_asleep(self):
        self.assertEqual(core.query(FakeDevice([mouse_reply(0)]), OMNI_MOUSE).status, "asleep")

    def test_zero_but_charging_is_valid(self):
        b = core.query(FakeDevice([mouse_reply(0, 1)]), OMNI_MOUSE)
        self.assertEqual((b.percent, b.charging, b.status), (0, True, "ok"))

    def test_no_response(self):
        self.assertEqual(core.query(FakeDevice([]), OMNI_KB).status, "no-response")

    def test_write_failure(self):
        self.assertEqual(core.query(FakeDevice([], write_result=-1), OMNI_KB).status, "error")

    def test_wired_mouse_falls_back_to_64_bytes(self):
        dev = FakeDevice([mouse_reply(33, rid=None)], fail_lengths=(65,))
        b = core.query(dev, WIRED_MOUSE)
        self.assertEqual([len(w) for w in dev.written], [65, 64])
        self.assertEqual(b.percent, 33)


class RealCaptureTests(unittest.TestCase):
    """Replies captured from real hardware, shared with the Swift app via protocol.json."""

    def test_vectors(self):
        import json
        from pathlib import Path
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())
        targets = {("keyboard", 2): OMNI_KB, ("mouse", 3): OMNI_MOUSE, ("keyboard", None): WIRED_KB,
                   ("mouse", None): WIRED_MOUSE}   # protocol.json vectors name the device by kind
        for v in data["vectors"]:
            with self.subTest(device=v["device"]):
                reply = list(bytes.fromhex(v["reply"]))
                b = core.query(FakeDevice([reply]), targets[(v["device"], v["report_id"])])
                self.assertEqual((b.percent, b.charging), (v["expect"]["percent"], v["expect"]["charging"]))
                self.assertEqual(b.low_warning, v["expect"]["low_warning"])


class EnumerateAndReadAllTests(unittest.TestCase):
    def setUp(self):
        self.devices = {}
        infos = [
            # macOS lists one entry per collection; same path for the vendor interface
            {"path": b"omni-if2", "product_id": core.PID_OMNI, "usage_page": 0xFF00, "usage": 1, "interface_number": 2},
            {"path": b"omni-if2", "product_id": core.PID_OMNI, "usage_page": 0xFF01, "usage": 1, "interface_number": 2},
            {"path": b"omni-if0", "product_id": core.PID_OMNI, "usage_page": 0x0001, "usage": 6, "interface_number": 0},
        ]
        test = self

        class FakeHid(types.ModuleType):
            def enumerate(self, vid, pid):
                return [i for i in infos if pid in (0, i["product_id"])]

            def device(self):
                dev = FakeDevice([])
                orig_write = dev.write

                def write(data):
                    rid = data[0]
                    dev.replies = [kb_reply(90)] if rid == 0x02 else [mouse_reply(12)]
                    return orig_write(data)
                dev.write = write
                test.devices.setdefault("all", []).append(dev)
                return dev

        self.hid = FakeHid("hid")

    def test_paths_dedupe_and_skip_input_collections(self):
        self.assertEqual(core.enumerate_paths(self.hid, core.PID_OMNI), [b"omni-if2"])

    def test_read_all_via_omni(self):
        results = core.read_all(hid=self.hid)
        self.assertEqual([(b.device, b.percent) for b in results], [(KB, 90), (MS, 12)])
        self.assertTrue(all(d.closed for d in self.devices["all"]))
        self.assertTrue(all(d.path == b"omni-if2" for d in self.devices["all"]))


class ModelIdentityTests(unittest.TestCase):
    """Devices are named by model id, not kind: a second mouse model is a second device, and a device needs no Omni
    route (report IDs and lengths come from its own routes)."""

    def setUp(self):
        import copy
        data = json.loads((Path(__file__).parent / "devices.json").read_text())
        second = copy.deepcopy(next(d for d in data["devices"] if d["kind"] == "mouse"))
        second["id"], second["name"] = "test-mouse", "Test Mouse"
        second["routes"] = [{"connection": "wired", "pid": "1c99", "interface": 0, "report_lengths": [65]}]
        data["devices"].append(second)
        self.devices = registry.Registry(data)
        self.sessions = session.Sessions(
            self.devices, {d.id: capabilities.for_device(d) for d in self.devices.devices},
            routes.build_targets(self.devices), {d.id: core.SETTINGS_READERS[d.kind] for d in self.devices.devices})
        infos = [{"path": b"omni-if2", "product_id": core.PID_OMNI, "usage_page": 0xFF00, "interface_number": 2},
                 {"path": b"test-if0", "product_id": 0x1C99, "usage_page": 0xFF01, "interface_number": 0}]

        class FakeHid(types.ModuleType):
            def enumerate(self, vid, pid):
                return [i for i in infos if pid in (0, i["product_id"])]

            def device(self):
                dev = FakeDevice([])
                orig_write = dev.write

                def write(data):
                    rid = data[0]
                    dev.replies = [kb_reply(90) if rid == 0x02 else mouse_reply(12) if rid == 0x03
                                   else mouse_reply(55, rid=None)]
                    return orig_write(data)
                dev.write = write
                return dev

        self.hid = FakeHid("hid")

    def test_two_mice_are_two_devices(self):
        results = self.sessions.read_batteries(hid=self.hid)
        self.assertEqual([(b.device, b.kind, b.connection, b.percent) for b in results],
                         [(KB, "keyboard", "omni", 90), (MS, "mouse", "omni", 12),
                          ("test-mouse", "mouse", "wired", 55)])

    def test_a_device_without_an_omni_route(self):
        self.assertEqual(self.sessions.report_ids["test-mouse"], {None})
        command = MC["power"].command(3, 20)
        self.assertEqual(self.sessions.packet(None, command, 65, write=True, device="test-mouse")[:2].hex(" "), "00 51")
        with self.assertRaises(ValueError):   # 03 is the Keris's report ID on the Omni, not this mouse's
            self.sessions.packet(0x03, command, 64, write=True, device="test-mouse")
        result = self.sessions.write_verified(command, "battery", lambda s: None, lambda a, b: True, save=True,
                                              dry_run=True, device="test-mouse")
        self.assertEqual(result.sent, ["00 51 37 00 00 02 00 14 … (wired, 65 bytes)", "00 50 03 … (wired, 65 bytes)"])
        self.assertIsNone(self.sessions.target("test-mouse", "omni"))
        self.assertEqual(self.sessions.target("test-mouse", "wired").pid, 0x1C99)

    def test_best_reading_keeps_two_mice_apart(self):
        from squirelib import routes
        hid = [session.Battery(MS, "Keris", "omni", None, status="asleep", kind="mouse"),
               session.Battery("test-mouse", "Test", "wired", 40, kind="mouse")]
        ble = [session.Battery(MS, "Keris", "bluetooth", 70, kind="mouse")]
        merged = routes.best_reading(hid, ble, [KB, MS, "test-mouse"])
        self.assertEqual([(b.device, b.connection, b.percent) for b in merged],
                         [(MS, "bluetooth", 70), ("test-mouse", "wired", 40)])


def bluez_device(path, modalias, connected=True, percentage=None):
    interfaces = {"org.bluez.Device1": {"Name": {"type": "s", "data": "x"},
                                        "Modalias": {"type": "s", "data": modalias},
                                        "Connected": {"type": "b", "data": connected}}}
    if percentage is not None:
        interfaces["org.bluez.Battery1"] = {"Percentage": {"type": "y", "data": percentage}}
    return {path: interfaces}


class BluetoothTests(unittest.TestCase):
    """Linux: battery level of devices paired over Bluetooth, from BlueZ's org.bluez.Battery1 (protocol.json)."""

    def test_real_bluez_capture(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["bluetooth"]["bluez_linux"]
        results = squirelib.bluetooth.parse_bluez_objects(data["objects"])
        # protocol.json (shared with the Swift tests) names the device by kind
        self.assertEqual([{"device": b.kind, "connection": b.connection, "percent": b.percent, "status": b.status}
                          for b in results], data["expect"])
        self.assertEqual([b.device for b in results], [KB, MS])
        self.assertEqual([b.name for b in results], ["ROG Falchion RX LP", "ROG Keris II Origin"])
        self.assertFalse(results[0].charging)
        self.assertIsNone(results[0].low_warning)     # no warning level over Bluetooth

    def test_pids_match_the_mac_capture(self):
        devices = json.loads((Path(__file__).parent / "protocol.json").read_text())["bluetooth"]["devices"]
        self.assertEqual({int(d["product_id"], 16): ID[k] for k, d in devices.items()}, core.BLUETOOTH_PIDS)

    def test_modalias(self):
        self.assertEqual(squirelib.bluetooth._modalias_pid("usb:v0B05p1C0Fd0100"), 0x1C0F)
        self.assertIsNone(squirelib.bluetooth._modalias_pid("usb:v046Dp1B08d0001"))         # other vendor, same pid
        self.assertIsNone(squirelib.bluetooth._modalias_pid("bluetooth:v0B05p1B08d0001"))   # SIG vendor id space
        self.assertIsNone(squirelib.bluetooth._modalias_pid(""))
        self.assertIsNone(squirelib.bluetooth._modalias_pid("usb:vzzzz"))

    def test_mouse_levels_and_filters(self):
        objects = {}
        objects.update(bluez_device("/a", "usb:v0B05p1C0Fd0001", percentage=52))
        objects.update(bluez_device("/b", "usb:v0B05p1B08d0001", connected=False, percentage=40))   # not connected
        objects.update(bluez_device("/c", "usb:v0B05p1ACEd0001", percentage=99))                   # not a BT pid
        objects.update(bluez_device("/d", "usb:v054Cp0CE6d0100", percentage=70))                   # someone else
        objects["/org/bluez/hci0"] = {"org.bluez.Adapter1": {}}
        self.assertEqual([(b.device, b.percent, b.connection) for b in squirelib.bluetooth.parse_bluez_objects(objects)],
                         [(MS, 52, "bluetooth")])

    def test_zero_is_asleep_missing_is_no_response_out_of_range_is_error(self):
        self.assertEqual(squirelib.bluetooth.parse_bluez_objects(bluez_device("/a", "usb:v0B05p1B08d0001", percentage=0))[0].status,
                         "asleep")
        self.assertEqual(squirelib.bluetooth.parse_bluez_objects(bluez_device("/a", "usb:v0B05p1B08d0001"))[0].status, "no-response")
        b = squirelib.bluetooth.parse_bluez_objects(bluez_device("/a", "usb:v0B05p1B08d0001", percentage=200))[0]
        self.assertEqual((b.percent, b.status), (None, "error"))

    def test_merge_hid_wins(self):
        omni = battery("keyboard", "k", "omni", 70)
        ble = battery("keyboard", "k", "bluetooth", 60)
        self.assertEqual(core.merge_bluetooth([omni], [ble]), [omni])

    def test_merge_bluetooth_fills_asleep_or_missing(self):
        asleep = battery("keyboard", "k", "omni", None, status="asleep")
        kb = battery("keyboard", "k", "bluetooth", 60)
        mouse = battery("mouse", "m", "bluetooth", 52)
        self.assertEqual(core.merge_bluetooth([asleep], [mouse, kb]), [kb, mouse])
        no_reply = battery("mouse", "m", "bluetooth", None, status="no-response")
        self.assertEqual(core.merge_bluetooth([asleep], [no_reply]), [asleep, no_reply])
        self.assertEqual(core.merge_bluetooth([], []), [])

    def test_read_all_asks_bluetooth_only_for_a_missing_device(self):
        class NoHid:
            def enumerate(self, vid, pid):
                return []

        calls = []

        def ble(debug):
            calls.append(debug)
            return [battery("keyboard", "k", "bluetooth", 58)]

        results = core.read_all(hid=NoHid(), bluetooth=ble)
        self.assertEqual([(b.device, b.connection, b.percent) for b in results], [(KB, "bluetooth", 58)])
        self.assertEqual(calls, [False])

    def test_read_all_with_a_fake_hid_never_calls_busctl(self):
        with unittest.mock.patch.object(bluez.subprocess, "run", side_effect=AssertionError("busctl called")):
            class NoHid:
                def enumerate(self, vid, pid):
                    return []
            self.assertEqual(core.read_all(hid=NoHid()), [])

    def test_bluez_objects_tolerates_missing_busctl_and_bad_output(self):
        with unittest.mock.patch.object(bluez.subprocess, "run", side_effect=FileNotFoundError("busctl")):
            self.assertEqual(bluez.bluez_objects(), {})
        bad = types.SimpleNamespace(returncode=0, stdout="not json", stderr="")
        with unittest.mock.patch.object(bluez.subprocess, "run", return_value=bad):
            self.assertEqual(bluez.bluez_objects(), {})
        failed = types.SimpleNamespace(returncode=1, stdout="", stderr="Unit dbus-org.bluez.service not found")
        with unittest.mock.patch.object(bluez.subprocess, "run", return_value=failed):
            self.assertEqual(bluez.bluez_objects(), {})

    def test_bluez_objects_is_one_read_only_call(self):
        out = types.SimpleNamespace(returncode=0, stderr="", stdout=json.dumps(
            {"type": "a{oa{sa{sv}}}", "data": [bluez_device("/a", "usb:v0B05p1B08d0001", percentage=58)]}))
        with unittest.mock.patch.object(bluez.subprocess, "run", return_value=out) as run:
            self.assertIn("/a", bluez.bluez_objects())
        args = run.call_args.args[0]
        self.assertEqual(args[:3], ["busctl", "--system", "--json=short"])
        self.assertEqual(args[-2:], ["org.freedesktop.DBus.ObjectManager", "GetManagedObjects"])
        self.assertIn("timeout", run.call_args.kwargs)

    def test_connection_labels(self):
        self.assertEqual([routes.connection_label(c) for c in ("omni", "wired", "bluetooth")],
                         ["Omni receiver", "Wired", "Bluetooth"])


# Report descriptors read from /sys/class/hidraw/*/device/report_descriptor on Linux (Omni receiver)
OMNI_IF2_DESCRIPTOR = bytes.fromhex(
    "0602ff0901a101850109027508953f150026ff00810209037508953f150026ff009102c0"
    "0600ff0901a101850209027508953f150026ff00810209037508953f150026ff009102c0"
    "0601ff0901a101850309027508953f150026ff00810209037508953f150026ff009102c0")
OMNI_IF0_DESCRIPTOR = bytes.fromhex(  # boot keyboard: must never be opened
    "05010906a10185010508150025011901290595057501910295017503910305071500250119e029e775019508810275"
    "08950181010507150026ff0019002998750895068100c005010906a101850275019598150025010507190029988102c0")


class DescriptorTests(unittest.TestCase):
    def test_omni_vendor_interface(self):
        self.assertEqual(transport.descriptor_collections(OMNI_IF2_DESCRIPTOR),
                         [(0xFF02, 1), (0xFF00, 1), (0xFF01, 1)])

    def test_omni_keyboard_interface(self):
        self.assertEqual(transport.descriptor_collections(OMNI_IF0_DESCRIPTOR), [(1, 6), (1, 6)])

    def test_nested_collections_are_not_top_level(self):
        # page ff00, usage 1, collection(app) { usage 2, collection(logical) {} }, end
        d = bytes.fromhex("0600ff0901a1010902a102c0c0")
        self.assertEqual(transport.descriptor_collections(d), [(0xFF00, 1)])

    def test_extended_usage_carries_its_own_page(self):
        d = bytes.fromhex("0b06000100a101c0")  # usage 0x0001:0006 (4-byte), collection
        self.assertEqual(transport.descriptor_collections(d), [(1, 6)])

    def test_truncated_descriptor_does_not_crash(self):
        self.assertEqual(transport.descriptor_collections(b"\x06\x00"), [])


class HidrawBackendTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.sysfs = self.root / "sys" / "class" / "hidraw"
        self.add_node(7, 0x1ACE, 0, OMNI_IF0_DESCRIPTOR)
        self.add_node(9, 0x1ACE, 2, OMNI_IF2_DESCRIPTOR)
        self.add_node(12, 0x1C0C, 0, bytes.fromhex("05010902a101c0" "0601ff0901a101c0"))  # mixed
        self.add_node(3, 0x1939, 2, bytes.fromhex("0672ff09a1a101c0"), vid=0x0B05)
        self.add_node(1, 0x12E0, 3, OMNI_IF2_DESCRIPTOR, vid=0x1038)
        self.backend = transport.HidrawBackend(self.sysfs, self.root / "dev")

    def add_node(self, n, pid, iface, descriptor, vid=core.VID):
        usb_iface = self.root / "usb" / f"1-1:1.{iface}-{n}"
        hid_dev = usb_iface / f"0003:{vid:04X}:{pid:04X}.{n:04X}"
        hid_dev.mkdir(parents=True)
        (usb_iface / "bInterfaceNumber").write_text(f"{iface:02x}\n")
        (hid_dev / "uevent").write_text(f"DRIVER=hid-generic\nHID_ID=0003:0000{vid:04X}:0000{pid:04X}\n"
                                        f"HID_NAME=Test {pid:04x}\n")
        (hid_dev / "report_descriptor").write_bytes(descriptor)
        node = self.sysfs / f"hidraw{n}"
        node.mkdir(parents=True)
        (node / "device").symlink_to(hid_dev)

    def path(self, n):
        return str(self.root / "dev" / f"hidraw{n}").encode()

    def test_enumerate_filters_by_vid_pid_and_reads_interface(self):
        infos = self.backend.enumerate(core.VID, core.PID_OMNI)
        self.assertEqual([(i["path"], i["interface_number"]) for i in infos],
                         [(self.path(7), 0), (self.path(9), 2)])
        self.assertEqual(infos[1]["collections"], [(0xFF02, 1), (0xFF00, 1), (0xFF01, 1)])
        self.assertEqual(len(self.backend.enumerate(core.VID, 0)), 4)   # not the SteelSeries node

    def test_only_pure_vendor_nodes_are_opened(self):
        self.assertEqual(core.enumerate_paths(self.backend, core.PID_OMNI), [self.path(9)])
        # interface mixing mouse input and a vendor collection: never opened
        self.assertEqual(core.enumerate_paths(self.backend, core.PID_KERIS_II_ORIGIN), [])

    def test_permission_error_reports_no_access(self):
        class Denied(FakeDevice):
            def open_path(self, path):
                raise PermissionError(13, "Permission denied")

        backend = self.backend
        backend.device = lambda: Denied([])
        results = core.read_all(hid=backend)
        self.assertEqual([(b.device, b.status) for b in results], [(KB, "no-access"), (MS, "no-access")])


class HidrawDeviceTests(unittest.TestCase):
    def setUp(self):
        self.r, self.w = os.pipe()
        self.dev = transport.HidrawDevice()
        self.dev.fd = self.r
        self.addCleanup(os.close, self.w)
        self.addCleanup(self.dev.close)

    def test_read_returns_one_report(self):
        os.write(self.w, b"\x02\x12\x01")
        self.assertEqual(self.dev.read(65, 50), [2, 0x12, 1])

    def test_read_times_out_empty(self):
        self.assertEqual(self.dev.read(65, 10), [])

    def test_zero_timeout_is_refused(self):
        with self.assertRaises(ValueError):
            self.dev.read(65, 0)


def settings_reply(command, fields, rid=0x03):
    """Reply that echoes `command`; fields = {index relative to the echo: byte}."""
    payload = bytearray(63)
    payload[0:len(command)] = command
    for index, value in fields.items():
        payload[index] = value
    return list(([rid] if rid is not None else []) + list(payload))


def le16(value):
    return {0: value & 0xFF, 1: value >> 8}


def dpi_raw(dpi):
    return (dpi - 50) // 50


class AllowlistTests(unittest.TestCase):
    def test_every_allowed_command_is_a_get_request(self):
        for command in core.ALLOWED_COMMANDS:
            self.assertEqual(command[0], 0x12, command.hex(" "))

    def test_write_commands_are_refused(self):
        for command in (bytes([0x51, 0x28, 0x00]), bytes([0x50, 0x02, 0x01]), bytes([0x50, 0x03]),
                        bytes([0x51, 0x31, 0x00]), bytes([0x12, 0x99])):
            with self.subTest(command=command.hex(" ")), self.assertRaises(ValueError):
                core.packet(0x03, command, 64, device=MS)

    def test_exact_bytes_omni(self):
        expected = {
            "profile": "03 12 00", "settings": "03 12 04 00", "dpi_xy": "03 12 04 02",
            "dpi_colors": "03 12 04 03", "led_logo": "03 12 03 00", "led_wheel": "03 12 03 01",
            "led_side": "03 12 03 02", "liftoff": "03 12 06",
        }
        self.assertEqual(set(expected), set(core.MOUSE_SETTINGS_QUERIES))
        for name, prefix in expected.items():
            with self.subTest(name=name):
                data = core.packet(0x03, core.MOUSE_SETTINGS_QUERIES[name], 64, device=MS)
                head = bytes.fromhex(prefix)
                self.assertEqual(len(data), 64)
                self.assertEqual(data[:len(head)], head)
                self.assertEqual(set(data[len(head):]), {0})

    def test_exact_bytes_wired(self):
        data = core.packet(None, core.MOUSE_SETTINGS_QUERIES["led_side"], 65, device=MS)
        self.assertEqual((len(data), data[:4]), (65, bytes.fromhex("00 12 03 02")))


class MouseSettingsParseTests(unittest.TestCase):
    def parse(self, name, fields):
        s = settings.MouseSettings("m", "omni")
        command = core.MOUSE_QUERY if name == "battery" else core.MOUSE_SETTINGS_QUERIES[name]
        core.parse_mouse_settings(s, name, bytes(settings_reply(command, fields, rid=None)))
        return s

    def test_profile(self):
        s = self.parse("profile", {4: 0x02, 6: 0x07, 10: 2, 11: 3, 12: 0xFF, 13: 0xFF, 14: 0x09, 16: 0x01})
        self.assertEqual((s.profile, s.dpi_stage, s.firmware, s.receiver_firmware), (3, 3, "01.00.09", "07.00.02"))
        self.assertIsNone(self.parse("profile", {11: 0}).dpi_stage)

    def test_settings(self):
        fields = {}
        for i, dpi in enumerate((400, 800, 650, 3200)):   # values libratbag read from this mouse
            fields.update({4 + 2 * i + k: v for k, v in le16(dpi_raw(dpi)).items()})
        fields.update({12: 3, 14: 1, 16: 1})
        fields.update({18 + k: v for k, v in le16(-5 & 0xFFFF).items()})
        s = self.parse("settings", fields)
        self.assertEqual(s.dpi, [400, 800, 650, 3200])
        self.assertEqual((s.polling_hz, s.debounce_index, s.angle_snapping, s.angle_tuning), (1000, 1, True, -5))

    def test_max_dpi(self):
        s = self.parse("settings", {4 + k: v for k, v in le16(dpi_raw(42000)).items()})
        self.assertEqual(s.dpi[0], 42000)

    def test_dpi_xy_and_colors(self):
        s = self.parse("dpi_xy", {**{4 + k: v for k, v in le16(dpi_raw(800)).items()},
                                  **{6 + k: v for k, v in le16(dpi_raw(1600)).items()}})
        self.assertEqual(s.dpi_xy[0], [800, 1600])
        s = self.parse("dpi_colors", {4: 0xFF, 5: 0x00, 6: 0x00, 7: 0x00, 8: 0x00, 9: 0xFF})
        self.assertEqual(s.dpi_colors[:2], ["#ff0000", "#0000ff"])

    def test_led(self):
        s = self.parse("led_side", {4: 0x01, 5: 75, 6: 0x3D, 7: 0x8B, 8: 0xFF})
        self.assertEqual(s.leds["side"], {"mode": "breathing", "brightness": 75, "color": "#3d8bff"})
        self.assertEqual(self.parse("led_logo", {4: 0xF0}).leds["logo"]["mode"], "off")
        self.assertEqual(self.parse("led_logo", {4: 0x42}).leds["logo"]["mode"], "0x42")  # unknown: raw

    def test_liftoff_and_power(self):
        self.assertEqual(self.parse("liftoff", {7: 1}).liftoff, "high")
        s = self.parse("battery", {4: 80, 5: 2, 6: 20})
        self.assertEqual((s.power_off_minutes, s.low_warning), (3, 20))
        self.assertIsNone(self.parse("battery", {4: 80, 5: 0xFF, 6: 20}).power_off_minutes)

    def test_real_battery_capture_gives_power_settings(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())
        omni_mouse = next(v for v in data["vectors"] if v["device"] == "mouse" and v["report_id"] == 3)
        s = settings.MouseSettings("m", "omni")
        core.parse_mouse_settings(s, "battery", bytes.fromhex(omni_mouse["reply"])[1:])
        self.assertEqual((s.power_off_minutes, s.low_warning), (3, 20))


class RealKeyboardSettingsCaptureTests(unittest.TestCase):
    """protocol.json keyboard_settings: real replies from the Falchion RX Low Profile."""

    def test_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["keyboard_settings"]
        s = settings.KeyboardSettings("k", "omni")
        for capture in data["captures"]:
            reply = bytes.fromhex(capture["reply"])
            command = core.KEYBOARD_SETTINGS_QUERIES[capture["command"]]
            base = protocol.find_echo(reply, command)
            self.assertEqual(base, 1, capture["command"])
            core.parse_keyboard_settings(s, capture["command"], reply[base:])
            for key, value in capture["expect"].items():
                with self.subTest(command=capture["command"], key=key):
                    self.assertEqual(getattr(s, key), value)

    def test_battery_reply_gives_warning_level(self):
        vectors = json.loads((Path(__file__).parent / "protocol.json").read_text())["vectors"]
        kb = next(v for v in vectors if v["device"] == "keyboard" and v["connection"] == "omni")
        s = settings.KeyboardSettings("k", "omni")
        core.parse_keyboard_settings(s, "battery", bytes.fromhex(kb["reply"])[1:])
        self.assertEqual(s.low_warning, 20)

    def test_wired_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["keyboard_settings"]
        s = settings.KeyboardSettings("k", "wired")
        for capture in data["captures_wired"]:
            reply = bytes.fromhex(capture["reply"])
            self.assertEqual(protocol.find_echo(reply, core.KEYBOARD_SETTINGS_QUERIES[capture["command"]]), 0)
            core.parse_keyboard_settings(s, capture["command"], reply)
            for key, value in capture["expect"].items():
                with self.subTest(command=capture["command"], key=key):
                    self.assertEqual(getattr(s, key), value)
        self.assertIsNone(s.receiver_firmware)

    def test_sleep_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["keyboard_settings"]
        self.assertGreaterEqual(len(data["sleep_captures"]), 3)
        for capture in data["sleep_captures"]:
            reply = bytes.fromhex(capture["reply"])
            self.assertEqual(protocol.find_echo(reply, core.KEYBOARD_QUERY), 1)
            s = settings.KeyboardSettings("k", "omni")
            core.parse_keyboard_settings(s, "battery", reply[1:])
            for key, value in capture["expect"].items():
                with self.subTest(reply=capture["reply"][:30], key=key):
                    self.assertEqual(getattr(s, key), value)

    def test_unknown_layout_and_effect_are_kept_raw(self):
        s = settings.KeyboardSettings("k", "omni")
        core.parse_keyboard_settings(s, "layout", bytes([0x12, 0x12, 0, 0, 0x02, 0x63] + [0] * 58))
        self.assertEqual((s.layout_id, s.layout), (0x63, None))
        core.parse_keyboard_settings(s, "profile", bytes([0x12, 0x00] + [0] * 7 + [0xF1, 0x01] + [0] * 53))
        self.assertEqual((s.light_mode, s.profile, s.receiver_firmware), ("host-driven", 1, None))

    def test_keyboard_reads_are_get_requests_on_the_allowlist(self):
        for command in core.KEYBOARD_SETTINGS_QUERIES.values():
            self.assertEqual(command[0], 0x12)
            self.assertIn(command, core.ALLOWED_COMMANDS)


class RealMouseSettingsCaptureTests(unittest.TestCase):
    """protocol.json mouse_settings: real replies from the Keris II Origin."""

    def test_wired_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_settings_wired"]
        for capture in data["captures"]:
            s = settings.MouseSettings("m", "wired")
            reply = bytes.fromhex(capture["reply"])
            command = core.MOUSE_SETTINGS_QUERIES[capture["command"]]
            self.assertEqual(protocol.find_echo(reply, command), 0, capture["command"])   # no report ID over the cable
            core.parse_mouse_settings(s, capture["command"], reply)
            for key, value in capture["expect"].items():
                with self.subTest(command=capture["command"], key=key):
                    self.assertEqual(getattr(s, key), value)

    def test_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_settings"]
        s = settings.MouseSettings("m", "omni")
        for capture in data["captures"]:      # in reading order: settings before dpi_xy
            reply = bytes.fromhex(capture["reply"])
            command = core.MOUSE_SETTINGS_QUERIES[capture["command"]]
            base = protocol.find_echo(reply, command)
            self.assertEqual(base, 1, capture["command"])
            core.parse_mouse_settings(s, capture["command"], reply[base:])
        for capture in data["captures"]:
            for key, value in capture["expect"].items():
                with self.subTest(command=capture["command"], key=key):
                    actual = s.leds.get(key) if key in MC["led_zones"].zones else getattr(s, key)
                    self.assertEqual(actual, value)


class ReadMouseSettingsTests(unittest.TestCase):
    """Whole read against a fake Omni receiver: only allowlisted get requests go out."""

    def make_backend(self, battery_pct=80):
        sent = []
        replies = {
            core.MOUSE_QUERY: settings_reply(core.MOUSE_QUERY, {4: battery_pct, 5: 2, 6: 20}),
            core.MOUSE_SETTINGS_QUERIES["profile"]: settings_reply(core.MOUSE_SETTINGS_QUERIES["profile"], {10: 0, 11: 2}),
            core.MOUSE_SETTINGS_QUERIES["settings"]: settings_reply(core.MOUSE_SETTINGS_QUERIES["settings"], {4: 7, 12: 3}),
            core.MOUSE_SETTINGS_QUERIES["led_wheel"]: settings_reply(core.MOUSE_SETTINGS_QUERIES["led_wheel"], {4: 2, 5: 100}),
        }

        class Dev(FakeDevice):
            def write(self, data):
                sent.append(bytes(data))
                command = next((c for c in sorted(core.ALLOWED_COMMANDS, key=len, reverse=True)
                                if bytes(data[1:1 + len(c)]) == c), None)
                self.replies = [replies[command]] if command in replies else []
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                if pid != core.PID_OMNI:
                    return []
                return [{"path": b"omni-if2", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}]

            def device(self):
                return Dev([])

        return Backend(), sent

    def test_reads_current_profile_only_with_get_requests(self):
        backend, sent = self.make_backend()
        s = core.read_mouse_settings(hid=backend)
        self.assertEqual((s.status, s.connection, s.profile, s.dpi_stage, s.dpi[0], s.polling_hz),
                         ("ok", "omni", 1, 2, 400, 1000))
        self.assertEqual(s.leds["wheel"]["mode"], "color-cycle")
        self.assertEqual(s.raw["led_logo"], "no-response")     # missing reply: kept, not fatal
        self.assertTrue(all(packet[0] == 0x03 and packet[1] == 0x12 for packet in sent))
        self.assertEqual(len(sent), 1 + len(core.MOUSE_SETTINGS_QUERIES))

    def test_asleep_mouse_sends_nothing_else(self):
        backend, sent = self.make_backend(battery_pct=0)

        class Asleep(FakeDevice):
            def write(self, data):
                sent.append(bytes(data))
                self.replies = [[0x03, 0xFF, 0xAA] + [0] * 61]
                return len(data)
        backend.device = lambda: Asleep([])
        s = core.read_mouse_settings(hid=backend)
        self.assertEqual(s.status, "asleep")
        self.assertEqual(len(sent), 1)   # only the battery query



class DeviceLockTests(unittest.TestCase):
    def test_second_process_waits_for_the_first(self):
        import subprocess
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "lock"
            code = ("import fcntl,sys; f=open(sys.argv[1],'w'); "
                    "fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)")
            with transport.device_lock(path):
                busy = subprocess.run([sys.executable, "-c", code, str(path)], capture_output=True)
            free = subprocess.run([sys.executable, "-c", code, str(path)], capture_output=True)
            self.assertNotEqual(busy.returncode, 0)
            self.assertEqual(free.returncode, 0)

    def test_unusable_lock_path_does_not_block_reading(self):
        with transport.device_lock(Path("/proc/forbidden/lock")) as lock:
            self.assertIsNone(lock.handle)


class LedWriteTests(unittest.TestCase):
    def test_exact_bytes_static_red_logo(self):
        command = MC["led_zones"].command("logo", "static", 100, "#ff0000")
        self.assertEqual(command.hex(" "), "51 28 00 00 00 64 ff 00 00 00 00 00")
        data = core.packet(0x03, command, 64, write=True, device=MS)
        self.assertEqual((len(data), data[:13].hex(" ")), (64, "03 51 28 00 00 00 64 ff 00 00 00 00 00"))
        self.assertEqual(set(data[13:]), {0})

    def test_exact_bytes_restore_cycle_and_zones(self):
        self.assertEqual(MC["led_zones"].command("logo", "color-cycle", 50, "#ff0000").hex(" "), "51 28 00 00 02 32 ff 00 00 00 00 00")
        self.assertEqual(MC["led_zones"].command("wheel", "off", 0)[2], 1)
        self.assertEqual(MC["led_zones"].command("side", "off", 0)[2:5], bytes([2, 0, 0xF0]))

    def test_speed_byte_is_not_sent(self):
        # tested on the device: the Keris ignores it, so the allowlist keeps [9..11] at 00
        command = MC["led_zones"].command("logo", "color-cycle", 50, "#ff0000")
        self.assertEqual(command[9:], b"\0\0\0")
        self.assertFalse(core.is_allowed_write(command[:11] + b"\x05", MS))

    def test_invalid_values_are_refused(self):
        for args in (("bottom", "static", 50), ("logo", "rainbow", 50), ("logo", "static", 101),
                     ("logo", "static", -1), ("logo", "static", 50, "#12345")):
            with self.subTest(args=args), self.assertRaises(ValueError):
                MC["led_zones"].command(*args)

    def test_reads_cannot_send_writes_and_writes_need_the_flag(self):
        command = MC["led_zones"].command("logo", "static", 100, "#ff0000")
        with self.assertRaises(ValueError):
            core.packet(0x03, command, 64, device=MS)                    # write without write=True
        with self.assertRaises(ValueError):
            core.packet(0x03, core.MOUSE_QUERY, 64, write=True, device=MS)  # a read is not a write
        tampered = command[:9] + b"\x01\x00\x00"           # direction byte set: still refused
        with self.assertRaises(ValueError):
            core.packet(0x03, tampered, 64, write=True, device=MS)
        self.assertEqual(core.packet(0x03, MC["led_zones"].save, 64, write=True, device=MS)[:3].hex(" "), "03 50 03")
        with self.assertRaises(ValueError):
            core.packet(0x03, bytes([0x50, 0x02, 0x01]), 64, write=True, device=MS)   # profile switch: never

    def test_dry_run_touches_no_device(self):
        class NoBackend:
            def enumerate(self, *a):
                raise AssertionError("dry run must not enumerate")
        result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", dry_run=True, hid=NoBackend())
        self.assertEqual(result.status, "dry-run")
        self.assertTrue(result.sent[0].startswith("03 51 28 00 00 00 64 ff 00 00"))
        self.assertEqual(len(squirelib.writes.set_led("logo", "static", 100, "#ff0000", save=True, dry_run=True).sent), 4)


class RealWriteVectorTests(unittest.TestCase):
    """protocol.json mouse_writes: the exact bytes confirmed on the device must not change."""

    def test_confirmed_writes(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_writes"]["writes"]
        for w in data:
            with self.subTest(name=w["name"]):
                a = w["args"]
                command = MC["led_zones"].command(a["zone"], a["mode"], a["brightness"], a["color"])
                head = bytes.fromhex(w["packet"])
                wired = w.get("connection") == "wired"     # over the cable: no report ID (00), 65 bytes
                packet = core.packet(None if wired else 0x03, command, 65 if wired else 64, write=True, device=MS)
                self.assertEqual(packet[:len(head)], head)
                self.assertEqual(set(packet[len(head):]), {0})
                self.assertTrue(MC["led_zones"].matches(a, w["read_back"]))


class RealSettingsWriteVectorTests(unittest.TestCase):
    """protocol.json mouse_writes.settings_writes: power and sensor writes confirmed on the device."""

    def test_confirmed_writes(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_writes"]["settings_writes"]
        for w in data["writes"]:
            with self.subTest(name=w["name"]):
                command = BUILDERS[w["function"]](*w["args"])
                head = bytes.fromhex(w["packet"])
                packet = core.packet(0x03, command, 64, write=True, device=MS)
                self.assertEqual(packet[:len(head)], head)
                self.assertEqual(set(packet[len(head):]), {0})


class SetLedTests(unittest.TestCase):
    """set_led against a fake mouse that keeps an LED state and answers like the real one."""

    def make(self, awake=True):
        state = {"logo": [0x02, 50, 0xFF, 0x00, 0x00]}
        sent = []

        class Dev(FakeDevice):
            def write(self, data):
                data = bytes(data)
                sent.append(data)
                cmd = data[1:]
                if not awake:
                    self.replies = [[0x03, 0xFF, 0xAA] + [0] * 61]
                elif cmd[:2] == b"\x12\x07":
                    self.replies = [settings_reply(core.MOUSE_QUERY, {4: 80})]
                elif cmd[:3] == b"\x12\x03\x00":
                    mode, bright, r, g, b = state["logo"]
                    self.replies = [settings_reply(cmd[:3], {4: mode, 5: bright, 6: r, 7: g, 8: b})]
                elif cmd[:2] == b"\x51\x28":
                    state["logo"] = list(cmd[4:9])
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:2] == b"\x50\x03":
                    self.replies = [settings_reply(cmd[:2], {})]
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                return [{"path": b"omni", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}] \
                    if pid == core.PID_OMNI else []

            def device(self):
                return Dev([])

        return Backend(), sent, state

    def test_write_then_read_back(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual(result.before, {"mode": "color-cycle", "brightness": 50, "color": "#ff0000"})
        self.assertEqual(result.after, {"mode": "static", "brightness": 100, "color": "#ff0000"})
        self.assertFalse(result.saved)
        # battery (awake?), read before, the write, read back: and no save without asking
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 03", "51 28", "12 03"])

    def test_save_only_when_asked(self):
        backend, sent, _ = self.make()
        result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", save=True, hid=backend)
        self.assertTrue(result.saved)
        self.assertEqual(sent[-1][1:3].hex(" "), "50 03")

    def test_unconfirmed_save_is_not_reported_as_saved(self):
        for reply in ([0x03, 0xFF, 0xAA] + [0] * 61, None):   # ff aa, then silence
            backend, sent, _ = self.make()
            orig = backend.device

            def no_save_echo(reply=reply, orig=orig):
                dev = orig()
                write = dev.write

                def w(data):
                    if bytes(data)[1:3] == b"\x50\x03":
                        sent.append(bytes(data))
                        dev.replies = [reply] if reply else []
                        return len(data)
                    return write(data)
                dev.write = w
                return dev
            backend.device = no_save_echo
            result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", save=True, hid=backend)
            self.assertEqual(result.status, "ok")
            self.assertFalse(result.saved)
            self.assertIn("not confirmed", result.message)

    def test_asleep_mouse_gets_no_write(self):
        backend, sent, state = self.make(awake=False)
        result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", hid=backend)
        self.assertEqual(result.status, "asleep")
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07"])

    def test_mismatch_is_reported_and_not_saved(self):
        backend, sent, state = self.make()
        orig = backend.device

        def stubborn():
            dev = orig()
            write = dev.write

            def ignore_led(data):
                if bytes(data)[1:3] == b"\x51\x28":
                    sent.append(bytes(data))
                    dev.replies = []
                    return len(data)
                return write(data)
            dev.write = ignore_led
            return dev
        backend.device = stubborn
        result = squirelib.writes.set_led("logo", "static", 100, "#ff0000", save=True, hid=backend)
        self.assertEqual(result.status, "mismatch")
        self.assertFalse(result.saved)
        self.assertNotIn("50 03", [p[1:3].hex(" ") for p in sent])


class PowerAndSensorWriteTests(unittest.TestCase):
    """51 37 (power-off + warning) and 51 31 06 / 0b (angle snapping / tuning): approved 2026-11-12."""

    def test_exact_bytes(self):
        self.assertEqual(MC["power"].command(5, 20).hex(" "), "51 37 00 00 03 00 14")
        self.assertEqual(MC["power"].command(None, 50).hex(" "), "51 37 00 00 ff 00 32")
        self.assertEqual(MC["power"].command(1, 10).hex(" "), "51 37 00 00 00 00 0a")
        self.assertEqual(MC["sensor"].snapping_command(True).hex(" "), "51 31 06 00 01")
        self.assertEqual(MC["sensor"].snapping_command(False).hex(" "), "51 31 06 00 00")
        self.assertEqual(MC["sensor"].tuning_command(-20).hex(" "), "51 31 0b 00 ec ff")
        self.assertEqual(MC["sensor"].tuning_command(15).hex(" "), "51 31 0b 00 0f 00")
        data = core.packet(None, MC["power"].command(3, 20), 65, write=True, device=MS)
        self.assertEqual((len(data), data[:8].hex(" ")), (65, "00 51 37 00 00 02 00 14"))
        self.assertEqual(set(data[8:]), {0})

    def test_invalid_values_are_refused(self):
        for call in (lambda: MC["power"].command(4, 20), lambda: MC["power"].command(0, 20),
                     lambda: MC["power"].command(5, 25), lambda: MC["power"].command(5, 0), lambda: MC["power"].command(5, 60),
                     lambda: MC["sensor"].tuning_command(7), lambda: MC["sensor"].tuning_command(25)):
            with self.assertRaises(ValueError):
                call()

    def test_everything_else_stays_refused(self):
        for hex_ in ("51 31 00 00 07 00",        # DPI stage 1 without its colour
                     "51 31 04 00 07 00 ff 00 00",   # stage 5 does not exist (field 04 = polling)
                     "51 31 04 00 04",           # polling 2000 Hz: not offered for the Keris
                     "51 31 04 00 63",           # polling: index only, never the raw read value
                     "51 31 05 00 02",           # debounce
                     "51 31 09 00 05",           # active DPI stage 5
                     "51 31 0a 00 00",           # no stages
                     "51 31 00 00 48 03 ff 00 00",   # 42050 DPI: above the Keris' 42000
                     "51 31 00 00 00 00 ff 00 00",   # 50 DPI: below 100
                     "51 35 ff 00 ff 02",        # lift-off: only low/high
                     "51 35 00 00 02 00 00 1c 34 16",   # surface id 02: not an Armoury Crate preset
                     "51 35 00 00 01 00 00 1c 34",      # surface parameters cut short
                     "51 35 00 00 01 00 01 1c 34 16",   # [6] set (the echo has it, a write does not)
                     "51 31 06 00 02",           # angle snapping: only 0/1
                     "51 31 0b 00 07 00",        # angle tuning: only steps of 5
                     "51 37 00 00 05 00 14",     # power-off code 5 does not exist
                     "51 37 00 01 03 00 14",     # reserved byte set
                     "50 02 01"):                # profile switch: never
            with self.subTest(command=hex_):
                self.assertFalse(core.is_allowed_write(bytes.fromhex(hex_), MS))
                with self.assertRaises(ValueError):
                    core.packet(0x03, bytes.fromhex(hex_), 64, write=True, device=MS)

    def make(self, awake=True):
        """Fake mouse on the Omni that keeps power-off code, warning, snapping and tuning like the real one."""
        state = {"off": 0x02, "warn": 20, "snap": 0, "tune": 0, "poll": 0x63}
        sent = []

        class Dev(FakeDevice):
            def write(self, data):
                data = bytes(data)
                sent.append(data)
                cmd = data[1:]
                if not awake:
                    self.replies = [[0x03, 0xFF, 0xAA] + [0] * 61]
                elif cmd[:2] == b"\x12\x07":
                    self.replies = [settings_reply(core.MOUSE_QUERY, {4: 80, 5: state["off"], 6: state["warn"]})]
                elif cmd[:3] == b"\x12\x04\x00":
                    t = state["tune"] & 0xFFFF
                    self.replies = [settings_reply(cmd[:3], {12: state["poll"], 14: 2, 16: state["snap"], 18: t & 0xFF, 19: t >> 8})]
                elif cmd[:2] == b"\x51\x37":
                    state["off"], state["warn"] = cmd[4], cmd[6]
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:3] == b"\x51\x31\x04":
                    state["poll"] = (state["poll"] & 0xF8) | cmd[4]     # the high nibble stays, like the real one
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:3] == b"\x51\x31\x06":
                    state["snap"] = cmd[4]
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:3] == b"\x51\x31\x0b":
                    state["tune"] = int.from_bytes(cmd[4:6], "little", signed=True)
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:2] == b"\x50\x03":
                    self.replies = [settings_reply(cmd[:2], {})]
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                return [{"path": b"omni", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}] \
                    if pid == core.PID_OMNI else []

            def device(self):
                return Dev([])

        return Backend(), sent, state

    def test_power_write_reads_back_and_saves(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_power(10, 30, save=True, hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual(result.before, {"power_off_minutes": 3, "low_warning": 20})
        self.assertEqual(result.after, {"power_off_minutes": 10, "low_warning": 30})
        self.assertTrue(result.saved)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 07", "51 37", "12 07", "50 03"])
        self.assertEqual(squirelib.writes.set_power(None, 30, hid=backend).after["power_off_minutes"], None)   # never

    def test_angle_writes_read_back(self):
        backend, sent, state = self.make()
        self.assertEqual(squirelib.writes.set_angle_snapping(True, hid=backend).after, {"angle_snapping": True})
        result = squirelib.writes.set_angle_tuning(-15, hid=backend)
        self.assertEqual((result.status, result.before, result.after),
                         ("ok", {"angle_tuning": 0}, {"angle_tuning": -15}))
        self.assertNotIn("50 03", [p[1:3].hex(" ") for p in sent])     # no save without asking

    def test_polling_write(self):
        self.assertEqual(MC["polling"].command(1000).hex(" "), "51 31 04 00 03")
        self.assertEqual(MC["polling"].command(125).hex(" "), "51 31 04 00 00")
        for hz in (2000, 8000, 300):
            with self.assertRaises(ValueError):
                MC["polling"].command(hz)
        backend, sent, state = self.make()
        result = squirelib.writes.set_polling(500, save=True, hid=backend)
        self.assertEqual((result.status, result.before, result.after, result.saved),
                         ("ok", {"polling_hz": 1000}, {"polling_hz": 500}, True))
        self.assertEqual(state["poll"], 0x62)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 04", "51 31", "12 04", "50 03"])

    def test_mismatch_is_not_saved(self):
        backend, sent, state = self.make()
        orig = backend.device

        def stubborn():
            dev = orig()
            write = dev.write

            def ignore(data):
                if bytes(data)[1:3] == b"\x51\x37":
                    sent.append(bytes(data))
                    dev.replies = []
                    return len(data)
                return write(data)
            dev.write = ignore
            return dev
        backend.device = stubborn
        result = squirelib.writes.set_power(5, 20, save=True, hid=backend)
        self.assertEqual(result.status, "mismatch")
        self.assertNotIn("50 03", [p[1:3].hex(" ") for p in sent])

    def test_asleep_mouse_gets_no_write(self):
        backend, sent, _ = self.make(awake=False)
        self.assertEqual(squirelib.writes.set_angle_snapping(True, save=True, hid=backend).status, "asleep")
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07"])


class LiftoffWriteTests(unittest.TestCase):
    """51 35: lift-off low/high, keeping the surface read from 12 06 (approved 2026-11-13)."""

    def test_exact_bytes_keep_the_surface(self):
        self.assertEqual(MC["surface"].liftoff_command("high", 0x01, "1c 34 16").hex(" "), "51 35 00 00 01 01 00 1c 34 16")
        self.assertEqual(MC["surface"].liftoff_command("low", 0x0B, "1a 32 20").hex(" "), "51 35 00 00 0b 00 00 1a 32 20")
        self.assertEqual(MC["surface"].liftoff_command("high", 0xFF, None).hex(" "), "51 35 ff 00 ff 01")   # no surface

    def test_unknown_or_unread_surface_is_not_written(self):
        for args in (("high", 0x02, "1c 34 16"), ("high", None, None), ("high", 0x01, None), ("medium", 0x01, "1c 34 16")):
            with self.subTest(args=args), self.assertRaises(ValueError):
                MC["surface"].liftoff_command(*args)

    def test_armoury_crate_captures(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_writes"]["armoury_crate"]
        captures = {c["name"]: c for c in data["captures"]}
        sheath = captures["lift-off low -> high (surface ROG Sheath)"]
        self.assertEqual(core.packet(0x03, MC["surface"].liftoff_command("high", 0x01, "1c 34 16"), 64, write=True, device=MS)[:11].hex(" "),
                         sheath["packets"][0])
        for name, (liftoff, sid, params) in {sheath["name"]: ("high", 0x01, "1c 34 16"),
                                             "surface ROG Sheath -> Balteus Qi": ("low", 0x0B, "1a 32 20")}.items():
            s = settings.MouseSettings("m", "omni")
            core.parse_mouse_settings(s, "liftoff", bytes.fromhex(captures[name]["read_after"]).ljust(64, b"\0")[1:])
            self.assertEqual((s.liftoff, s.surface_id, s.surface_params), (liftoff, sid, params))
        presets = next(c for c in data["captures"] if "surfaces" in c)["surfaces"]
        for preset in presets:
            sid = int(preset["id"], 16)
            with self.subTest(surface=preset["name"]):
                self.assertEqual(MC["surface"].surface_name(sid), "None (no calibration)" if sid == 0xFF else preset["name"].replace(
                    " (second tile, same name)", " (2)"))
                command = MC["surface"].liftoff_command("low", sid, preset["params"])
                expected = preset.get("packet") or f"03 51 35 00 00 {preset['id']} 00 00 {preset['params']}"
                self.assertEqual(core.packet(0x03, command, 64, write=True, device=MS)[:len(command) + 1].hex(" "), expected)
        self.assertEqual(len(MC["surface"].surfaces), len(presets) - 1)

    def make(self, surface=(0x01, b"\x1c\x34\x16"), liftoff=0, keep_surface=True):
        state = {"id": surface[0], "params": surface[1], "lift": liftoff}
        sent = []

        class Dev(FakeDevice):
            def write(self, data):
                data = bytes(data)
                sent.append(data)
                cmd = data[1:]
                if cmd[:2] == b"\x12\x07":
                    self.replies = [settings_reply(core.MOUSE_QUERY, {4: 80, 5: 2, 6: 20})]
                elif cmd[:2] == b"\x12\x06":
                    none = state["id"] == 0xFF
                    self.replies = [settings_reply(cmd[:2], {4: 0 if none else 1, 5: 0xFF if none else 0, 6: state["id"],
                                                            7: state["lift"], 8: state["params"][0],
                                                            9: state["params"][1], 10: state["params"][2]})]
                elif cmd[:2] == b"\x51\x35":
                    state["lift"] = cmd[5]
                    if not keep_surface:          # like G-Helper's packet: the surface is gone
                        state["id"], state["params"] = 0xFF, b"\0\0\0"
                    elif cmd[2] == 0:
                        state["id"], state["params"] = cmd[4], cmd[7:10]
                    else:
                        state["id"], state["params"] = 0xFF, b"\0\0\0"
                    self.replies = [settings_reply(cmd[:2], {})]
                elif cmd[:2] == b"\x50\x03":
                    self.replies = [settings_reply(cmd[:2], {})]
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                return [{"path": b"omni", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}] \
                    if pid == core.PID_OMNI else []

            def device(self):
                return Dev([])

        return Backend(), sent, state

    def test_write_keeps_the_surface_reads_back_and_saves(self):
        backend, sent, state = self.make(surface=(0x0B, b"\x1a\x32\x20"))
        result = squirelib.writes.set_liftoff("high", save=True, hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual(result.before, {"liftoff": "low", "surface_id": 0x0B, "surface_params": "1a 32 20"})
        self.assertEqual(result.after, {"liftoff": "high", "surface_id": 0x0B, "surface_params": "1a 32 20"})
        self.assertTrue(result.saved)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 06", "51 35", "12 06", "50 03"])
        self.assertEqual(sent[2][:11].hex(" "), "03 51 35 00 00 0b 01 00 1a 32 20")

    def test_no_surface(self):
        backend, sent, state = self.make(surface=(0xFF, b"\0\0\0"))
        result = squirelib.writes.set_liftoff("high", hid=backend)
        self.assertEqual((result.status, result.after["surface_id"], result.after["liftoff"]), ("ok", 0xFF, "high"))
        self.assertEqual(sent[2][:7].hex(" "), "03 51 35 ff 00 ff 01")

    def test_lost_surface_is_a_mismatch_and_not_saved(self):
        backend, sent, _ = self.make(keep_surface=False)
        result = squirelib.writes.set_liftoff("high", save=True, hid=backend)
        self.assertEqual(result.status, "mismatch")
        self.assertNotIn("50 03", [p[1:3].hex(" ") for p in sent])

    def test_unknown_surface_sends_no_write(self):
        backend, sent, _ = self.make(surface=(0x02, b"\x1c\x34\x16"))
        with self.assertRaises(ValueError):
            squirelib.writes.set_liftoff("high", hid=backend)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 06"])

    def test_surface_keeps_the_liftoff(self):
        self.assertEqual(MC["surface"].surface_command(0x0B, "high").hex(" "), "51 35 00 00 0b 01 00 1a 32 20")
        self.assertEqual(MC["surface"].surface_command(MC["surface"].no_surface, "low").hex(" "), "51 35 ff 00 ff 00")
        with self.assertRaises(ValueError):
            MC["surface"].surface_command(0x02, "low")
        self.assertEqual(set(MC["surface"].surface_params) - {MC["surface"].no_surface}, set(MC["surface"].surfaces))
        backend, sent, state = self.make(liftoff=1)            # ROG Sheath, lift-off high
        result = squirelib.writes.set_surface(0x14, save=True, hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual(result.after, {"liftoff": "high", "surface_id": 0x14, "surface_params": "37 2b 0e"})
        self.assertEqual(sent[2][:11].hex(" "), "03 51 35 00 00 14 01 00 37 2b 0e")
        self.assertTrue(result.saved)
        result = squirelib.writes.set_surface(MC["surface"].no_surface, hid=backend)
        self.assertEqual(result.after, {"liftoff": "high", "surface_id": 0xFF, "surface_params": None})

    def test_unknown_surface_is_not_replaced(self):
        backend, sent, _ = self.make(surface=(0x02, b"\x1c\x34\x16"))
        with self.assertRaises(ValueError):
            squirelib.writes.set_surface(0x01, hid=backend)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 06"])

    def test_surface_presets_match_the_captured_params(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_writes"]["armoury_crate"]
        presets = next(c for c in data["captures"] if "surfaces" in c)["surfaces"]
        self.assertEqual({int(s["id"], 16): s["params"] for s in presets}, MC["surface"].surface_params)

    def test_dry_run_reads_but_writes_nothing(self):
        backend, sent, _ = self.make()
        result = squirelib.writes.set_liftoff("high", save=True, dry_run=True, hid=backend)
        self.assertEqual(result.status, "dry-run")
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 07", "12 06"])
        self.assertTrue(result.sent[0].startswith("03 51 35 00 00 01 01 00 1c 34 16"))
        self.assertTrue(result.sent[1].startswith("03 50 03"))


class DpiWriteTests(unittest.TestCase):
    """51 31 <stage> (DPI + stage colour), 51 31 09 (active stage), 51 31 0a (stage count): approved 2026-11-13."""

    def test_exact_bytes(self):
        self.assertEqual(MC["dpi"].command(3, 700, "#003dff").hex(" "), "51 31 02 00 0d 00 00 3d ff")
        self.assertEqual(MC["dpi"].command(4, 3200, "#31ff00").hex(" "), "51 31 03 00 3f 00 31 ff 00")
        self.assertEqual(MC["dpi"].command(1, 42000, "#ff0000").hex(" "), "51 31 00 00 47 03 ff 00 00")
        self.assertEqual(MC["dpi"].command(1, 100, "#ff0000").hex(" "), "51 31 00 00 01 00 ff 00 00")
        self.assertEqual(MC["dpi"].active_stage_command(3).hex(" "), "51 31 09 00 03")
        self.assertEqual(MC["dpi"].stage_count_command(4).hex(" "), "51 31 0a 00 04")
        for call in (lambda: MC["dpi"].command(0, 800, "#ff0000"), lambda: MC["dpi"].command(5, 800, "#ff0000"),
                     lambda: MC["dpi"].command(1, 825, "#ff0000"), lambda: MC["dpi"].command(1, 50, "#ff0000"),
                     lambda: MC["dpi"].command(1, 42050, "#ff0000"), lambda: MC["dpi"].active_stage_command(5),
                     lambda: MC["dpi"].stage_count_command(0)):
            with self.assertRaises(ValueError):
                call()

    def test_armoury_crate_dpi_packets(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["mouse_writes"]["armoury_crate"]
        capture = next(c for c in data["captures"] if c["name"].startswith("DPI stage 3"))
        after = capture["after"]
        built = [MC["dpi"].command(i + 1, after["dpi"][i], after["dpi_colors"][i]) for i in range(4)]
        built += [MC["dpi"].stage_count_command(4), MC["dpi"].active_stage_command(after["dpi_stage"])]
        built = {core.packet(0x03, c, 64, write=True, device=MS)[:len(c) + 1].hex(" ") for c in built}
        self.assertLessEqual(built, set(capture["packets"]))

    def make(self, xy=None, colors=None, stage=4, count=4):
        state = {"xy": xy or [[400, 400], [800, 800], [650, 650], [3200, 3200]],
                 "colors": colors or ["#ff0000", "#c100ff", "#000000", "#31ff00"], "stage": stage, "count": count}
        sent = []

        class Dev(FakeDevice):
            def write(self, data):
                data = bytes(data)
                sent.append(data)
                cmd = data[1:]
                ok = [settings_reply(cmd[:2], {})]
                if cmd[:2] == b"\x12\x07":
                    self.replies = [settings_reply(core.MOUSE_QUERY, {4: 80, 5: 2, 6: 20})]
                elif cmd[:3] == b"\x12\x04\x02":
                    values = {}
                    for i, (x, y) in enumerate(state["xy"]):
                        for j, v in enumerate(((x - 50) // 50, (y - 50) // 50)):
                            values[4 + 4 * i + 2 * j], values[5 + 4 * i + 2 * j] = v & 0xFF, v >> 8
                    self.replies = [settings_reply(cmd[:3], values)]
                elif cmd[:3] == b"\x12\x04\x03":
                    rgb = b"".join(bytes.fromhex(c[1:]) for c in state["colors"])
                    self.replies = [settings_reply(cmd[:3], {4 + i: b for i, b in enumerate(rgb)})]
                elif cmd[:2] == b"\x12\x00":
                    self.replies = [settings_reply(cmd[:2], {4: 2, 6: 7, 11: state["stage"], 14: 10, 16: 1, 18: state["count"]})]
                elif cmd[:3] == b"\x51\x31\x09":
                    state["stage"] = cmd[4]
                    self.replies = ok
                elif cmd[:3] == b"\x51\x31\x0a":
                    state["count"] = cmd[4]
                    self.replies = ok
                elif cmd[:2] == b"\x51\x31" and cmd[2] < 4:
                    v = (int.from_bytes(cmd[4:6], "little")) * 50 + 50
                    state["xy"][cmd[2]] = [v, v]
                    state["colors"][cmd[2]] = "#" + cmd[6:9].hex()
                    self.replies = ok
                elif cmd[:2] == b"\x50\x03":
                    self.replies = ok
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                return [{"path": b"omni", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}] \
                    if pid == core.PID_OMNI else []

            def device(self):
                return Dev([])

        return Backend(), sent, state

    def test_dpi_keeps_the_stage_colour(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_dpi(3, 700, save=True, hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual(result.before, {"dpi_xy": [650, 650], "color": "#000000"})
        self.assertEqual(result.after, {"dpi_xy": [700, 700], "color": "#000000"})
        self.assertEqual(sent[3][:10].hex(" "), "03 51 31 02 00 0d 00 00 00 00")
        self.assertEqual([p[1:4].hex(" ") for p in sent],
                         ["12 07 00", "12 04 02", "12 04 03", "51 31 02", "12 04 02", "12 04 03", "50 03 00"])
        self.assertTrue(result.saved)

    def test_dpi_with_a_new_colour(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_dpi(1, 1600, color="3D8BFF", hid=backend)
        self.assertEqual((result.status, result.after), ("ok", {"dpi_xy": [1600, 1600], "color": "#3d8bff"}))
        self.assertEqual(state["colors"][0], "#3d8bff")

    def test_separate_x_y_is_not_overwritten(self):
        backend, sent, _ = self.make(xy=[[400, 400], [800, 1200], [650, 650], [3200, 3200]])
        with self.assertRaises(ValueError):
            squirelib.writes.set_dpi(2, 900, hid=backend)
        self.assertNotIn("51 31", [p[1:3].hex(" ") for p in sent])

    def test_active_stage_and_count(self):
        backend, sent, state = self.make(stage=4, count=4)
        self.assertEqual(squirelib.writes.set_active_stage(2, hid=backend).after, {"dpi_stage": 2, "dpi_stage_count": 4})
        self.assertEqual(squirelib.writes.set_stage_count(3, hid=backend).after, {"dpi_stage": 2, "dpi_stage_count": 3})
        with self.assertRaises(ValueError):                 # stage 4 is not on the button any more
            squirelib.writes.set_active_stage(4, hid=backend)
        squirelib.writes.set_active_stage(3, hid=backend)
        with self.assertRaises(ValueError):                 # fewer stages than the active one
            squirelib.writes.set_stage_count(2, hid=backend)
        self.assertEqual((state["stage"], state["count"]), (3, 3))


class LowBatteryNotificationTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.state = Path(self.tmp.name) / "sub" / "notified.json"
        self.sent = []

    def run_check(self, *batteries):
        return notify.check_low_battery(list(batteries), self.state, lambda t, m: self.sent.append((t, m)))

    @staticmethod
    def mouse(pct, charging=False, warning=20, status="ok"):
        return battery("mouse", "ROG Keris II Origin", "omni", pct, charging, status, low_warning=warning)

    def test_warning_level_is_parsed_from_reply(self):
        r = mouse_reply(50)
        r[1 + 6] = 30
        self.assertEqual(core.query(FakeDevice([r]), OMNI_MOUSE).low_warning, 30)
        k = kb_reply(50)
        k[1 + 9] = 15
        self.assertEqual(core.query(FakeDevice([k]), OMNI_KB).low_warning, 15)

    def test_implausible_warning_level_is_none(self):
        for value in (0, 101, 255):
            r = mouse_reply(50)
            r[1 + 6] = value
            self.assertIsNone(core.query(FakeDevice([r]), OMNI_MOUSE).low_warning)

    def test_notifies_at_device_level_not_a_fixed_one(self):
        self.assertEqual(self.run_check(self.mouse(25, warning=30)), [MS])
        self.assertIn("device warning level 30%", self.sent[0][1])

    def test_no_notification_above_device_level(self):
        self.assertEqual(self.run_check(self.mouse(25, warning=20)), [])
        self.assertEqual(self.sent, [])

    def test_notifies_once_until_recovered(self):
        self.run_check(self.mouse(19))
        self.run_check(self.mouse(18))
        self.assertEqual(len(self.sent), 1)
        self.run_check(self.mouse(18, charging=True))   # charging resets
        self.run_check(self.mouse(17))
        self.assertEqual(len(self.sent), 2)

    def test_asleep_device_keeps_state(self):
        self.run_check(self.mouse(10))
        self.run_check(self.mouse(None, warning=None, status="asleep"))
        self.run_check(self.mouse(9))
        self.assertEqual(len(self.sent), 1)

    def test_falls_back_to_default_without_device_level(self):
        self.assertEqual(self.run_check(self.mouse(notify.DEFAULT_LOW_WARNING, warning=None)), [MS])

    def test_corrupt_state_file_is_ignored(self):
        self.state.parent.mkdir(parents=True)
        self.state.write_text("not json")
        self.assertEqual(self.run_check(self.mouse(5)), [MS])


class SwiftBarTests(unittest.TestCase):
    def test_title_and_low_color(self):
        out = swiftbar.swiftbar([
            battery("keyboard", "ROG Falchion RX LP", "omni", 82),
            battery("mouse", "ROG Keris II Origin", "omni", 12),
        ])
        first = out.splitlines()[0]
        self.assertIn("82%", first)
        self.assertIn("12%", first)
        self.assertIn("color=red", first)
        self.assertIn("sfimage=computermouse", out)

    def test_asleep_device(self):
        out = swiftbar.swiftbar([battery("mouse", "ROG Keris II Origin", "omni", None, status="asleep")])
        self.assertIn(":computermouse: –", out.splitlines()[0])
        self.assertIn("asleep", out)

    def test_nothing_found(self):
        self.assertIn("No ASUS devices", swiftbar.swiftbar([]))


class PerDeviceAllowlistTests(unittest.TestCase):
    """A command is only allowed for the device it belongs to; the report ID must be that device's."""

    MOUSE_WRITES = lambda: [MC["led_zones"].command("logo", "static", 100, "#ff0000"), MC["power"].command(5, 20),
                            MC["polling"].command(1000), MC["led_zones"].save]
    KEYBOARD_WRITES = lambda: [squirelib.writes.keyboard_light_command("static", 50, "#ff0000"), KC["kb_sleep"].command(5),
                               KC["kb_warning"].command(20), KC["kb_lighting"].save]

    def test_writes_only_for_their_own_device(self):
        for command in PerDeviceAllowlistTests.MOUSE_WRITES():
            with self.subTest(mouse=command.hex(" ")):
                self.assertTrue(core.is_allowed_write(command, MS))
                self.assertFalse(core.is_allowed_write(command, KB))
                with self.assertRaises(ValueError):
                    core.packet(0x02, command, 64, write=True, device=KB)
                with self.assertRaises(ValueError):
                    core.packet(None, command, 65, write=True, device=KB)
        for command in PerDeviceAllowlistTests.KEYBOARD_WRITES():
            with self.subTest(keyboard=command.hex(" ")):
                self.assertTrue(core.is_allowed_write(command, KB))
                self.assertFalse(core.is_allowed_write(command, MS))
                with self.assertRaises(ValueError):
                    core.packet(0x03, command, 64, write=True, device=MS)

    def test_reads_only_for_their_own_device(self):
        with self.assertRaises(ValueError):
            core.packet(0x02, core.MOUSE_QUERY, 64, device=KB)
        with self.assertRaises(ValueError):
            core.packet(0x02, core.MOUSE_SETTINGS_QUERIES["led_logo"], 64, device=KB)
        with self.assertRaises(ValueError):
            core.packet(0x03, core.KEYBOARD_QUERY, 64, device=MS)
        with self.assertRaises(ValueError):
            core.packet(0x03, core.KEYBOARD_SETTINGS_QUERIES["layout"], 64, device=MS)
        self.assertEqual(core.packet(0x02, core.KEYBOARD_QUERY, 64, device=KB)[:3].hex(" "), "02 12 01")

    def test_report_id_must_match_the_device(self):
        with self.assertRaises(ValueError):
            core.packet(0x03, KC["kb_sleep"].command(3), 64, write=True, device=KB)
        with self.assertRaises(ValueError):
            core.packet(0x02, MC["power"].command(3, 20), 64, write=True, device=MS)
        with self.assertRaises(ValueError):
            core.packet(0x02, core.KEYBOARD_QUERY, 64, device="printer")
        with self.assertRaises(TypeError):
            core.packet(0x02, core.KEYBOARD_QUERY, 64)        # the device is never implied

    def test_g_helper_keyboard_warning_is_refused(self):
        # G-Helper's 51 37 for the keyboard: AC sends 51 3a; 51 37 is the mouse's power command
        self.assertFalse(core.is_allowed_write(bytes.fromhex("51 37 00 00 03 00 14"), KB))


class KeyboardDirectTests(unittest.TestCase):
    """Per-key colours (test, branch keyboard-direct): G-Helper's Falchion RX facts, not confirmed yet."""

    def test_one_key_packet(self):
        commands = KC["per_key"].packets(KC["per_key"].keys_value("01=ff0000"))
        self.assertEqual(commands, [bytes.fromhex("c0 81 01 00 01 ff 00 00")])
        self.assertEqual(core.packet(0x02, commands[0], 64, write=True, device=KB),
                         bytes.fromhex("02 c0 81 01 00 01 ff 00 00").ljust(64, b"\0"))
        self.assertEqual(core.packet(None, commands[0], 65, write=True, device=KB)[:9],
                         bytes.fromhex("00 c0 81 01 00 01 ff 00 00"))

    def test_keys_sorted_and_all_in_15_key_packets(self):
        commands = KC["per_key"].packets(KC["per_key"].keys_value("0a=00ff00,09=0000ff"))
        self.assertEqual(commands, [bytes.fromhex("c0 81 02 00 09 00 00 ff 0a 00 ff 00")])
        commands = KC["per_key"].packets(KC["per_key"].keys_value("all=010203"))
        self.assertEqual([c[2] for c in commands], [14, 14, 14, 14, 14, 5])
        self.assertEqual(sum(c[2] for c in commands), 75)
        self.assertTrue(all(core.is_allowed_write(c, KB) for c in commands))
        for c in commands:                       # fits the Omni's 64-byte report with its ID
            self.assertEqual(len(core.packet(0x02, c, 64, write=True, device=KB)), 64)

    def test_allowlist(self):
        ok = bytes.fromhex("c0 81 01 00 74 ff ff ff")
        self.assertTrue(core.is_allowed_write(ok, KB))
        self.assertFalse(core.is_allowed_write(ok, MS))
        self.assertFalse(core.is_allowed_write(bytes.fromhex("c0 81 0f 00" + "01 ff ff ff" * 15), KB))
        for bad in ("c0 81 01 00 00 ff ff ff",          # row 0 is not on the RX LP
                    "c0 81 01 00 06 ff ff ff",          # row 6 does not exist
                    "c0 81 01 00 79 ff ff ff",          # column 15 (65 %: 0..14)
                    "c0 81 02 00 00 ff ff ff",          # count does not match
                    "c0 81 00 00",                      # no keys
                    "c0 81 01 01 00 ff ff ff"):         # byte [3] not 00
            with self.subTest(bad=bad):
                self.assertFalse(core.is_allowed_write(bytes.fromhex(bad), KB))
        with self.assertRaises(ValueError):
            core.packet(0x03, ok, 64, write=True, device=KB)

    def test_bad_specs_refused(self):
        for spec in ("", "00=ff0000", "06=ff0000", "00", "00=red", "zz=ff0000"):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                KC["per_key"].keys_value(spec)

    def test_sends_confirmed_on_the_device(self):
        data = json.loads((Path(__file__).parent / "protocol.json").read_text())["keyboard_writes"]["direct"]["writes"]
        for w in data:
            if "packets" in w:                       # several packets, each acknowledged
                with self.subTest(name=w["name"]):
                    built = [core.packet(0x02, c, 64, write=True, device=KB)
                             for c in KC["per_key"].packets(KC["per_key"].keys_value(w["keys"]))]
                    self.assertEqual([p[:len(bytes.fromhex(h))].hex(" ") for p, h in zip(built, w["packets"])],
                                     w["packets"])
                    self.assertEqual(len(built), len(w["packets"]))
                    self.assertEqual([r[3:].replace(" 82 ", " 81 ") for r in w["replies"]],
                                     [p[3:14] for p in w["packets"]])
                continue
            with self.subTest(name=w["name"]):
                head = bytes.fromhex(w["packet"])
                command = head[1:]
                self.assertEqual(core.is_allowed_write(command, KB), not w["keys"].startswith("00="))
                if w["keys"].startswith("00="):
                    continue                         # row 0 does not exist on the RX LP
                wired = w.get("connection") == "wired"
                built = core.packet(None if wired else 0x02, KC["per_key"].packets(KC["per_key"].keys_value(w["keys"]))[0],
                                  65 if wired else 64, write=True, device=KB)
                self.assertEqual(built[:len(head)], head)
                self.assertEqual(set(built[len(head):]), {0})

    def test_each_packet_waits_for_its_acknowledgement(self):
        self.assertEqual(core.reply_expected(bytes.fromhex("c0 81 0e 00 01 ff 00 00")), bytes.fromhex("c0 82 0e 00"))
        self.assertIsNone(core.reply_expected(bytes.fromhex("51 2c 00 00")))
        target = next(t for t in core.TARGETS if t.device == KB and t.pid == core.PID_OMNI)

        class Dev:
            def __init__(self, replies):
                self.replies, self.written = list(replies), []
            def write(self, data):
                self.written.append(bytes(data))
                return len(data)
            def read(self, n, timeout):
                self.assertTimeout(timeout)
                return self.replies.pop(0) if self.replies and self.written else b""
            def assertTimeout(self, timeout):
                assert timeout > 0

        command = bytes.fromhex("c0 81 01 00 01 ff 00 00")
        ack = bytes.fromhex("02 c0 82 01 00").ljust(64, b"\0")
        self.assertEqual(core.exchange(Dev([ack]), target, command, write=True).status, "ok")
        echo_only = bytes.fromhex("02 c0 81 01 00").ljust(64, b"\0")
        self.assertEqual(core.exchange(Dev([echo_only]), target, command, write=True).status, "no-response")

    def test_never_saved(self):
        self.assertEqual(squirelib.writes.set_keyboard_keys("01=ff0000", dry_run=True).sent[-1][:5], "00 c0")
        with self.assertRaises(ValueError):          # 50 55 stores nothing (protocol.json keyboard_writes.direct)
            squirelib.writes.set_keyboard_keys("01=ff0000", save=True, dry_run=True)

    def test_dry_run_sends_nothing(self):
        class NoBackend:
            def enumerate(self, *a):
                raise AssertionError("dry run must not enumerate")
        result = squirelib.writes.set_keyboard_keys("01=ff0000", dry_run=True, hid=NoBackend())
        self.assertEqual(result.status, "dry-run")
        self.assertEqual(result.sent, ["02 c0 81 01 00 01 ff 00 00 … (Omni, 64 bytes)",
                                       "00 c0 81 01 00 01 ff 00 00 … (wired, 65 bytes)"])


class KeyPresetTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name) / "keyboard-keys.json"

    def test_key_ids_per_layout(self):
        iso, ansi = KC["per_key"].key_ids(True), KC["per_key"].key_ids(False)
        self.assertEqual((len(iso), len(ansi)), (69, 68))
        self.assertEqual(KC["per_key"].key_ids(None), iso)               # unknown layout: ISO
        for ids in (iso, ansi):
            self.assertEqual(len(set(ids)), len(ids))
            self.assertTrue(set(ids) <= set(KC["per_key"].keys))
        # confirmed on the device: Esc 01, LCtrl 05, 1 = 09, Q = 0a, Insert 71 (top right), 75 bottom right
        rows = KC["per_key"].layouts["iso"]
        self.assertEqual((rows[0][0], rows[4][0], rows[0][1], rows[1][1], rows[0][-1], rows[4][-1]),
                         (0x01, 0x05, 0x09, 0x0A, 0x71, 0x75))
        self.assertEqual(rows[1][13], rows[2][13])                       # ISO Enter: one key over two rows

    def test_save_list_delete(self):
        self.assertEqual(squirelib.presets.key_presets(self.path), {})
        squirelib.presets.save_key_preset(" Mine ", {0x01: "#FF0000", 0x0A: "#00ff00"}, self.path)
        squirelib.presets.save_key_preset("Work", {0x71: "#0000ff"}, self.path)
        self.assertEqual(squirelib.presets.key_presets(self.path), {"Mine": {0x01: "#ff0000", 0x0A: "#00ff00"},
                                                     "Work": {0x71: "#0000ff"}})
        squirelib.presets.save_key_preset("Work", {0x72: "#ffffff"}, self.path)          # replaces
        self.assertEqual(squirelib.presets.key_presets(self.path)["Work"], {0x72: "#ffffff"})
        self.assertTrue(squirelib.presets.delete_key_preset("Work", self.path))
        self.assertFalse(squirelib.presets.delete_key_preset("Work", self.path))
        self.assertEqual(list(squirelib.presets.key_presets(self.path)), ["Mine"])
        stored = json.loads(self.path.read_text())
        self.assertEqual(stored, {"version": 1, "presets": {"Mine": {"keys": {"01": "#ff0000", "0a": "#00ff00"}}}})

    def test_refused_and_broken(self):
        for name, keys in (("", {1: "#ff0000"}), ("x", {}), ("x", {0x00: "#ff0000"}), ("x", {1: "red"})):
            with self.subTest(name=name, keys=keys), self.assertRaises(ValueError):
                squirelib.presets.save_key_preset(name, keys, self.path)
        self.path.write_text("not json")
        self.assertEqual(squirelib.presets.key_presets(self.path), {})
        self.path.write_text(json.dumps({"presets": {"ok": {"keys": {"01": "#ff0000"}},
                                                     "bad id": {"keys": {"00": "#ff0000"}},
                                                     "bad colour": {"keys": {"01": "red"}}}}))
        self.assertEqual(squirelib.presets.key_presets(self.path), {"ok": {1: "#ff0000"}})

    def test_preset_sends_every_key_unnamed_black(self):
        squirelib.presets.save_key_preset("Esc", {0x01: "#ff0000"}, self.path)
        colours = squirelib.presets.keyboard_keys_spec("@Esc", True, self.path)
        self.assertEqual(set(colours), set(KC["per_key"].key_ids(True)))
        self.assertEqual(colours[0x01], (0xFF, 0, 0))
        self.assertEqual(colours[0x09], (0, 0, 0))
        packets = KC["per_key"].packets(colours)
        self.assertEqual([c[2] for c in packets], [14, 14, 14, 14, 13])
        self.assertTrue(all(core.is_allowed_write(c, KB) for c in packets))
        with self.assertRaises(ValueError):
            squirelib.presets.keyboard_keys_spec("@missing", True, self.path)
        self.assertEqual(squirelib.presets.keyboard_keys_spec("01=00ff00", True, self.path), {1: (0, 0xFF, 0)})


class BuiltinKeyPresetTests(unittest.TestCase):
    def test_every_key_of_the_layout_allowed_and_read_only(self):
        for iso, count in ((True, 69), (False, 68)):
            presets = squirelib.presets.builtin_key_presets(iso)
            self.assertEqual(list(presets), ["Fixed rainbow", "Gaming", "Typing", "Modifiers", "Ocean", "Fixed sunset"])
            for name, keys in presets.items():
                with self.subTest(iso=iso, name=name):
                    self.assertEqual(len(keys), count)
                    for packet in KC["per_key"].packets(squirelib.presets.key_preset_colours(keys, iso)):
                        self.assertTrue(core.is_allowed_write(packet, KB))
        gaming = squirelib.presets.builtin_key_presets(True)["Gaming"]
        self.assertEqual({gaming[k] for k in squirelib.presets.KEY_GROUPS["wasd"] + squirelib.presets.KEY_GROUPS["arrows"]}, {"#ff0000"})
        self.assertEqual(squirelib.presets.builtin_key_presets(True)["Typing"][0x23], "#0000ff")      # F
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "keyboard-keys.json"
            with self.assertRaises(ValueError):
                squirelib.presets.save_key_preset("gaming", {1: "#ff0000"}, path)                     # a built-in name
            squirelib.presets.save_key_preset("Mine", {1: "#ff0000"}, path)
            self.assertEqual(list(squirelib.presets.all_key_presets(True, path))[:2], ["Mine", "Fixed rainbow"])
            self.assertEqual(squirelib.presets.keyboard_keys_spec("@Ocean", True, path)[0x01],
                             tuple(bytes.fromhex(squirelib.presets.builtin_key_presets(True)["Ocean"][0x01][1:])))


class KeyboardWriteTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.memory = Path(self.tmp.name) / "keyboard-lighting.json"
        from squirelib import lighting_memory           # where remember / remembered_keyboard_light look it up
        original = lighting_memory.keyboard_light_file
        lighting_memory.keyboard_light_file = lambda: self.memory
        self.addCleanup(setattr, lighting_memory, "keyboard_light_file", original)

    def captures(self):
        return json.loads((Path(__file__).parent / "protocol.json").read_text())["keyboard_writes"]

    def test_armoury_crate_single_colour_packets(self):
        data = self.captures()
        writes = data["writes"] + data["capture_2"]["writes"] + data["capture_3"]["effect_writes"]
        checked = 0
        for w in writes:
            if "packet" not in w:
                continue
            raw = bytes.fromhex(w["packet"])
            effect = KC["kb_lighting"].modes[raw[3]]
            speeds = {v: k for k, v in KC["kb_lighting"].speeds[effect].items()}
            with self.subTest(name=w["name"]):
                command = squirelib.writes.keyboard_light_command(effect, raw[6], "#" + raw[10:13].hex(), speeds[raw[5]])
                self.assertEqual(core.packet(0x02, command, 64, write=True, device=KB), raw)
                checked += 1
        self.assertGreaterEqual(checked, 17)     # every single-colour packet AC sent, starry night etc. included

    def test_armoury_crate_gradient_and_quicksand_packets(self):
        data = self.captures()
        cases = {"rainbow, left to right, AC default gradient": ("rainbow", "spectrum", "left-to-right"),
                 "rainbow, right to left": ("rainbow", "spectrum", "right-to-left"),
                 "rainbow, right to left, other AC gradient preset": ("rainbow", "sunset", "right-to-left"),
                 "ripple, default gradient": ("ripple", "spectrum", None),
                 "quicksand, default 6-colour scale": ("quicksand", None, None)}
        writes = data["capture_2"]["gradient_writes"] + [w for w in data["capture_3"]["effect_writes"] if "packets" in w]
        self.assertEqual({w["name"] for w in writes}, set(cases))
        for w in writes:
            effect, gradient, direction = cases[w["name"]]
            with self.subTest(name=w["name"]):
                commands = squirelib.writes.keyboard_light_commands(effect, 50, gradient=gradient, direction=direction)
                built = [core.packet(0x02, c, 64, write=True, device=KB) for c in commands]
                self.assertEqual(built, [bytes.fromhex(p) for p in w["packets"]])

    def test_gradient_chunks_are_checked_one_by_one(self):
        first, middle, last = squirelib.writes.keyboard_light_commands("rainbow", 50)
        for bad in (first[:9] + b"\x08" + first[10:],             # 8 stops: more than AC ever sent
                    first[:7] + b"\x09" + first[8:],              # direction 09: AC has 00..08
                    first[:4] + b"\x10" + first[5:],              # speed AC did not send
                    first[:10] + b"\x00" + first[11:],            # stop at 0 %
                    first[:-1],                                   # cut short
                    middle + b"\x64\x00\x00\x00",                 # 5 stops in one chunk
                    last[:3] + b"\x03" + last[4:],                # chunk index 03
                    bytes.fromhex("51 2c 07 01 0f 32 00 01 ff ff f6 00 01 ff 00 00 fa ff")):   # quicksand [7] 01
            with self.subTest(command=bad.hex(" ")):
                self.assertFalse(core.is_allowed_write(bad, KB))
                self.assertFalse(core.is_allowed_write(bad, MS))
        self.assertTrue(all(core.is_allowed_write(c, KB) for c in (first, middle, last)))
        with self.assertRaises(ValueError):
            squirelib.writes.keyboard_light_commands("rainbow", 50, gradient="aurora")
        with self.assertRaises(ValueError):
            squirelib.writes.keyboard_light_commands("ripple", 50, direction="left-to-right")   # ripple has no direction
        with self.assertRaises(ValueError):
            squirelib.writes.keyboard_light_commands("host-driven", 50)

    # capture_4 (Windows, 2026-11-22): every AC packet must come out of Squire byte for byte
    C1 = "14:6500ff,29:0006ff,43:00faff,57:01ff00,72:fff600,86:ff7807,100:ff000d"    # stop 1 recoloured
    C4 = "14:6500ff,29:0006ff,43:00faff,57:ebf5eb,72:fff600,86:ff7807,100:ff000d"    # + stop 4
    C6 = "14:6500ff,29:0006ff,43:00faff,57:ebf5eb,72:fff600,86:3dff00,100:ff000d"    # + stop 6
    REMOVED = "14:6500ff,29:0006ff,43:00faff,57:ebf5eb,72:fff600,100:ff000d"         # stop 6 removed
    DRAGGED = "14:6500ff,29:0006ff,43:00faff,57:ebf5eb,83:fff600,100:ff000d"         # stop 5 72 -> 83 %

    def capture_4_multi_chunk_cases(self):
        rb_ = dict(effect="rainbow", brightness=50, speed="slow", direction="outwards", gradient="sunset")
        cases = {}
        for speed in ("fast", "normal", "slow"):
            cases[f"rainbow {speed} (chunk 02)"] = {**rb_, "speed": speed}
            cases[f"ripple {speed} (chunk 02)"] = dict(effect="ripple", brightness=50, speed=speed)
            cases[f"quicksand {speed} (chunk 01)"] = dict(effect="quicksand", brightness=50, speed=speed)
        names = ["up", "down", "left", "right", "up-left", "up-right", "down-left", "down-right", "outwards"]
        for i, (code, name) in enumerate(zip("06 02 04 00 05 07 03 01 08".split(), names)):
            label = {0: "1st button: up", 1: "2nd: down", 2: "3rd: left", 3: "4th: right", 8: "9th: centre outwards"}
            cases[f"direction {code} ({label.get(i, f'{i + 1}th: diagonal')})"] = {**rb_, "direction": name}
        cases["(chunks 01 / 00 for the directions above)"] = rb_
        presets = ["red", "blue-red", "sunset", "lime-cyan", "yellow-magenta", "pink-purple", "spectrum"]
        labels = ["red", "blue -> red", "orange / pink / red", "lime / cyan", "yellow / magenta", "pink / purple",
                  "spectrum"]
        for n, (preset, label) in enumerate(zip(presets, labels), 1):
            for suffix in (" (chunk 02; 01 and 00 zero)", " (chunk 02)", " (chunk 01)", " (chunk 00)"):
                cases[f"preset {n} {label}{suffix}"] = cases[f"preset {n}{suffix}"] = {**rb_, "gradient": preset}
        cases["custom: stop 1 colour 65 00 ff (chunk 02)"] = {**rb_, "gradient": self.C1}
        cases["custom: stop 4 colour eb f5 eb (chunk 01)"] = {**rb_, "gradient": self.C4}
        cases["custom: stop 6 colour 3d ff 00 (chunk 01; chunk 00 unchanged)"] = {**rb_, "gradient": self.C6}
        for code, thickness in (("00", "low"), ("01", "normal"), ("02", "strong")):
            cases[f"rainbow thickness {code} (chunk 02)"] = {**rb_, "gradient": self.C6, "thickness": thickness}
            cases[f"ripple thickness {code}"] = dict(effect="ripple", brightness=50, speed="slow", gradient="red",
                                                     thickness=thickness)
        cases["rainbow: stop removed, 6 stops (chunk 02)"] = {**rb_, "gradient": self.REMOVED}
        cases["rainbow: stop removed (chunk 01; chunk 00 zero)"] = {**rb_, "gradient": self.REMOVED}
        cases["rainbow: stop 5 dragged 72 % -> 83 % (chunk 01; chunk 02 as above, chunk 00 zero)"] = \
            {**rb_, "gradient": self.DRAGGED}
        cases["ripple slow, spectrum (chunk 02)"] = dict(effect="ripple", brightness=50, speed="slow")
        cases["ripple preset 1 red (chunk 02; 01 and 00 zero)"] = dict(effect="ripple", brightness=50, speed="slow",
                                                                     gradient="red")
        qs = dict(effect="quicksand", brightness=50, speed="slow")
        cases["quicksand colour scale, down (chunk 01)"] = {**qs, "mode": "scale", "direction": "down"}
        cases["quicksand random (chunk 01)"] = {**qs, "mode": "random"}
        cases["quicksand up (chunk 01)"] = {**qs, "direction": "up"}
        cases["(quicksand chunk 00, unchanged)"] = qs
        return cases

    def test_armoury_crate_capture_4(self):
        data = self.captures()["capture_4"]
        cases = self.capture_4_multi_chunk_cases()
        modes = {v: k for k, v in KC["kb_lighting"].colour_modes.items()}
        checked = 0
        for block, content in data.items():
            if block.startswith("_"):
                continue
            for w in content["writes"]:
                raw = bytes.fromhex(w["packet"])
                with self.subTest(block=block, name=w["name"]):
                    if raw[0] == 0x03:                       # AC's lighting off also sends 51 36 to the mouse
                        self.assertFalse(core.is_allowed_write(raw[1:7], MS))
                        self.assertFalse(core.is_allowed_write(raw[1:7], KB))
                        continue
                    if raw[1:3] == KC["kb_warning"].write_prefix:
                        commands = [KC["kb_warning"].command(raw[5])]
                    elif raw[1:3] == KC["kb_lighting"].write_prefix and w["name"] in cases:
                        commands = squirelib.writes.keyboard_light_commands(**cases[w["name"]])
                        commands = [c for c in commands if c[3] == raw[4]]      # the chunk this entry shows
                    else:
                        effect = KC["kb_lighting"].modes[raw[3]]
                        speed = {v: k for k, v in KC["kb_lighting"].speeds[effect].items()}[raw[5]]
                        options = {}
                        if effect in kb_lighting.OPTION_EFFECTS:
                            options = dict(mode=modes[raw[7]], color2="#" + raw[13:16].hex(),
                                           background="#" + raw[16:19].hex())
                        commands = squirelib.writes.keyboard_light_commands(effect, raw[6], "#" + raw[10:13].hex(), speed, **options)
                    self.assertEqual(len(commands), 1)
                    self.assertEqual(core.packet(0x02, commands[0], 64, write=True, device=KB), raw)
                    checked += 1
        self.assertGreaterEqual(checked, 90)
        self.assertEqual(core.packet(0x02, KC["kb_lighting"].save, 64, write=True, device=KB),
                         bytes.fromhex(data["warning_levels"]["save"]))

    def test_off_is_acs_black_static(self):
        off = bytes.fromhex(self.captures()["capture_4"]["brightness_off"]["writes"][-1]["packet"])
        self.assertEqual(core.packet(0x02, squirelib.writes.keyboard_light_command("off", 100, "#ff0000"), 64, write=True,
                                   device=KB), off)                  # brightness and colour are fixed
        value = KC["kb_lighting"].value("off", 80)
        self.assertEqual((value["brightness"], value["color"], KC["kb_lighting"].effect_read("off")), (4, "#000000", "static"))

    def test_effect_options(self):
        single = squirelib.writes.keyboard_light_command("raindrop", 50, "#ffffff", mode="single", color2="#00ff00")
        self.assertEqual(single[12:15], b"\0\0\0")                           # no second colour in single mode
        double = squirelib.writes.keyboard_light_command("current", 50, "#ff0000", mode="double")
        self.assertEqual(double[12:15].hex(), "ff00ff")                      # AC's second colour
        self.assertEqual(KC["kb_lighting"].value("starry-night", 50, background="#000000")["background"], None)
        custom = KC["kb_lighting"].value("rainbow", 50, gradient="14:FF0000, 100:0000FF")
        self.assertEqual(custom["gradient"], "14:ff0000,100:0000ff")
        for bad in (dict(effect="current", brightness=50, mode="scale"),
                    dict(effect="quicksand", brightness=50, mode="double"),
                    dict(effect="quicksand", brightness=50, direction="left"),
                    dict(effect="rainbow", brightness=50, thickness="thick"),
                    dict(effect="rainbow", brightness=50, gradient="14:ff0000"),                  # one stop
                    dict(effect="rainbow", brightness=50, gradient="50:ff0000,14:00ff00"),        # not ascending
                    dict(effect="rainbow", brightness=50, gradient="0:ff0000,100:00ff00"),        # 0 %
                    dict(effect="rainbow", brightness=50, gradient=",".join(f"{p}:ffffff" for p in range(10, 90, 10))),
                    dict(effect="raindrop", brightness=50, background="#12345")):
            with self.subTest(**bad), self.assertRaises(ValueError):
                KC["kb_lighting"].value(**bad)
        for hex_ in ("51 2c 09 00 14 32 00 ff ff ff ff ff 00 ff 00 00 00 00",   # single with a second colour
                     "51 2c 09 00 14 32 02 ff ff ff ff ff 00 00 00 00 00 00",   # colour mode 02
                     "51 2c 09 00 14 32 00 ff ff ff ff ff",                     # options cut off
                     "51 2c 00 00 ff 32 10 ff ff ff 00 00",                     # static with a colour mode
                     "51 2c 07 01 0f 32 02 02 ff ff f6 00 01 ff 00 00 fa ff",   # quicksand mode 02
                     "51 2c 07 01 0f 32 00 04 ff ff f6 00 01 ff 00 00 fa ff",   # quicksand direction 04
                     "51 2c 04 02 3e 32 00 00 03 07 0e f5 00 ff 1d 00 06 ff",   # thickness 03
                     "51 2c 05 02 64 32 00 00 02 07 0e f5 00 ff 1d 00 06 ff",   # ripple with a direction
                     "51 2c 04 02 3e 32 00 00 02 01 0e f5 00 ff"):              # one stop
            with self.subTest(command=hex_):
                self.assertFalse(core.is_allowed_write(bytes.fromhex(hex_), KB))

    def test_warning_never(self):
        self.assertEqual(KC["kb_warning"].command(0).hex(" "), "51 3a 00 00 00")
        s = settings.KeyboardSettings("k", "omni")
        core.parse_keyboard_settings(s, "battery", bytes.fromhex("12 01 00 00 00 46 02 01 00 00 46 81 0f 00"))
        self.assertEqual((s.low_warning, settings.warning_text(s.low_warning)), (0, "never"))
        self.assertEqual(core.parse_warning(KB, bytes.fromhex("12 01 00 00 00 46 02 01 00 00 46"), 0), 0)
        self.assertIsNone(core.parse_warning(MS, bytes.fromhex("12 07 00 00 46 02 00 00 00 00"), 0))
        low = battery("keyboard", "Falchion", "omni", 3, low_warning=0)
        notes = []
        self.assertEqual(notify.check_low_battery([low], Path(self.tmp.name) / "state.json",
                                              lambda *a: notes.append(a)), [])
        self.assertEqual(notes, [])                                           # set to never: Squire is quiet too

    def test_old_remembered_values_are_migrated(self):
        self.memory.write_text(json.dumps({"profiles": {
            "4": {"effect": "reactive", "brightness": 75, "color": "#f6f5f4", "speed": "fast"},
            "2": {"effect": "rainbow", "brightness": 50, "color": "#000000", "speed": "normal", "gradient": "sunset",
                  "direction": "right-to-left"}}}))
        self.assertEqual(lighting_memory.remembered_keyboard_light(4, "reactive")["speed"], "normal")   # 0f was always sent
        self.assertEqual(lighting_memory.remembered_keyboard_light(2, "rainbow")["direction"], "left")
        lighting_memory.remember_keyboard_light(1, KC["kb_lighting"].value("reactive", 50, speed="fast"))
        data = json.loads(self.memory.read_text())
        self.assertEqual((data["version"], data["profiles"]["4"]["speed"], data["profiles"]["1"]["speed"]),
                         (2, "normal", "fast"))                               # migrated once, new "fast" kept

    def test_armoury_crate_power_packets(self):
        for w in self.captures()["capture_3"]["power_writes"]:
            raw = bytes.fromhex(w["packet"])
            with self.subTest(name=w["name"]):
                if raw[1:3] == b"\x51\x38":
                    command = KC["kb_sleep"].command(MC["power"].power_off_minutes[raw[5]])
                else:
                    command = KC["kb_warning"].command(raw[5])
                self.assertEqual(core.packet(0x02, command, 64, write=True, device=KB), raw)
        save = bytes.fromhex(self.captures()["save"]["packet"])
        self.assertEqual(core.packet(0x02, KC["kb_lighting"].save, 64, write=True, device=KB), save)

    def test_squire_writes_confirmed_on_the_device(self):
        data = self.captures()["squire_writes"]["writes"]
        for w in data:
            with self.subTest(name=w["name"]):
                if w["function"] == "keyboard_light_commands":
                    built = [core.packet(0x02, c, 64, write=True, device=KB)
                             for c in squirelib.writes.keyboard_light_commands(*w["args"], **w.get("kwargs", {}))]
                    heads = [bytes.fromhex(p) for p in w["packets"]]
                    self.assertEqual([p[:len(h)] for p, h in zip(built, heads)], heads)
                    self.assertTrue(all(set(p[len(h):]) <= {0} for p, h in zip(built, heads)))
                    self.assertEqual(len(built), len(heads))
                    continue
                command = BUILDERS[w["function"]](*w["args"])
                head = bytes.fromhex(w["packet"])
                packet = core.packet(0x02, command, 64, write=True, device=KB)
                self.assertEqual(packet[:len(head)], head)
                self.assertEqual(set(packet[len(head):]), {0})
                if "read_back" in w and w["function"] == "keyboard_light_command":
                    s = settings.KeyboardSettings("k", "omni")
                    core.parse_keyboard_settings(s, "profile", bytes.fromhex(w["read_back"])[1:])
                    self.assertEqual(s.light_mode, w["args"][0])
                    core.parse_keyboard_settings(s, "profile", bytes.fromhex(w["after_power_cycle"])[1:])
                    self.assertEqual(s.light_mode, "raindrop")        # unsaved: lost after off/on
                elif "read_back" in w:
                    s = settings.KeyboardSettings("k", "omni")
                    core.parse_keyboard_settings(s, "battery", bytes.fromhex(w["read_back"])[1:])
                    self.assertEqual({k: getattr(s, k) for k in w["expect"]}, w["expect"])
                    if "after_power_cycle" in w:                       # saved: survives off/on
                        core.parse_keyboard_settings(s, "battery", bytes.fromhex(w["after_power_cycle"])[1:])
                        self.assertEqual({k: getattr(s, k) for k in w["expect"]}, w["expect"])
                if w.get("save"):
                    self.assertEqual(core.packet(0x02, KC["kb_lighting"].save, 64, write=True, device=KB)[:3].hex(" "),
                                     w["save_packet"])

    def test_defaults_and_wired_framing(self):
        self.assertEqual(squirelib.writes.keyboard_light_command("breathing", 100, "#3584e4").hex(" "),
                         "51 2c 01 00 1e 64 00 ff ff 35 84 e4")              # normal speed
        self.assertEqual(squirelib.writes.keyboard_light_command("reactive", 100, "#0002ff")[4], 0x0F)   # AC's normal
        self.assertEqual(squirelib.writes.keyboard_light_command("color-cycle", 50, "#ff0000")[9:], b"\0\0\0")
        self.assertEqual(KC["kb_sleep"].command(None).hex(" "), "51 38 00 00 ff")
        data = core.packet(None, KC["kb_sleep"].command(3), 65, write=True, device=KB)
        self.assertEqual((len(data), data[:6].hex(" ")), (65, "00 51 38 00 00 02"))

    def test_invalid_values_are_refused(self):
        for call in (lambda: squirelib.writes.keyboard_light_command("rainbow", 50),          # gradient: not yet
                     lambda: squirelib.writes.keyboard_light_command("host-driven", 50),      # not an effect Squire writes
                     lambda: squirelib.writes.keyboard_light_command("ripple", 50),           # a gradient: keyboard_light_commands
                     lambda: squirelib.writes.keyboard_light_command("reactive", 50, speed="none"),
                     lambda: squirelib.writes.keyboard_light_command("static", 101),
                     lambda: squirelib.writes.keyboard_light_command("static", 50, "#12345"),
                     lambda: KC["kb_sleep"].command(4), lambda: KC["kb_warning"].command(25)):
            with self.assertRaises(ValueError):
                call()

    def test_everything_else_stays_refused(self):
        for hex_ in ("51 2c 00 00 0f 32 00 ff ff ff 00 00",   # static with a speed
                     "51 2c 01 00 10 32 00 ff ff ff 00 00",   # breathing speed AC never sent
                     "51 2c 02 00 1f 32 00 ff ff ff 00 00",   # colour cycle with a colour
                     "51 2c 00 00 ff 65 00 ff ff ff 00 00",   # 101 %
                     "51 2c 00 00 ff 32 00 00 00 ff 00 00",   # [7..8] not ff ff
                     "51 2c 04 02 3e 32 00 00 02 07 0e f5",   # rainbow gradient chunk
                     "51 2c 00 00 ff 32 00 ff ff ff 00",      # cut short
                     "51 38 00 00 05", "51 38 00 01 02", "51 3a 00 00 3c", "51 3a 00 00 19",
                     "50 03", "50 02 01", "51 28 00 00 00 64 ff 00 00 00 00 00"):
            with self.subTest(command=hex_):
                self.assertFalse(core.is_allowed_write(bytes.fromhex(hex_), KB))

    def make(self, awake=True, keep=True, save_echo=True, refuse_chunk=None, refusals=99):
        """Fake Falchion on the Omni: keeps effect, sleep and warning like the real one; never reports a colour.
        refuse_chunk: a lighting chunk index (02 / 01 / 00) answered only with ff aa, the first `refusals` times
        (as via the Omni when the first chunk lands in the radio link's slow slot)."""
        state = {"effect": 0x03, "sleep": 0x02, "warn": 20, "refused": 0}
        sent = []

        class Dev(FakeDevice):
            def write(self, data):
                data = bytes(data)
                sent.append(data)
                assert data[0] == 0x02, "keyboard traffic must use report ID 02"
                cmd = data[1:]
                if not awake:
                    self.replies = [[0x02, 0xFF, 0xAA] + [0] * 61]
                elif cmd[:2] == b"\x12\x01":
                    self.replies = [settings_reply(core.KEYBOARD_QUERY, {5: 71, 6: state["sleep"], 9: state["warn"], 10: 71}, rid=0x02)]
                elif cmd[:2] == b"\x12\x00":
                    self.replies = [settings_reply(cmd[:2], {9: state["effect"], 10: 1}, rid=0x02)]
                elif cmd[:2] in (b"\x51\x2c", b"\x51\x38", b"\x51\x3a"):
                    refused = (cmd[:2] == b"\x51\x2c" and cmd[3] == refuse_chunk and state["refused"] < refusals)
                    if keep and not refused:
                        if cmd[:2] == b"\x51\x2c":
                            state["effect"] = cmd[2]
                        elif cmd[:2] == b"\x51\x38":
                            state["sleep"] = cmd[4]
                        else:
                            state["warn"] = cmd[4]
                    # the receiver answers ff aa first (provisional), then the echo (chunk writes: up to [3])
                    echo = settings_reply(cmd[:4], {}, rid=0x02)
                    if refused:
                        state["refused"] += 1
                        echo = [0x02, 0xFF, 0xAA] + [0] * 61
                    self.replies = [[0x02, 0xFF, 0xAA] + [0] * 61, echo]
                elif cmd[:2] == b"\x50\x55":
                    self.replies = [settings_reply(cmd[:2], {}, rid=0x02)] if save_echo else []
                elif cmd[:2] == b"\xc0\x81":
                    self.replies = [[0x02, 0xFF, 0xAA] + [0] * 61]          # per-key colours: never acknowledged here
                return len(data)

        class Backend:
            def enumerate(self, vid, pid):
                return [{"path": b"omni", "product_id": pid, "usage_page": 0xFF00, "interface_number": 2}] \
                    if pid == core.PID_OMNI else []

            def device(self):
                return Dev([])

        return Backend(), sent, state

    def test_sleep_write_read_back_and_save(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_keyboard_sleep(5, save=True, hid=backend)
        self.assertEqual((result.status, result.saved), ("ok", True))
        self.assertEqual((result.before, result.after), ({"sleep_minutes": 3}, {"sleep_minutes": 5}))
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 01", "12 01", "51 38", "12 01", "50 55"])
        self.assertEqual(sent[2][:6].hex(" "), "02 51 38 00 00 03")

    def test_warning_without_save(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_keyboard_warning(10, hid=backend)
        self.assertEqual((result.status, result.saved, state["warn"]), ("ok", False, 10))
        self.assertNotIn("50 55", [p[1:3].hex(" ") for p in sent])

    def test_light_checks_the_effect_and_says_the_colour_is_unchecked(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_keyboard_light("static", 100, "#ff0000", hid=backend)
        self.assertEqual(result.status, "ok")
        self.assertEqual((result.before, result.after), ({"light_mode": "reactive", "profile": 1},
                                                         {"light_mode": "static", "profile": 1}))
        self.assertIn("cannot be read", result.message)
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 01", "12 00", "51 2c", "12 00"])

    def test_saved_light_is_remembered_per_profile(self):
        backend, _, _ = self.make()
        self.assertIsNone(lighting_memory.remembered_keyboard_light(1, "static"))
        squirelib.writes.set_keyboard_light("static", 40, "#FF0000", hid=backend)           # not saved: not remembered
        self.assertIsNone(lighting_memory.remembered_keyboard_light(1, "static"))
        result = squirelib.writes.set_keyboard_light("breathing", 60, "#00FF00", speed="slow", save=True, hid=backend)
        self.assertTrue(result.saved)
        value = {"effect": "breathing", "brightness": 60, "color": "#00ff00", "speed": "slow", "gradient": None,
                 "direction": None, "thickness": None, "mode": None, "color2": None, "background": None}
        self.assertEqual(lighting_memory.remembered_keyboard_light(1, "breathing"), value)
        self.assertIsNone(lighting_memory.remembered_keyboard_light(1, "raindrop"))       # changed elsewhere: stale
        self.assertIsNone(lighting_memory.remembered_keyboard_light(2, "breathing"))      # other profile
        lighting_memory.remember_keyboard_light(2, {"effect": "static", "brightness": 101, "color": "#000000", "speed": "none"})
        self.assertIsNone(lighting_memory.remembered_keyboard_light(2, "static"))         # invalid values are ignored
        self.memory.write_text("not json")
        self.assertIsNone(lighting_memory.remembered_keyboard_light(1, "breathing"))
        lighting_memory.remember_keyboard_light(3, value)                                  # a broken file is replaced
        self.assertEqual(lighting_memory.remembered_keyboard_light(3, "breathing"), value)

    def test_gradient_is_sent_in_three_chunks_then_read_back_once(self):
        backend, sent, state = self.make()
        result = squirelib.writes.set_keyboard_light("rainbow", 50, gradient="sunset", direction="right-to-left", save=True, hid=backend)
        self.assertEqual((result.status, result.saved, state["effect"]), ("ok", True, 0x04))
        self.assertEqual([p[1:5].hex(" ") for p in sent],
                         ["12 01 00 00", "12 00 00 00", "51 2c 04 02", "51 2c 04 01", "51 2c 04 00", "12 00 00 00",
                          "50 55 00 00"])
        self.assertEqual(lighting_memory.remembered_keyboard_light(1, "rainbow"),
                         {"effect": "rainbow", "brightness": 50, "color": "#000000", "speed": "normal",
                          "gradient": "sunset", "direction": "left", "thickness": "strong", "mode": None,
                          "color2": None, "background": None})

    def test_a_refused_chunk_stops_before_the_rest_also_after_one_repeat(self):
        backend, sent, state = self.make(refuse_chunk=0x02)
        with unittest.mock.patch("squirelib.session.CHUNK_REPEAT_PAUSE_S", 0):
            result = squirelib.writes.set_keyboard_light("ripple", 50, save=True, hid=backend)
        self.assertEqual((result.status, result.saved), ("error", False))
        once = ["12 01 00 00", "12 00 00 00", "51 2c 05 02"]
        self.assertEqual([p[1:5].hex(" ") for p in sent], once + once)        # repeated in full once, then given up
        self.assertEqual(result.message, "chunk 51 2c 05 02: refused (ff aa), also after one repeat; nothing saved")
        self.assertEqual(len(result.sent), 2)                                   # both tries are listed

    def test_a_refused_last_chunk_is_repeated_in_full_once(self):
        """Via the Omni the Falchion refuses the last chunk when the first lands in the slow radio slot; one full
        repeat goes through (protocol.json keyboard_writes.omni_chunk_timing)."""
        backend, sent, state = self.make(refuse_chunk=0x00, refusals=1)
        with unittest.mock.patch("squirelib.session.CHUNK_REPEAT_PAUSE_S", 0):
            result = squirelib.writes.set_keyboard_light("rainbow", 100, save=True, hid=backend)
        self.assertEqual((result.status, result.saved), ("ok", True))
        once = ["12 01", "12 00", "51 2c 04 02", "51 2c 04 01", "51 2c 04 00"]
        self.assertEqual([p[1:3].hex(" ") if p[1] == 0x12 else p[1:5].hex(" ") for p in sent],
                         once + once + ["12 00", "50 55 00 00"])                # saved once, after the repeat
        self.assertEqual(state["effect"], 0x04)

    def test_per_key_colours_are_not_repeated(self):
        """Per-key packets are acknowledged (c0 82), not echoed: the repeat rule is only for echoed gradient chunks."""
        backend, sent, _ = self.make()
        colours = {key: (255, 0, 0) for key in KC["per_key"].key_ids(True)}       # five packets
        with unittest.mock.patch("squirelib.session.CHUNK_REPEAT_PAUSE_S", 0):
            result = squirelib.writes.set_keyboard_key_colours(colours, hid=backend)
        self.assertEqual(result.status, "error")
        self.assertEqual([p[1:3].hex(" ") for p in sent].count("c0 81"), 1)    # stopped at the first, no repeat
        self.assertNotIn("repeat", result.message)

    def test_a_single_packet_is_not_repeated(self):
        backend, sent, _ = self.make(refuse_chunk=0x00)                         # static: 51 2c 00 00 ...
        result = squirelib.writes.set_keyboard_light("static", 50, "#00ff00", save=True, hid=backend)
        self.assertEqual(result.status, "mismatch")          # one packet: ff aa is provisional, the read-back decides
        self.assertEqual([p[1:3].hex(" ") for p in sent].count("51 2c"), 1)

    def test_old_remembered_values_without_gradient_keys_still_load(self):
        lighting_memory.remember_keyboard_light(4, {"effect": "reactive", "brightness": 75, "color": "#F6F5F4", "speed": "fast"})
        self.assertEqual(lighting_memory.remembered_keyboard_light(4, "reactive")["color"], "#f6f5f4")

    def test_mismatch_is_never_saved(self):
        backend, sent, _ = self.make(keep=False)
        result = squirelib.writes.set_keyboard_sleep(5, save=True, hid=backend)
        self.assertEqual((result.status, result.saved), ("mismatch", False))
        self.assertNotIn("50 55", [p[1:3].hex(" ") for p in sent])

    def test_unconfirmed_save_is_not_saved(self):
        backend, _, _ = self.make(save_echo=False)
        result = squirelib.writes.set_keyboard_sleep(5, save=True, hid=backend)
        self.assertFalse(result.saved)
        self.assertIn("50 55", result.message)

    def test_asleep_writes_nothing(self):
        backend, sent, _ = self.make(awake=False)
        result = squirelib.writes.set_keyboard_light("static", 100, "#ff0000", hid=backend)
        self.assertEqual(result.status, "asleep")
        self.assertEqual([p[1:3].hex(" ") for p in sent], ["12 01"])

    def test_dry_run_touches_no_device(self):
        class NoBackend:
            def enumerate(self, *a):
                raise AssertionError("dry run must not enumerate")
        result = squirelib.writes.set_keyboard_sleep(None, save=True, dry_run=True, hid=NoBackend())
        self.assertEqual(result.sent, ["02 51 38 00 00 ff … (Omni, 64 bytes)", "00 51 38 00 00 ff … (wired, 65 bytes)",
                                       "02 50 55 … (Omni, 64 bytes)", "00 50 55 … (wired, 65 bytes)"])

    def test_mouse_command_is_refused_on_the_keyboard_path(self):
        backend, sent, _ = self.make()
        for command in (MC["power"].command(5, 20), lambda before: MC["power"].command(5, 20)):
            with self.assertRaises(ValueError):
                core.write_verified(command, "battery", lambda s: {}, lambda a, b: True, hid=backend, device=KB)
        self.assertNotIn("51 37", [p[1:3].hex(" ") for p in sent])


class BoardReadTests(unittest.TestCase):
    """squirelib.board.read_board() reads the ASUS motherboard from a DMI directory (no hardware, no root)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dmi = Path(tmp.name)
        patcher = unittest.mock.patch.object(squirelib.state, "IS_LINUX", True)
        patcher.start()
        self.addCleanup(patcher.stop)

    def write_dmi(self, **files):
        for name, value in files.items():
            (self.dmi / name).write_text(value + "\n")

    def test_reads_an_asus_board(self):
        self.write_dmi(board_vendor="ASUSTeK COMPUTER INC.", board_name="ROG STRIX B550-I GAMING",
                       bios_version="3607", bios_date="03/18/2024")
        board = board_mod.read_board(self.dmi)
        self.assertEqual((board.vendor, board.model), ("ASUSTeK COMPUTER INC.", "ROG STRIX B550-I GAMING"))
        self.assertEqual(board.bios(), "3607 (03/18/2024)")

    def test_non_asus_board_is_ignored(self):
        self.write_dmi(board_vendor="Gigabyte Technology Co., Ltd.", board_name="B550 AORUS", bios_version="F15")
        self.assertIsNone(board_mod.read_board(self.dmi))

    def test_missing_model_gives_none(self):
        self.write_dmi(board_vendor="ASUSTeK COMPUTER INC.")
        self.assertIsNone(board_mod.read_board(self.dmi))

    def test_missing_bios_fields_are_empty_not_an_error(self):
        self.write_dmi(board_vendor="ASUSTeK COMPUTER INC.", board_name="ROG STRIX B550-I GAMING")
        board = board_mod.read_board(self.dmi)
        self.assertEqual((board.bios_version, board.bios_date, board.bios()), ("", "", "unknown"))

    def test_none_off_linux(self):
        self.write_dmi(board_vendor="ASUSTeK COMPUTER INC.", board_name="ROG STRIX B550-I GAMING")
        with unittest.mock.patch.object(squirelib.state, "IS_LINUX", False):
            self.assertIsNone(board_mod.read_board(self.dmi))

    def test_absent_dmi_dir_gives_none(self):
        self.assertIsNone(board_mod.read_board(self.dmi / "does-not-exist"))


if __name__ == "__main__":
    unittest.main()
