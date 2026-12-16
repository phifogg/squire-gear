"""The Rust core: the Python module squire_rust (rust/crates/squire-py), next to squirelib. Every device read, write,
model, option and rule comes from it; squirelib only turns its JSON into the dataclasses the tray and window use.

The module must be the one built from this version (rust/scripts/build-linux-py.sh; the Linux packages ship it,
linux/install.sh builds it): a stale or missing build is an ImportError naming the fix, never an older answer."""
import json
from dataclasses import asdict
from typing import Optional

from .results import Battery, WriteResult
from .settings import KeyboardSettings, MouseSettings

_module = None
BUILD_HINT = "build it with rust/scripts/build-linux-py.sh"


def _squire_version() -> Optional[str]:
    try:
        from squire import __version__   # squire.py, next to squirelib (the version every part shares)
    except ImportError:
        return None
    return __version__


def module():
    """squire_rust of this version; ImportError if it is missing or built from another version."""
    global _module
    if _module is not None:
        return _module
    try:
        import squire_rust
    except ImportError as error:
        raise ImportError(f"squire_rust not found ({error}): {BUILD_HINT}") from error
    wanted = _squire_version()
    if wanted is not None and squire_rust.version() != wanted:
        raise ImportError(f"squire_rust {squire_rust.version()} does not match Squire {wanted}: {BUILD_HINT}")
    _module = squire_rust
    return _module


def _call(debug: bool, function, *args):
    rust = module()
    rust.set_debug(bool(debug))
    return getattr(rust, function)(*args)


# --- devices ------------------------------------------------------------------------------------------------------

def devices() -> list[dict]:
    """The device models in devices.json's order: {id, name, kind, capabilities, firmware_source}."""
    return json.loads(module().devices())


def read_all(debug: bool = False) -> list[Battery]:
    """Every battery: HID first, BlueZ for a device without a HID value."""
    return [Battery(**b) for b in json.loads(_call(debug, "read_all"))]


def settings_of(kind: str, data: dict):
    """A settings dataclass from the core's JSON (same fields)."""
    return (MouseSettings if kind == "mouse" else KeyboardSettings)(**data)


def read_settings(device: str, kind: str, debug: bool = False):
    """One device's MouseSettings / KeyboardSettings (active profile only; never switches profiles)."""
    return settings_of(kind, json.loads(_call(debug, "read_settings", device)))


def write(device: str, edit: dict, save: bool, debug: bool = False) -> WriteResult:
    """One edit through the core's write_verified: awake check, read, write, read back, save only on a match. The
    settings read back are not used here: the pages take over what they wrote from WriteResult."""
    data = json.loads(_call(debug, "write", device, json.dumps(edit), bool(save)))
    data.pop("settings", None)
    return WriteResult(**data)


def planned(device: str, edit: dict, settings=None) -> Optional[list[bytes]]:
    """The packets an edit sends when the device holds `settings` (a settings dataclass): Show bytes. Without
    settings None for an edit built on a read (surface, lift-off, DPI stages). ValueError when the core refuses
    the edit or its values."""
    hexes = module().planned(device, json.dumps(edit), None if settings is None else json.dumps(asdict(settings)))
    return None if hexes is None else [bytes.fromhex(h) for h in hexes]


# --- what the windows take besides reads and writes ---------------------------------------------------------------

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


def gradient_stops(device: str, gradient: Optional[str]) -> list[tuple[int, str]]:
    """((position %, "rrggbb"), ...) of a preset or a custom "POS:RRGGBB,..." gradient; ValueError otherwise."""
    return [tuple(stop) for stop in json.loads(module().gradient_stops(device, gradient))]


def _presets(text: str) -> dict:
    return {name: {int(k): c for k, c in keys.items()} for name, keys in json.loads(text)}


def key_presets(device: str, iso=None) -> dict:
    """{name: {key id: "#rrggbb"}}: the saved presets, then the built-in ones."""
    return _presets(module().key_presets(device, iso))


def builtin_key_presets(device: str, iso=None) -> dict:
    """{name: {key id: "#rrggbb"}}: the built-in presets for the layout (ISO unless iso is False)."""
    return _presets(module().builtin_key_presets(device, iso))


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


def low_battery(results: list[Battery]) -> list[tuple[str, str, str]]:
    """The low-battery rule on one poll: (device, title, body) of each notice due now; notified.json is updated."""
    return [tuple(n) for n in module().low_battery(json.dumps([asdict(b) for b in results]))]


def send_notification(title: str, body: str) -> None:
    module().send_notification(title, body)


def firmware_run() -> tuple[list[dict], list[tuple[str, str, str]]]:
    """One firmware check, recorded in firmware.json: (checks, (device, title, body) of the updates to notify now).
    A failed request is an OSError, after the attempt was recorded."""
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
