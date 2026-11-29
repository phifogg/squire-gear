"""Per-key setups ("key presets") kept by Squire in state_dir()/keyboard-keys.json: the keyboard cannot store per-key
colours (50 55 tested). Built-in presets are generated per layout (ISO / ANSI) from the key ids."""
import json
from pathlib import Path
from typing import Optional

from . import capabilities
from .core import CAPABILITIES, KEYBOARD
from .state import state_dir

_per_key = CAPABILITIES[KEYBOARD.id]["per_key"]


# --- Per-key setups ("key presets"), kept by Squire: the keyboard cannot store per-key colours (50 55 tested) ---
KEY_PRESETS_VERSION = 1


# Built-in key presets: common per-key looks, generated per layout (ISO / ANSI) from the key ids, read-only.
# Key ids (KEYBOARD_KEY_IDS): column = id // 8 (0..14, left to right), row = id % 8 (1..5, top to bottom).
KEY_GROUPS = {
    "wasd": (0x12, 0x0B, 0x13, 0x1B),                          # W A S D
    "arrows": (0x6C, 0x65, 0x6D, 0x75),                        # up, left, down, right
    "nav": (0x71, 0x72, 0x73, 0x74),                           # Ins, Del, PgUp, PgDn
    "home": (0x23, 0x3B),                                      # F and J
    "game_mods": (0x35, 0x04, 0x05),                           # Space, left Shift, left Ctrl
    # Esc, Tab, Caps, Shift, Ctrl, Win, Alt, Space, Alt, Fn, Ctrl, Backspace, Enter, ANSI backslash, right Shift
    "modifiers": (0x01, 0x02, 0x03, 0x04, 0x05, 0x0D, 0x15, 0x35, 0x4D, 0x55, 0x5D, 0x69, 0x6B, 0x6A, 0x64),
}


def _hue(h: float) -> str:
    import colorsys
    r, g, b = colorsys.hsv_to_rgb(h % 1.0, 1.0, 1.0)
    return "#%02x%02x%02x" % tuple(int(c * 255 + 0.5) for c in (r, g, b))   # halves up, like the Swift port


def _blend(a: str, b: str, t: float) -> str:
    ca, cb = bytes.fromhex(a[1:]), bytes.fromhex(b[1:])
    return "#" + bytes(int(x + (y - x) * t + 0.5) for x, y in zip(ca, cb)).hex()   # halves up, like the Swift port


def builtin_key_presets(iso: Optional[bool] = None) -> dict:
    """{name: {key id: "#rrggbb"}} for the keys of this layout. Colours, not brightness: the keyboard has no
    brightness in per-key mode, so dimmed keys are dark colours."""
    ids = _per_key.key_ids(iso)
    on = lambda group, colour, base: {k: (colour if k in KEY_GROUPS[group] else base[k]) for k in ids}  # noqa: E731
    dim = {k: "#202020" for k in ids}
    gaming = on("game_mods", "#ff8000", on("arrows", "#ff0000", on("wasd", "#ff0000", dim)))
    white = {k: "#ffffff" for k in ids}
    modifiers = on("arrows", "#0000ff", on("nav", "#0000ff", on("modifiers", "#0000ff", white)))   # LEDs: strong hues
    return {
        "Fixed rainbow": {k: _hue(k // 8 / 15) for k in ids},       # "fixed": not the rainbow effect
        "Gaming": gaming,
        "Typing": on("home", "#0000ff", {k: "#ff8c00" for k in ids}),
        "Modifiers": modifiers,
        "Ocean": {k: _blend("#0030ff", "#00ffc8", (k % 8 - 1) / 4) for k in ids},
        "Fixed sunset": {k: _blend("#ff7a00", "#8a00ff", k // 8 / 14) for k in ids},
    }


def all_key_presets(iso: Optional[bool] = None, path: Optional[Path] = None) -> dict:
    """The user's presets, then the built-in ones (a built-in name cannot be saved over)."""
    return {**key_presets(path), **builtin_key_presets(iso)}


def key_presets_file() -> Path:
    return state_dir() / "keyboard-keys.json"


def key_presets(path: Optional[Path] = None) -> dict:
    """{name: {key id: "#rrggbb"}}; broken or missing entries are skipped, a broken file reads as empty."""
    try:
        data = json.loads((path or key_presets_file()).read_text())
        stored = data["presets"]
    except (OSError, ValueError, KeyError, TypeError):
        return {}
    presets = {}
    for name, entry in (stored.items() if isinstance(stored, dict) else ()):
        try:
            keys = {int(k, 16): capabilities.rgb(v) for k, v in entry["keys"].items()}
        except (ValueError, KeyError, TypeError, AttributeError):
            continue
        if isinstance(name, str) and name.strip() and all(k in _per_key.keys for k in keys):
            presets[name] = keys
    return presets


def _write_key_presets(presets: dict, path: Optional[Path]) -> None:
    path = path or key_presets_file()
    data = {"version": KEY_PRESETS_VERSION,
            "presets": {name: {"keys": {f"{k:02x}": v for k, v in sorted(keys.items())}}
                        for name, keys in sorted(presets.items(), key=lambda item: item[0].casefold())}}
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, indent=2) + "\n")
    tmp.replace(path)


def save_key_preset(name: str, keys: dict, path: Optional[Path] = None) -> None:
    """Store (or replace) a named per-key setup: {key id: "#rrggbb"}. Only Squire's file changes, never the keyboard."""
    name = name.strip()
    if not name:
        raise ValueError("a preset needs a name")
    if name.casefold() in (n.casefold() for n in builtin_key_presets()):
        raise ValueError(f"{name!r} is a Squire default preset: choose another name")
    keys = {key: capabilities.rgb(color) for key, color in keys.items()}
    if not keys or any(key not in _per_key.keys for key in keys):
        raise ValueError("a preset needs at least one key, all within 01..75")
    presets = key_presets(path)
    presets[name] = keys
    _write_key_presets(presets, path)


def delete_key_preset(name: str, path: Optional[Path] = None) -> bool:
    presets = key_presets(path)
    if presets.pop(name, None) is None:
        return False
    _write_key_presets(presets, path)
    return True


def key_preset_colours(keys: dict, iso: Optional[bool] = None) -> dict:
    """What a preset sends: every key of the layout, keys it does not name black, so the result does not depend on
    what was lit before. {key id: (r, g, b)}."""
    full = {key: "#000000" for key in _per_key.key_ids(iso)}
    full.update(keys)
    return {key: tuple(bytes.fromhex(color[1:])) for key, color in full.items()}


def keyboard_keys_spec(spec: str, iso: Optional[bool] = None, path: Optional[Path] = None) -> dict:
    """--set-kb-keys: "@NAME" is a stored preset (all keys, unnamed ones black), anything else _per_key.keys_value."""
    if spec.startswith("@"):
        presets = all_key_presets(iso, path)
        if spec[1:] not in presets:
            raise ValueError(f"no key preset {spec[1:]!r} (see --kb-presets)")
        return key_preset_colours(presets[spec[1:]], iso)
    return _per_key.keys_value(spec)
