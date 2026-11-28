"""One call per write the CLI offers (set_led, set_power, ..., set_keyboard_light): each builds its capability's
Change and runs it with apply_change (awake check, read, write, read back, save only on a match)."""
from typing import Optional

from .capabilities import kb_lighting
from .core import CAPABILITIES, KEYBOARD, MOUSE, apply_change
from .lighting_memory import keyboard_light_written
from .presets import keyboard_keys_spec
from .session import WriteResult

_M, _K = CAPABILITIES[MOUSE.id], CAPABILITIES[KEYBOARD.id]
_led, _power, _sensor, _polling, _surface, _dpi = (_M[c] for c in ("led_zones", "power", "sensor", "polling", "surface",
                                                                  "dpi"))
_kbl, _kb_sleep, _kb_warning, _per_key = (_K[c] for c in ("kb_lighting", "kb_sleep", "kb_warning", "per_key"))


def keyboard_light_commands(effect: str, brightness: int, color: Optional[str] = "#ffffff",
                            speed: Optional[str] = None, gradient: Optional[str] = None,
                            direction: Optional[str] = None, **options) -> list:
    """Every 51 2c chunk for one lighting setting (see _kbl.value for the options)."""
    return _kbl.packets(_kbl.value(effect, brightness, color, speed, gradient, direction, **options))


def keyboard_light_command(effect: str, brightness: int, color: str = "#ffffff", speed: Optional[str] = None,
                           **options) -> bytes:
    """51 2c for a single-colour effect. `speed` None = "normal" if the effect has it, else its only value."""
    if _kbl.effect_read(effect) not in kb_lighting.SINGLE_COLOUR:
        raise ValueError(f"{effect} is not a single-colour effect")
    return keyboard_light_commands(effect, brightness, color, speed, **options)[0]


def _apply(change, save: bool, dry_run: bool, debug: bool, hid, device: str = MOUSE.id) -> WriteResult:
    return apply_change(change, device, save, dry_run, debug, hid)


def set_led(zone: str, mode: str, brightness: int, color: str = "#000000", save: bool = False,
            dry_run: bool = False, debug: bool = False, hid=None) -> WriteResult:
    """Set one LED zone of the Keris II Origin, then read it back. Only on an explicit request (CLI or a click).

    Without save the change lives in the mouse's RAM (lost when it powers off); save=True also sends 50 03."""
    return _apply(_led.change(zone, mode, brightness, color), save, dry_run, debug, hid)


def set_power(power_off_minutes: Optional[int], low_warning: int, save: bool = False, dry_run: bool = False,
              debug: bool = False, hid=None) -> WriteResult:
    """Auto power-off (1/2/3/5/10 min, None = never) and low-battery warning (%), read back from 12 07."""
    return _apply(_power.change(power_off_minutes, low_warning), save, dry_run, debug, hid)


def set_angle_snapping(on: bool, save: bool = False, dry_run: bool = False, debug: bool = False,
                       hid=None) -> WriteResult:
    return _apply(_sensor.snapping_change(on), save, dry_run, debug, hid)


def set_angle_tuning(degrees: int, save: bool = False, dry_run: bool = False, debug: bool = False,
                     hid=None) -> WriteResult:
    return _apply(_sensor.tuning_change(degrees), save, dry_run, debug, hid)


def set_liftoff(liftoff: str, save: bool = False, dry_run: bool = False, debug: bool = False,
                hid=None) -> WriteResult:
    """Lift-off low/high. Reads 12 06 first and writes the surface id + parameters it found back unchanged; the
    read-back must show the new lift-off and the same surface. --dry-run reads 12 06 (a get) to show the bytes."""
    return _apply(_surface.liftoff_change(liftoff), save, dry_run, debug, hid)


def set_surface(surface_id: int, save: bool = False, dry_run: bool = False, debug: bool = False,
                hid=None) -> WriteResult:
    """Pick a preset surface (mouse pad) or NO_SURFACE. Keeps the lift-off read from 12 06 just before (Armoury Crate
    resets it to low). Refused while the mouse has a surface Squire does not know: it may be a calibration."""
    return _apply(_surface.surface_change(surface_id), save, dry_run, debug, hid)


def set_polling(hz: int, save: bool = False, dry_run: bool = False, debug: bool = False, hid=None) -> WriteResult:
    """Polling rate 125/250/500/1000 Hz, read back from 12 04 00 [12] (low 3 bits)."""
    return _apply(_polling.change(hz), save, dry_run, debug, hid)


def set_dpi(stage: int, dpi: int, color: Optional[str] = None, save: bool = False, dry_run: bool = False,
            debug: bool = False, hid=None) -> WriteResult:
    """One DPI stage (1-based), X and Y alike. The stage colour travels in the same command: without `color` the
    one read from 12 04 03 just before is written back. Refused for a stage with separate X/Y values."""
    return _apply(_dpi.change(stage, dpi, color), save, dry_run, debug, hid)


def set_active_stage(stage: int, save: bool = False, dry_run: bool = False, debug: bool = False,
                     hid=None) -> WriteResult:
    """The DPI stage in use (1-based), read back from 12 00 [11]. Only a stage the DPI button cycles through."""
    return _apply(_dpi.active_stage_change(stage), save, dry_run, debug, hid)


def set_stage_count(count: int, save: bool = False, dry_run: bool = False, debug: bool = False,
                    hid=None) -> WriteResult:
    """How many stages the DPI button cycles through, read back from 12 00 [18]. Never fewer than the active stage
    (what the mouse would do then is unknown)."""
    return _apply(_dpi.stage_count_change(count), save, dry_run, debug, hid)


def set_keyboard_light(effect: str, brightness: int, color: Optional[str] = "#ffffff", speed: Optional[str] = None,
                       gradient: Optional[str] = None, direction: Optional[str] = None,
                       save: bool = False, dry_run: bool = False, debug: bool = False, hid=None,
                       **options) -> WriteResult:
    """Lighting effect of the Falchion. Only the effect can be read back (12 00 [9]): colour and brightness are not
    readable on this keyboard (Armoury Crate keeps its own copy too), so the result says so. Once saved, the values
    are remembered for the active profile (remembered_keyboard_light) so the window can show them."""
    value = _kbl.value(effect, brightness, color, speed, gradient, direction, **options)
    return keyboard_light_written(_apply(_kbl.change(value), save, dry_run, debug, hid, device=KEYBOARD.id), value)


def set_keyboard_keys(spec: str, save: bool = False, dry_run: bool = False, debug: bool = False,
                      hid=None) -> WriteResult:
    """--set-kb-keys: KEY=RRGGBB,..., all=RRGGBB or @PRESET (see set_keyboard_key_colours)."""
    if save:
        raise ValueError("per-key colours cannot be saved: the keyboard keeps them in RAM only (50 55 stores nothing)")
    return set_keyboard_key_colours(keyboard_keys_spec(spec), dry_run=dry_run, debug=debug, hid=hid)


def set_keyboard_key_colours(colours: dict, dry_run: bool = False, debug: bool = False, hid=None) -> WriteResult:
    """Per-key colours {key id: (r, g, b)} (direct mode, c0 81). Each packet must be acknowledged (c0 82). Nothing to
    read back except the effect in 12 00 [9], which is reported. Never saved: 50 55 after it was tested (2026-11-25,
    protocol.json keyboard_writes.direct) and stores nothing, the profile keeps its effect."""
    return keyboard_keys_written(_apply(_per_key.change(colours), False, dry_run, debug, hid, device=KEYBOARD.id))


def keyboard_keys_written(result: WriteResult) -> WriteResult:
    """After per-key colours: what can be said about them (nothing is readable but the effect)."""
    if result.status == "ok":
        result.message = (f"sent; effect now reads {(result.after or {}).get('light_mode')!r}; "
                          "key colours cannot be read back; lost at off/on")
    return result


def set_keyboard_sleep(minutes: Optional[int], save: bool = False, dry_run: bool = False, debug: bool = False,
                       hid=None) -> WriteResult:
    """Sleep after 1/2/3/5/10 min (None = never), read back from 12 01 [6]."""
    return _apply(_kb_sleep.change(minutes), save, dry_run, debug, hid, device=KEYBOARD.id)


def set_keyboard_warning(percent: int, save: bool = False, dry_run: bool = False, debug: bool = False,
                         hid=None) -> WriteResult:
    """Low-battery warning level (10..50 %, 0 = never), read back from 12 01 [9]."""
    return _apply(_kb_warning.change(percent), save, dry_run, debug, hid, device=KEYBOARD.id)
