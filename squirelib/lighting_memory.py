"""The keyboard lighting Squire last saved per profile (state_dir()/keyboard-lighting.json): the Falchion reports only
its effect, never colour or brightness, so this is the only way to show them."""
import json
import sys
from pathlib import Path
from typing import Optional

from .core import CAPABILITIES, KEYBOARD
from .session import WriteResult
from .state import state_dir

_kbl = CAPABILITIES[KEYBOARD.id]["kb_lighting"]


def keyboard_light_file() -> Path:
    return state_dir() / "keyboard-lighting.json"


def remembered_keyboard_light(profile: Optional[int], effect: Optional[str], path: Optional[Path] = None) -> Optional[dict]:
    """The lighting Squire last saved to this profile, if the keyboard still runs that effect. The keyboard cannot
    report its colour or brightness, so this is the only way to show them; if the effect differs (changed on the
    keyboard or in Armoury Crate) the remembered values are stale and None is returned."""
    if profile is None or effect is None:
        return None
    try:
        data = _keyboard_light_data(path or keyboard_light_file())
        value = _kbl.value_from(data["profiles"][str(profile)])      # still valid
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return None
    return value if _kbl.effect_read(value["effect"]) == effect else None


KEYBOARD_LIGHT_FILE_VERSION = 2


def _keyboard_light_data(path: Path) -> dict:
    """The remembered lighting, migrated: before version 2 Squire sent reactive only at 0f and called it "fast";
    AC calls 0f "normal" (capture_4). The old direction names are mapped by keyboard_direction."""
    data = json.loads(path.read_text())
    profiles = data["profiles"]
    if data.get("version", 1) < 2:
        for stored in profiles.values():
            if isinstance(stored, dict) and stored.get("effect") == "reactive" and stored.get("speed") == "fast":
                stored["speed"] = "normal"
    return data


def remember_keyboard_light(profile: int, value: dict, path: Optional[Path] = None) -> None:
    path = path or keyboard_light_file()
    try:
        data = _keyboard_light_data(path)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        data = {"profiles": {}}
    data["version"] = KEYBOARD_LIGHT_FILE_VERSION
    data["profiles"][str(profile)] = value
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(data, indent=2) + "\n")
    except OSError as error:
        print(f"squire: could not remember the keyboard lighting: {error}", file=sys.stderr)


def keyboard_light_written(result: WriteResult, value: dict) -> WriteResult:
    """After a lighting write: once saved, remember the values for the profile read back (the keyboard cannot
    report them), and say that only the effect was read back."""
    if result.status == "ok" and result.saved and (result.after or {}).get("profile"):
        remember_keyboard_light(result.after["profile"], value)
    if result.status == "ok" and not result.message:
        result.message = "effect read back; colour and brightness cannot be read from the keyboard"
    return result
