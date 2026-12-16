"""One product version everywhere: squire.py, the Mac app, the Rust workspace and the Linux metainfo.

release.yml checks the same before it builds; tools/bump-version.sh changes every place at once.
"""
import pathlib
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent


def _one(pattern, path):
    found = re.findall(pattern, (ROOT / path).read_text(), re.M)
    assert len(found) == 1, f"{path}: expected one match of {pattern!r}, found {found}"
    return found[0]


def versions():
    """Every place that states the product version, by file."""
    lock = (ROOT / "rust/Cargo.lock").read_text()
    return {
        "squire.py": _one(r'^__version__ = "(.+)"$', "squire.py"),
        "macos/project.yml": _one(r'^    MARKETING_VERSION: "(.+)"$', "macos/project.yml"),
        "rust/Cargo.toml": _one(r'^\[workspace\.package\]\nversion = "(.+)"$', "rust/Cargo.toml"),
        "rust/Cargo.lock": re.search(r'^name = "squire-core"\nversion = "(.+)"$', lock, re.M).group(1),
        "linux/packaging/io.github.phifogg.Squire.metainfo.xml": ET.parse(
            ROOT / "linux/packaging/io.github.phifogg.Squire.metainfo.xml").getroot().find("releases/release")
            .get("version"),
    }


class VersionTests(unittest.TestCase):
    def test_every_place_has_the_same_version(self):
        found = versions()
        self.assertEqual(len(set(found.values())), 1, found)

    def test_version_is_semver(self):
        """X.Y.Z or a pre-release X.Y.Z-alpha / -beta.2: tags are v<version>, Cargo and nfpm need semver."""
        self.assertRegex(versions()["squire.py"], r"^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$")

    def test_pre_release_is_a_development_release_in_the_metainfo(self):
        """App Center must not offer an alpha as a stable release."""
        release = ET.parse(ROOT / "linux/packaging/io.github.phifogg.Squire.metainfo.xml").getroot().find(
            "releases/release")
        self.assertEqual(release.get("type", "stable"), "development" if "-" in release.get("version") else "stable")

    def test_every_crate_inherits_the_workspace_version(self):
        members = re.search(r"^members = \[(.*)\]$", (ROOT / "rust/Cargo.toml").read_text(), re.M).group(1)
        for member in re.findall(r'"([^"]+)"', members):
            text = (ROOT / "rust" / member / "Cargo.toml").read_text()
            self.assertIn("version.workspace = true", text, member)
            self.assertNotRegex(text, r'(?m)^version = ', member)

    def test_toolchain_is_the_msrv(self):
        """CI builds with rust-toolchain.toml; rust-version must name that same release, and every crate uses it."""
        channel = _one(r'^channel = "(\d+\.\d+)\.\d+"$', "rust/rust-toolchain.toml")
        self.assertEqual(_one(r'^rust-version = "(.+)"$', "rust/Cargo.toml"), channel)
        members = re.search(r"^members = \[(.*)\]$", (ROOT / "rust/Cargo.toml").read_text(), re.M).group(1)
        for member in re.findall(r'"([^"]+)"', members):
            self.assertIn("rust-version.workspace = true", (ROOT / "rust" / member / "Cargo.toml").read_text(), member)



BUILD_ID = r"^[0-9A-Za-z-]+\.\d{8}\.[0-9a-f]{7}(\.dirty)?$"   # <branch>.<YYYYMMDD>.<sha7>[.dirty]


class BuildIdTests(unittest.TestCase):
    """Every build that is not a release says which build it is: 0.7.0+<build id> (owner, 2026-12-16)."""

    def setUp(self):
        from squirelib import build
        self.build = build
        build.build_id.cache_clear()
        self.addCleanup(build.build_id.cache_clear)

    def at(self, root):
        from unittest import mock
        return mock.patch.object(self.build, "ROOT", pathlib.Path(root))

    def test_the_build_file_wins_and_empty_is_a_release(self):
        import tempfile
        from squire import __version__
        with tempfile.TemporaryDirectory() as tmp, self.at(tmp):
            (pathlib.Path(tmp) / "BUILD").write_text("main.20261216.d377f95\n")
            self.assertEqual(self.build.full_version(), f"{__version__}+main.20261216.d377f95")
            self.build.build_id.cache_clear()
            (pathlib.Path(tmp) / "BUILD").write_text("\n")
            self.assertEqual(self.build.full_version(), __version__)

    def test_no_build_file_and_no_checkout_is_the_version(self):
        import tempfile
        from squire import __version__
        with tempfile.TemporaryDirectory() as tmp, self.at(tmp):
            self.assertEqual(self.build.full_version(), __version__)

    def test_a_checkout_computes_its_id(self):
        """Here: this checkout, unless it is a clean one at its release tag (then no id)."""
        import subprocess
        got = subprocess.run(["sh", str(ROOT / "tools/build-id.sh")], capture_output=True, text=True, check=True)
        if got.stdout.strip():
            self.assertRegex(got.stdout.strip(), BUILD_ID)
            self.assertEqual(self.build.build_id(), got.stdout.strip())

    def test_every_build_sets_it(self):
        """The packages (version, CLI, BUILD file), both installers (Linux: BUILD file + the CLI build, macOS: the CLI build) and the
        release workflow's CLI."""
        packages = (ROOT / "linux/build-packages.sh").read_text()
        for needle in ("tools/build-id.sh", 'SQUIRE_BUILD="$BUILD_ID"', "rust/target/package/BUILD",
                       'VERSION="$VERSION+$BUILD_ID"'):
            self.assertIn(needle, packages)
        linux = (ROOT / "linux/install.sh").read_text()   # BUILD for tray + window, the same id for the CLI
        for needle in ('BUILD_ID="$("$REPO/tools/build-id.sh")"', 'echo "$BUILD_ID" > "$APP_DIR/BUILD"',
                       'SQUIRE_BUILD="$BUILD_ID" cargo build'):
            self.assertIn(needle, linux)
        self.assertIn('SQUIRE_BUILD="$("$HERE/tools/build-id.sh")" "$HERE/rust/scripts/build-macos-cli.sh"',
                      (ROOT / "install.sh").read_text())   # the Mac's SwiftBar CLI, built from a checkout
        self.assertIn("SQUIRE_BUILD: ${{ needs.version.outputs.suffix }}",
                      (ROOT / ".github/workflows/release.yml").read_text())
        self.assertIn('env::var("SQUIRE_BUILD")', (ROOT / "rust/crates/squire-cli/build.rs").read_text())
        self.assertIn('version = env!("SQUIRE_VERSION")', (ROOT / "rust/crates/squire-cli/src/main.rs").read_text())


if __name__ == "__main__":
    unittest.main()
