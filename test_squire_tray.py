"""Tests for the Linux tray app's logic (linux/squire_tray.py). No GTK and no hardware needed."""
# Before squire is imported: every file Squire keeps goes to a temp folder, never the real state directory.
import os as _os  # noqa: E402
import tempfile as _tempfile  # noqa: E402
_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")
_os.environ["SQUIRE_CORE"] = "python"   # these tests check the Python core; test_rust_core.py the Rust one

import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent / "linux"))
import squire_tray as tray  # noqa: E402
import squire  # noqa: E402
from squirelib import (  # noqa: E402,F401
    capabilities, core, lighting_memory, notify, protocol, registry, routes, session, settings, swiftbar, transport)
from squirelib.capabilities import kb_lighting  # noqa: E402,F401
from squirelib.transport import bluez  # noqa: E402,F401
from squirelib.session import Battery  # noqa: E402
import squirelib.bluetooth  # noqa: E402,F401  (bluetooth, presets, state, writes: fully qualified, the tests use
import squirelib.presets  # noqa: E402,F401   these names for locals)
import squirelib.state  # noqa: E402,F401
import squirelib.writes  # noqa: E402,F401

MC, KC = core.CAPABILITIES[core.MOUSE.id], core.CAPABILITIES[core.KEYBOARD.id]   # the mouse's / keyboard's capabilities


# Devices are named by their model id (devices.json); the tests name them by kind and map here.
KB, MS = core.KEYBOARD.id, core.MOUSE.id
ID = {"keyboard": KB, "mouse": MS}


def battery(kind, *args, **kwargs):
    """A Battery for the one model of this kind (device = model id)."""
    return session.Battery(ID[kind], *args, kind=kind, **kwargs)


def kb(pct, charging=False, warning=20, status="ok", connection="omni"):
    return battery("keyboard", "ROG Falchion RX LP", connection, pct, charging, status, low_warning=warning)


class LabelTests(unittest.TestCase):
    def test_panel_label(self):
        self.assertEqual(tray.panel_label(kb(78)), "78%")
        self.assertEqual(tray.panel_label(kb(78, charging=True)), "78%" + tray.BOLT)
        self.assertEqual(tray.panel_label(kb(None, status="asleep")), "–")
        self.assertEqual(tray.panel_label(None), "–")

    def test_panel_text_shows_both_devices_in_one_label(self):
        text = tray.panel_text({KB: kb(78, charging=True)})
        self.assertEqual(text, f"\u2328\ufe0e 78%{tray.BOLT}  \U0001f5b1\ufe0e –")
        self.assertEqual(tray.panel_text({}), "\u2328\ufe0e –  \U0001f5b1\ufe0e –")

    def test_icon_ships_with_the_app(self):
        self.assertTrue((Path(tray.icon_dir()) / f"{tray.ICON}.svg").is_file())

    def test_bolt_is_text_style_not_emoji(self):
        self.assertTrue(tray.BOLT.endswith("︎"))

    def test_bar(self):
        self.assertEqual(tray.bar(0), "▱" * 10)
        self.assertEqual(tray.bar(78), "▰" * 8 + "▱" * 2)
        self.assertEqual(tray.bar(100), "▰" * 10)

    def test_device_lines(self):
        self.assertEqual(tray.device_lines(kb(78), "x"),
                         ["ROG Falchion RX LP", "▰▰▰▰▰▰▰▰▱▱  78%", "Omni receiver · warning at 20%"])
        self.assertIn("charging", tray.device_lines(kb(50, charging=True), "x")[1])
        self.assertIn("low", tray.device_lines(kb(20), "x")[1])            # at the device warning level
        self.assertNotIn("low", tray.device_lines(kb(25), "x")[1])
        self.assertIn("low", tray.device_lines(kb(25, warning=30), "x")[1])
        self.assertEqual(tray.device_lines(kb(50, connection="wired"), "x")[2], "Wired · warning at 20%")
        self.assertEqual(tray.device_lines(kb(50, warning=None), "x")[2], "Omni receiver · warning at 20%")
        self.assertEqual(tray.device_lines(kb(50, warning=0), "x")[2], "Omni receiver · no low-battery warning")
        self.assertEqual(tray.device_lines(kb(58, warning=None, connection="bluetooth"), "x")[1:],
                         ["▰▰▰▰▰▰▱▱▱▱  58%", "Bluetooth · level only, no charging state"])

    def test_unreachable_device_lines(self):
        self.assertEqual(tray.device_lines(None, "ROG Keris II Origin"), ["ROG Keris II Origin", "Not found"])
        self.assertEqual(tray.device_lines(kb(None, status="asleep"), "x")[1], "Asleep / not connected")
        self.assertIn("udev", tray.device_lines(kb(None, status="no-access"), "x")[1])


class SettingsTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)

    def test_defaults_and_roundtrip(self):
        path = self.dir / "a" / "settings.json"
        self.assertEqual(tray.load_settings(path), {"notify_when_low": True, "show_percentages": True})
        tray.save_settings({"notify_when_low": False, "show_percentages": False}, path)
        self.assertEqual(tray.load_settings(path), {"notify_when_low": False, "show_percentages": False})

    def test_old_settings_file_keeps_percentages_on(self):
        path = self.dir / "settings.json"
        path.write_text('{"notify_when_low": false}')   # written before 0.4.1
        self.assertEqual(tray.load_settings(path), {"notify_when_low": False, "show_percentages": True})

    def test_corrupt_settings_fall_back(self):
        path = self.dir / "settings.json"
        defaults = {"notify_when_low": True, "show_percentages": True}
        path.write_text('{"notify_when_low": "no", "show_percentages": 0}')
        self.assertEqual(tray.load_settings(path), defaults)
        path.write_text("garbage")
        self.assertEqual(tray.load_settings(path), defaults)


    def test_launch_at_login_writes_and_removes_entry(self):
        path = self.dir / "autostart" / "squire-gear.desktop"
        self.assertTrue(tray.set_launch_at_login(True, path))
        entry = path.read_text()
        self.assertIn("X-GNOME-Autostart-enabled=true", entry)
        self.assertIn(str(Path(tray.__file__).resolve()), entry)
        self.assertFalse(tray.set_launch_at_login(False, path))
        self.assertFalse(tray.set_launch_at_login(False, path))   # already gone: no error

    def test_packaged_launcher_is_used_for_autostart(self):
        with mock.patch.dict(os.environ, {"SQUIRE_EXEC": "/usr/bin/squire-tray"}):
            self.assertEqual(tray.launch_command(), '"/usr/bin/squire-tray"')

    def test_exec_line_quotes_special_characters(self):
        with mock.patch.object(tray.sys, "executable", '/opt/my "py"/python3'), \
                mock.patch.dict(os.environ, {"SQUIRE_EXEC": ""}):
            self.assertTrue(tray.launch_command().startswith('"/opt/my \\"py\\"/python3" "'))


class EnvironmentTests(unittest.TestCase):
    def test_unsnap_restores_session_values(self):
        env = {
            "XDG_DATA_DIRS": "/snap/code/1/usr/share:/usr/share",
            "XDG_DATA_DIRS_VSCODE_SNAP_ORIG": "/usr/share/ubuntu:/usr/share",
            "GDK_PIXBUF_MODULE_FILE": "/snap/code/1/x",
            "GDK_PIXBUF_MODULE_FILE_VSCODE_SNAP_ORIG": "",
            "GSETTINGS_SCHEMA_DIR": "/home/u/snap/code/1/.local/share/glib-2.0/schemas",
            "GTK_PATH": "/usr/lib/gtk-3.0",   # not from a snap: kept
        }
        with mock.patch.dict(os.environ, env, clear=True):
            tray.unsnap_environment()
            self.assertEqual(dict(os.environ), {"XDG_DATA_DIRS": "/usr/share/ubuntu:/usr/share",
                                                "GTK_PATH": "/usr/lib/gtk-3.0"})

    def test_single_instance(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, {"XDG_RUNTIME_DIR": tmp}):
            first = tray.single_instance_lock()
            self.assertIsNotNone(first)
            self.assertIsNone(tray.single_instance_lock())
            first.close()
            again = tray.single_instance_lock()
            self.assertIsNotNone(again)
            again.close()


class PackagingTests(unittest.TestCase):
    """linux/packaging/nfpm.yaml must match the repository and the paths the app expects."""
    ROOT = Path(__file__).parent

    def setUp(self):
        try:
            import yaml
        except ImportError:
            self.skipTest("PyYAML not installed")
        self.config = yaml.safe_load((self.ROOT / "linux/packaging/nfpm.yaml").read_text())
        self.contents = {(c["dst"], c.get("packager")): c for c in self.config["contents"]}

    # written by linux/build-packages.sh before nfpm runs: the Rust CLI and the Rust core's Python module for the
    # package's architecture, and the build id
    BUILT = ("rust/target/package/squire", "rust/target/package/squire_rust.abi3.so", "rust/target/package/BUILD")

    def test_every_source_exists(self):
        for c in self.config["contents"]:
            if c["src"] in self.BUILT:
                continue
            with self.subTest(src=c["src"]):
                self.assertTrue((self.ROOT / c["src"]).is_file())
        for script in self.config["scripts"].values():
            self.assertTrue((self.ROOT / script).is_file())

    def test_tray_finds_its_icon_next_to_the_installed_script(self):
        dsts = {dst for dst, _ in self.contents}
        script = "/usr/share/squire-gear/squire_tray.py"
        self.assertIn(script, dsts)
        self.assertIn(f"{Path(script).parent}/icons/{tray.ICON}.svg", dsts)

    def test_launchers_point_to_installed_files(self):
        dsts = {dst for dst, _ in self.contents}
        for launcher in ("squire-tray", "squire-settings"):
            text = (self.ROOT / "linux/packaging" / launcher).read_text()
            target = text.split("/usr/bin/python3 ")[1].split()[0]
            self.assertIn(target, dsts)
            self.assertIn(f"/usr/bin/{launcher}", dsts)
            self.assertEqual(self.contents[(f"/usr/bin/{launcher}", None)]["file_info"]["mode"], 0o755)

    def test_squire_is_the_rust_cli_and_squire_py_stays(self):
        """/usr/bin/squire is the binary build-packages.sh copies; the tray and window import squire.py."""
        cli, module, build_id = self.BUILT
        self.assertEqual(self.contents[("/usr/bin/squire", None)]["src"], cli)
        self.assertEqual(self.contents[("/usr/bin/squire", None)]["file_info"]["mode"], 0o755)
        self.assertIn("/usr/share/squire-gear/squire.py", {dst for dst, _ in self.contents})
        self.assertEqual(self.config["arch"], "${ARCH}")
        # the Rust core of tray and window: next to squirelib, where squirelib/rust.py imports it from
        self.assertEqual(self.contents[("/usr/share/squire-gear/squire_rust.abi3.so", None)]["src"], module)
        # next to squire.py, where squirelib/build.py reads it
        self.assertEqual(self.contents[("/usr/share/squire-gear/BUILD", None)]["src"], build_id)
        script = (self.ROOT / "linux/build-packages.sh").read_text()
        for built in self.BUILT:
            self.assertIn(built, script)

    def test_udev_rule_is_the_same_file_as_install_sh_uses(self):
        self.assertEqual(self.contents[("/usr/lib/udev/rules.d/70-squire-gear.rules", None)]["src"],
                         "linux/70-squire-gear.rules")

    def test_metainfo_is_installed_and_its_newest_release_is_the_version(self):
        import xml.etree.ElementTree as ET
        src = "linux/packaging/io.github.phifogg.Squire.metainfo.xml"
        self.assertEqual(self.contents[("/usr/share/metainfo/io.github.phifogg.Squire.metainfo.xml", None)]["src"], src)
        self.assertIn(src.removeprefix("linux/"), (self.ROOT / "linux/install.sh").read_text())
        root = ET.parse(self.ROOT / src).getroot()
        self.assertEqual(root.findtext("project_license"), "MIT")
        self.assertEqual(root.findtext("pkgname"), self.config["name"])     # App Center links the package by it
        self.assertEqual(root.find("launchable").text, "squire-gear.desktop")
        version = re.search(r'^__version__ = "(.+)"', (self.ROOT / "squire.py").read_text(), re.M).group(1)
        self.assertEqual(root.find("releases/release").get("version"), version)

    def test_package_description_is_the_metainfo_text(self):
        """App Center shows the .deb's description before install: the same text as the metainfo."""
        import xml.etree.ElementTree as ET
        root = ET.parse(self.ROOT / "linux/packaging/io.github.phifogg.Squire.metainfo.xml").getroot()
        words = lambda text: " ".join(text.split())
        summary, *rest = self.config["description"].strip().split("\n")
        self.assertEqual(summary, root.findtext("summary"))
        paragraphs = [words(p) for p in "\n".join(rest).split("\n\n")]
        self.assertEqual(paragraphs, [words(p.text) for p in root.find("description").findall("p")])

    def test_deb_and_rpm_both_have_dependencies(self):
        for packager in ("deb", "rpm"):
            depends = " ".join(self.config["overrides"][packager]["depends"])
            self.assertIn("appindicator", depends)


class PanelModeTests(unittest.TestCase):
    def test_percentages_shown_with_guide(self):
        label, guide = tray.panel_label_and_guide({}, True)
        self.assertEqual(label, tray.panel_text({}))
        self.assertEqual(guide, tray.PANEL_GUIDE)

    def test_icon_only_has_no_label(self):
        self.assertEqual(tray.panel_label_and_guide({}, False), ("", ""))


class AboutTests(unittest.TestCase):
    def test_about_info(self):
        info = tray.about_info()
        self.assertEqual(info["version"], tray.build.full_version())   # 0.7.0, or 0.7.0+<build id>
        self.assertTrue(info["version"].startswith(tray.squire.__version__))
        self.assertEqual(info["license"], "MIT")
        self.assertEqual(info["website"], "https://github.com/phifogg/squire-gear")
        self.assertIn("G-Helper", info["credits"])
        self.assertIn("Not affiliated", info["credits"])

if __name__ == "__main__":
    unittest.main()
