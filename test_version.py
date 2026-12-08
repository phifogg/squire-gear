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


if __name__ == "__main__":
    unittest.main()
