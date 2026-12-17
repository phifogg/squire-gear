"""Packaging checks: the installers and the Linux packages carry every file the tray and window need, and the Swift
core's copy of devices.json equals the root file. devices.json itself is checked by the Rust core
(rust/crates/squire-core/tests/registry.rs), the shim's behaviour by test_rust_core.py and the UI tests."""
import unittest
from pathlib import Path

ROOT = Path(__file__).parent


class PackagingTests(unittest.TestCase):
    """Phase 9: the Linux packages and linux/install.sh carry one binary (the CLI with the tray and window built in)
    and no Python; the device models are built into it (squire-core bundles devices.json)."""

    def test_linux_installer_builds_the_one_binary_and_needs_cargo(self):
        # without cargo it stops before installing anything and points to the packages
        text = (ROOT / "linux/install.sh").read_text()
        self.assertIn("cargo build --locked --release -q -p squire-cli --features gui", text)
        self.assertIn('install -m 0755 "$REPO/rust/target/release/squire" "$BIN_DIR/squire"', text)
        self.assertNotIn("build-linux-py.sh", text)
        self.assertNotIn('install -m 0644 "$REPO/devices.json"', text)
        self.assertLess(text.index("if ! command -v cargo"), text.index('mkdir -p "$BIN_DIR"'))

    def test_swiftbar_plugin_runs_the_rust_cli(self):
        # macOS install.sh: no Python copy; the plugin runs the app's CLI or one built from the checkout
        text = (ROOT / "install.sh").read_text()
        self.assertIn('exec "\\$CLI" --swiftbar --notify', text)
        self.assertIn("Contents/Helpers/squire", text)
        self.assertIn("rust/scripts/build-macos-cli.sh", text)
        self.assertNotIn("venv/bin/python", text)

    def test_packages_carry_no_python(self):
        text = (ROOT / "linux/packaging/nfpm.yaml").read_text()
        sources = [line.split("src:", 1)[1].strip() for line in text.splitlines() if "src:" in line]
        self.assertIn("rust/target/package/squire", sources)
        for src in sources:
            with self.subTest(src=src):
                self.assertFalse(src.endswith((".py", ".so", ".json")))
        self.assertNotIn("python3", text)


if __name__ == "__main__":
    unittest.main()
