"""The keyboard lighting Squire last saved per profile (state_dir()/keyboard-lighting.json, kept by the Rust core):
the Falchion reports only its effect, never colour or brightness, so this is the only way to show them."""
from typing import Optional

from . import rust
from .results import WriteResult


def remembered_keyboard_light(device: str, profile: Optional[int], effect: Optional[str]) -> Optional[dict]:
    """The lighting Squire last saved to this profile, if the keyboard still runs that effect; None otherwise (the
    remembered values are stale once the effect changed on the keyboard or in Armoury Crate)."""
    if profile is None or effect is None:
        return None
    return rust.remembered_lighting(device, profile, effect)


def keyboard_light_written(device: str, result: WriteResult, value: dict) -> WriteResult:
    """After a lighting write: once saved, remember the values for the profile read back (the keyboard cannot
    report them), and say that only the effect was read back."""
    if result.status == "ok" and result.saved and (result.after or {}).get("profile"):
        rust.remember_lighting(device, result.after["profile"], value)
    if result.status == "ok" and not result.message:
        result.message = "effect read back; colour and brightness cannot be read from the keyboard"
    return result


def keyboard_keys_written(result: WriteResult) -> WriteResult:
    """After per-key colours: what can be said about them (nothing is readable but the effect)."""
    if result.status == "ok":
        result.message = (f"sent; effect now reads {(result.after or {}).get('light_mode')!r}; "
                          "key colours cannot be read back; lost at off/on")
    return result
