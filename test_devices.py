"""Packaging checks: the installers and the Linux packages carry every file the tray and window need, and the Swift
core's copy of devices.json equals the root file. devices.json itself is checked by the Rust core
(rust/crates/squire-core/tests/registry.rs), the shim's behaviour by test_rust_core.py and the UI tests."""
import unittest
from pathlib import Path

ROOT = Path(__file__).parent


class PackagingTests(unittest.TestCase):
    """The tray and window need squirelib/ (the shim) next to the Rust core's module; the device models are built
    into the module (squire-core bundles devices.json), so no package carries devices.json."""

    def test_linux_installer_copies_squirelib(self):
        text = (ROOT / "linux/install.sh").read_text()
        self.assertIn("find squirelib -name '*.py'", text)
        self.assertNotIn('install -m 0644 "$REPO/devices.json"', text)

    def test_linux_installer_builds_the_rust_cli_and_needs_cargo(self):
        # phase 8: no Python CLI; without cargo it stops before copying anything and points to the packages
        text = (ROOT / "linux/install.sh").read_text()
        self.assertIn('install -m 0755 "$REPO/rust/target/release/squire" "$BIN_DIR/squire"', text)
        self.assertIn("rust/scripts/build-linux-py.sh", text)
        self.assertNotIn('python3 "$APP_DIR/squire.py"', text)
        self.assertLess(text.index("if ! command -v cargo"), text.index('mkdir -p "$APP_DIR"'))

    def test_swiftbar_plugin_runs_the_rust_cli(self):
        # macOS install.sh: no Python copy; the plugin runs the app's CLI or one built from the checkout
        text = (ROOT / "install.sh").read_text()
        self.assertIn('exec "\\$CLI" --swiftbar --notify', text)
        self.assertIn("Contents/Helpers/squire", text)
        self.assertIn("rust/scripts/build-macos-cli.sh", text)
        self.assertNotIn("venv/bin/python", text)

    def test_nfpm_has_every_squirelib_file(self):
        text = (ROOT / "linux/packaging/nfpm.yaml").read_text()
        self.assertNotIn("devices.json", text)
        for path in sorted((ROOT / "squirelib").rglob("*.py")):
            name = path.relative_to(ROOT / "squirelib").as_posix()
            with self.subTest(file=name):
                self.assertIn(f"src: squirelib/{name}", text)
                self.assertIn(f"dst: /usr/share/squire-gear/squirelib/{name}", text)

    def test_installers_copy_the_settings_window_package(self):
        # squire_settings.py imports settings/ (window, pages, editors, drawings) from the folder it lives in
        self.assertIn("find settings -name '*.py'", (ROOT / "linux/install.sh").read_text())
        text = (ROOT / "linux/packaging/nfpm.yaml").read_text()
        for path in sorted((ROOT / "linux/settings").rglob("*.py")):
            name = path.relative_to(ROOT / "linux").as_posix()
            with self.subTest(file=name):
                self.assertIn(f"src: linux/{name}", text)
                self.assertIn(f"dst: /usr/share/squire-gear/{name}", text)

    def test_swift_bundle_copy_equals_the_root_file(self):
        # SquireCore loads macos/Sources/SquireCore/Resources/devices.json at runtime (SwiftPM cannot reach the root
        # file); after an edit of devices.json, copy it there too.
        copy_ = ROOT / "macos/Sources/SquireCore/Resources/devices.json"
        self.assertEqual(copy_.read_bytes(), (ROOT / "devices.json").read_bytes(),
                         "cp devices.json macos/Sources/SquireCore/Resources/devices.json")


if __name__ == "__main__":
    unittest.main()
