"""The Rust core (docs/rust-core.md phase 7): the Python module squire_rust (rust/crates/squire-py), next to squirelib.

squirelib.core sends the device reads, Apply and the firmware request through it when it is there; the GTK tray and
window, the state files (presets, remembered lighting, notices, firmware state) and the display helpers stay Python.
Values cross as JSON with the dataclasses' field names, an edit as the dict each capability's Change carries.

Which core runs:
- the Rust core when squire_rust imports and was built from this version (rust/scripts/build-linux-py.sh; the Linux
  packages ship it), so a stale build never answers for a newer squirelib;
- the Python core with SQUIRE_CORE=python (the switch for a comparison or a fallback), without the module (a
  from-source install without cargo, macOS) or for a fake device (tests pass `hid`).
"""
import json
from dataclasses import asdict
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


# --- what the windows take besides reads and writes (docs/rust-core.md phase 8, step 2) --------------------------
# Plain conversions: JSON in and out, the core's choices and rules. Step 3 makes squirelib use them instead of its
# own capability modules, presets, lighting memory, notices and firmware state.

def options(device: str) -> dict:
    """The choices the window offers for each capability of `device` (squire_core::options)."""
    return json.loads(module().options(device))


def parse_settings(device: str, kind: str, connection: str, replies: list) -> object:
    """Settings filled from (read name, payload bytes from the echoed command on) pairs, without a device: --demo."""
    data = module().parse_settings(device, connection, json.dumps([[name, p.hex(" ")] for name, p in replies]))
    return settings_of(kind, json.loads(data))


def packet(device: str, connection: str, command: bytes) -> bytes:
    """`command` framed for the device's route over `connection`, through the allowlist gate: Show bytes."""
    return bytes.fromhex(module().packet(device, connection, command.hex(" ")))


def lighting_value(device: str, value: dict) -> dict:
    """A lighting value checked and normalised as it would be written; ValueError if it would be refused."""
    return json.loads(module().lighting_value(device, json.dumps(value)))


def key_presets(device: str, iso=None) -> dict:
    """{name: {key id: "#rrggbb"}}: the saved presets, then the built-in ones."""
    return {name: {int(k): c for k, c in keys.items()} for name, keys in json.loads(module().key_presets(device, iso))}


def save_key_preset(device: str, name: str, keys: dict) -> None:
    """Save {key id: "#rrggbb"} as preset `name`; ValueError for an empty or a built-in name."""
    module().save_key_preset(device, name, json.dumps({str(k): c for k, c in keys.items()}))


def delete_key_preset(device: str, name: str) -> bool:
    return module().delete_key_preset(device, name)


def remembered_lighting(device: str, profile, effect):
    """What Squire last saved to `profile`, if the keyboard still runs `effect`; None otherwise."""
    return json.loads(module().remembered_lighting(device, profile, effect))


def remember_lighting(device: str, profile: int, value: dict) -> None:
    module().remember_lighting(device, int(profile), json.dumps(value))


def notify_low_battery(results: list[Battery]) -> list[str]:
    """The low-battery rule on one poll: notifies (notify-send) and returns the devices notified."""
    return module().notify_low_battery(json.dumps([asdict(b) for b in results]))


def send_notification(title: str, body: str) -> None:
    module().send_notification(title, body)


def firmware_run() -> tuple[list[dict], list[tuple[str, str]]]:
    """One firmware check, recorded in firmware.json: (checks, (title, body) of the updates to notify now). A failed
    request is an OSError, after the attempt was recorded."""
    try:
        data = json.loads(module().firmware_run())
    except RuntimeError as error:
        raise OSError(str(error)) from error
    return data["checks"], [tuple(n) for n in data["notices"]]


def firmware_state() -> dict:
    return json.loads(module().firmware_state())


def set_firmware_daily(enabled: bool) -> None:
    module().set_firmware_daily(bool(enabled))


def firmware_due(now: float) -> bool:
    return module().firmware_due(float(now))


def firmware_status(check: dict) -> tuple[str, str]:
    """(ok | newer | update | unknown, short text) of one check."""
    return tuple(module().firmware_status(json.dumps(check)))
