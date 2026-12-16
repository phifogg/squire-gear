"""Golden snapshots (tests/golden/, written by tools/export_golden.py): the reference answers the Rust core must give.

These tests keep the files equal to what the Python core answers today, so they cannot drift from it. When one
fails after a deliberate change: python3 tools/export_golden.py, review the diff, commit it with the change."""
import importlib.util
import json
import os as _os
import tempfile as _tempfile
import unittest
from pathlib import Path

_os.environ["SQUIRE_STATE_DIR"] = _tempfile.mkdtemp(prefix="squire-test-state-")
_os.environ["SQUIRE_CORE"] = "python"   # these tests check the Python core; test_rust_core.py the Rust one

ROOT = Path(__file__).resolve().parent
GOLDEN = ROOT / "tests" / "golden"
_spec = importlib.util.spec_from_file_location("export_golden", ROOT / "tools" / "export_golden.py")
export_golden = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(export_golden)

from squirelib import core  # noqa: E402


def load(name: str):
    return json.loads((GOLDEN / name).read_text())


def refusals(node) -> list:
    if isinstance(node, dict):
        own = [node["refused"]] if isinstance(node.get("refused"), str) else []
        return own + [r for k, v in node.items() if k != "refused" for r in refusals(v)]
    if isinstance(node, list):
        return [r for v in node for r in refusals(v)]
    return []


class GoldenTests(unittest.TestCase):
    def test_files_equal_what_the_python_core_answers(self):
        for name, text in export_golden.snapshots().items():
            with self.subTest(name):
                path = GOLDEN / name
                self.assertTrue(path.exists(), f"{name} missing: run tools/export_golden.py")
                self.assertTrue(path.read_text() == text,
                                f"{name} differs from the Python core: run tools/export_golden.py, review the diff")

    def test_no_extra_files(self):
        # cli.json is the Rust CLI's reference since phase 8 (squire-cli's test), no longer exported from Python
        self.assertEqual(sorted(p.name for p in GOLDEN.iterdir()), sorted([*export_golden.snapshots(), "cli.json"]))

    def test_refusals_are_squires_own_messages(self):
        """A message from Python's own parsing (int(), bytes.fromhex()) could not be repeated by another language."""
        for name in ("builders.json", "changes.json", "framing.json"):
            for message in refusals(load(name)):
                for python_text in ("invalid literal", "fromhex", "non-hexadecimal", "base 16", "object"):
                    self.assertNotIn(python_text, message, name)

    def test_every_grid_has_accepted_and_refused_inputs(self):
        """A grid that only refuses (or only accepts) would not show where the limits are."""
        for model, caps in load("builders.json").items():
            for cap, methods in caps.items():
                for method, rows in methods.items():
                    if not isinstance(rows, list):
                        continue
                    with self.subTest(f"{model} {cap}.{method}"):
                        self.assertTrue(any("packets" in r or "keys" in r for r in rows))
                        # a bool has no value outside the limits; per-key packets() takes keys_value()'s checked keys
                        if method not in ("snapping_command", "packets"):
                            self.assertTrue(any("refused" in r for r in rows))

    def test_allowlist_covers_every_confirmed_command(self):
        rows = {r["command"]: r for r in load("allowlist.json")["commands"]}
        for model in core.DEVICES.devices:
            for command in model.reads().values():
                self.assertIn(model.id, rows[command.hex(" ")]["read"])
            for prefix in model.confirmed_write_prefixes():
                self.assertTrue(any(model.id in r["write"] and bytes.fromhex(c).startswith(prefix)
                                    for c, r in rows.items()), f"{model.id}: no allowed write for {prefix.hex(' ')}")

    def test_commands_never_sent_are_refused_in_the_snapshot(self):
        rows = {r["command"]: r for r in load("allowlist.json")["commands"]}
        for command in ("50 02", "51 31 05 00 01", "51 36 00 00 01"):
            self.assertEqual((rows[command]["read"], rows[command]["write"]), ([], []), command)

    def test_cli_runs_read_both_devices(self):
        runs = {" ".join(r["argv"]): r for r in load("cli.json")["runs"]}
        self.assertEqual([b["status"] for b in runs["--json"]["json"]], ["ok"] * len(core.DEVICES.devices))
        self.assertEqual(runs["--settings --json"]["json"]["status"], "ok")
        self.assertEqual(runs["--keyboard-settings --json"]["json"]["status"], "ok")


if __name__ == "__main__":
    unittest.main()
