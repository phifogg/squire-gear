"""The settings objects a read fills (one per device kind today) and small display helpers. No device access."""
from dataclasses import dataclass, field
from typing import Optional


def warning_text(level: Optional[int]) -> str:
    """A low-battery warning level for people: "20 %", "never" (0) or "–" (unknown)."""
    return "–" if level is None else "never" if level == 0 else f"{level} %"


@dataclass
class MouseSettings:
    name: str
    connection: str
    status: str = "ok"                          # ok | asleep | no-response | no-access | error | not-found
    profile: Optional[int] = None               # 1-based, as on the device
    dpi_stage: Optional[int] = None             # active DPI stage, 1-based
    dpi_stage_count: Optional[int] = None       # stages the DPI button cycles through
    dpi: list = field(default_factory=list)     # DPI per stage
    dpi_xy: list = field(default_factory=list)  # [x, y] per stage
    dpi_colors: list = field(default_factory=list)
    polling_hz: Optional[int] = None
    debounce_index: Optional[int] = None        # raw value
    debounce_ms: Optional[int] = None           # 1..7 = 8..32 ms (libratbag and G-Helper agree); 0 is unclear
    polling_raw: Optional[int] = None           # low 3 bits = rate; G-Helper reads the high nibble in "booster" mode
    angle_snapping: Optional[bool] = None
    angle_tuning: Optional[int] = None          # degrees
    liftoff: Optional[str] = None               # low | high
    surface_id: Optional[int] = None            # preset surface (SURFACES), 0xff = none
    surface_params: Optional[str] = None        # its 3 parameter bytes as hex, None without a surface
    leds: dict = field(default_factory=dict)    # zone -> {mode, brightness (0-100 %), color}
    led_speed_raw: dict = field(default_factory=dict)  # zone -> raw speed byte from the reply (no effect seen)
    power_off_minutes: Optional[int] = None     # None with status ok = never
    low_warning: Optional[int] = None
    firmware: Optional[str] = None              # the mouse's own firmware
    receiver_firmware: Optional[str] = None     # the Omni receiver's (Omni only)
    raw: dict = field(default_factory=dict)     # command name -> reply hex (for captures)


@dataclass
class KeyboardSettings:
    name: str
    connection: str
    status: str = "ok"                          # ok | asleep | no-response | no-access | error | not-found
    profile: Optional[int] = None               # 1-based (01/02 = profile 1/2, owner 2026-11-13; 5 profiles)
    light_mode: Optional[str] = None            # effect the keyboard runs now (colour is not readable)
    layout_id: Optional[int] = None
    layout: Optional[str] = None                # e.g. CH-DE; None for an id Squire does not know
    iso: Optional[bool] = None
    sleep_minutes: Optional[int] = None         # 12 01 [6], mouse power-off coding (AC, 2026-11-21)
    low_warning: Optional[int] = None
    firmware: Optional[str] = None              # the keyboard's: 12 00 [11..13] via the Omni, [4..6] wired
    receiver_firmware: Optional[str] = None     # the Omni receiver's (Omni only)
    raw: dict = field(default_factory=dict)     # command name -> reply hex (for captures)
