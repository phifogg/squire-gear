"""The Rust core (docs/rust-core.md phase 7): the Python module squire_rust (rust/crates/squire-py), next to squirelib.

squirelib.core sends the device reads, Apply and the firmware request through it when it is there; the GTK tray and
window, the state files (presets, remembered lighting, notices, firmware state) and the display helpers stay Python.
Values cross as JSON with the dataclasses' field names, an edit as the dict each capability's Change carries.

Which core runs:
- the Rust core when squire_rust imports and was built from this version (rust/scripts/build-linux-py.sh; the Linux
  packages ship it), so a stale build never answers for a newer squirelib;
- the Python core with SQUIRE_CORE=python (the switch for a comparison or a fallback), without the module (a
  from-source install without cargo, macOS's SwiftBar venv) or for a fake device (tests pass `hid`).
"""
import json
import os
from typing import Optional

from .session import Battery, WriteResult
from .settings import KeyboardSettings, MouseSettings

_module = None
_checked = False
why_not = ""   # why the Rust core is not used ("" when it is): --debug and the About text can show it


def _squire_version() -> Optional[str]:
    try:
        from squire import __version__   # squire.py, next to squirelib (the version every part shares)
    except ImportError:
        return None
    return __version__


def module():
    """squire_rust, or None when the Python core is to answer (reason in why_not)."""
    global _module, _checked, why_not
    if _checked:
        return _module
    _checked = True
    if os.environ.get("SQUIRE_CORE", "").strip().lower() == "python":
        why_not = "SQUIRE_CORE=python"
        return None
    try:
        import squire_rust
    except ImportError as error:
        why_not = f"squire_rust not found ({error})"
        return None
    wanted = _squire_version()
    if wanted is not None and squire_rust.version() != wanted:
        why_not = f"squire_rust {squire_rust.version()} does not match Squire {wanted}: rebuild it"
        return None
    _module = squire_rust
    return _module


def name() -> str:
    """The core that answers: "rust" or "python"."""
    return "rust" if module() else "python"


def _call(debug: bool, function, *args):
    rust = module()
    rust.set_debug(bool(debug))
    return getattr(rust, function)(*args)


def read_all(debug: bool = False) -> list[Battery]:
    """Every battery: HID first, BlueZ for a device without a HID value (squirelib.core.read_all)."""
    return [Battery(**b) for b in json.loads(_call(debug, "read_all"))]


def settings_of(kind: str, data: dict):
    """A settings dataclass from the core's JSON (same fields)."""
    return (MouseSettings if kind == "mouse" else KeyboardSettings)(**data)


def read_settings(device: str, kind: str, debug: bool = False):
    """One device's MouseSettings / KeyboardSettings (squirelib.core.read_*_settings)."""
    return settings_of(kind, json.loads(_call(debug, "read_settings", device)))


def write(device: str, edit: dict, save: bool, debug: bool = False) -> WriteResult:
    """write_verified for one edit (squirelib.core.apply_change). The settings read back are not used here: the
    pages take over what they wrote from WriteResult, as with the Python core."""
    data = json.loads(_call(debug, "write", device, json.dumps(edit), bool(save)))
    data.pop("settings", None)
    return WriteResult(**data)


def commands(device: str, edit: dict, before=None) -> list[bytes]:
    """The packets an edit sends, without a device (tests compare them with the Python builders)."""
    rust = module()
    hexes = rust.commands(device, json.dumps(edit), None if before is None else json.dumps(before))
    return [bytes.fromhex(h) for h in hexes]


def fetch_gearlink(pids: list[int]):
    """Gear Link's answer (parsed JSON) for these cable pids (squirelib.firmware.fetch_gearlink). A failed request
    is an OSError, as urllib's are: firmware.run records the attempt for those."""
    try:
        return json.loads(module().fetch_gearlink(pids))
    except RuntimeError as error:
        raise OSError(str(error)) from error
