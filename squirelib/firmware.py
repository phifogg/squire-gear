"""Firmware update check: compares the versions the devices report with what ASUS publishes. Read-only towards the
devices (it uses the settings reads Squire already makes) and it never downloads or applies firmware.

Source (devices.json `firmware_updates`): ASUS Gear Link (https://gearlink.asus.com/, the browser tool for ROG
peripherals) asks `/api/v1/firmware-update-tools/manifests?pids[]=<pid>&os=Windows` for the newest update tool of a
device: the device firmware it carries (deviceFWVersion) and, for a device that ships with a receiver, the
receiver's (dongleFWVersion). pid = the cable pid as a decimal number (Keris II Origin 1c0c = 7180). Only
os=Windows has entries (the tool is a Windows program); `[]` = nothing published. The request carries the pid and
nothing else (no serial, no versions).

Found in Gear Link's public JavaScript on 2026-12-04 (apiUrls-*.js; the comparison in the firmware page:
dot-separated parts compared as numbers, the server newer = update). Answer for 7180 that day:
tool 1.00.06, device 1.00.10, dongle 7.00.07, lastModified 2026-06-15. Not covered: the Falchion RX LP and the Omni
on its own (both `[]`); Armoury Crate's own update channel is not known yet.

The request, the comparison, the schedule and firmware.json are the Rust core's (squire_core::firmware,
squire_io::firmware); this module keeps the wording the window shows."""

from __future__ import annotations

import time
from dataclasses import dataclass
from typing import Optional

from . import rust

# Shown with every notice: Squire only reports, ASUS's tools apply the update.
HOW_TO_UPDATE = "Update with Armoury Crate or ASUS Gear Link (Windows)."
# Status of a page row: what the icon shows (Mac and Linux alike).
OK, NEWER, UPDATE, UNKNOWN = "ok", "newer", "update", "unknown"


@dataclass
class Check:
    """One device or receiver: installed vs published version (firmware.json's "checks", squire_core::firmware)."""
    device: str                        # model id, or the receiver id
    name: str
    installed: Optional[str]           # as read from the device (None: not read, e.g. asleep)
    published: Optional[str]           # newest ASUS publishes (None: nothing published)
    update: bool = False               # published is newer than installed
    note: str = ""
    receiver_of: Optional[str] = None  # model id whose update tool carries this receiver's firmware


def version_parts(version: str) -> tuple:
    """'01.00.10' / 'v1.00.10' -> (1, 0, 10). Raises ValueError for anything else."""
    parts = version.strip().lstrip("vV").split(".")
    if not parts or not all(p.isdigit() for p in parts):
        raise ValueError(f"not a version: {version!r}")
    return tuple(int(p) for p in parts)


def shown(version: Optional[str], missing: str = "–") -> str:
    """A version as the devices report it, two digits per part: Gear Link's '1.00.10' -> '01.00.10', so the
    installed and published columns line up. Anything that is not a version is shown as it is."""
    if not version:
        return missing
    try:
        return ".".join(f"{p:02d}" for p in version_parts(version))
    except ValueError:
        return version


def load_state() -> dict:
    """firmware.json ({} without one)."""
    return rust.firmware_state()


def daily(state: dict) -> bool:
    """The daily check is on (state["daily"], set in the settings window; off by default: it is a web request)."""
    return state.get("daily") is True


def set_daily(enabled: bool) -> None:
    """Turns the daily check on or off (the window writes, the tray reads it before each tick)."""
    rust.set_firmware_daily(enabled)


def is_due(now: float) -> bool:
    """Daily: due when the last successful check is a day old and the last attempt at least an hour."""
    return rust.firmware_due(now)


def run() -> tuple[list[Check], list[tuple[str, str, str]]]:
    """One check (daily or manual), recorded in firmware.json: (checks, (device, title, body) of each update not
    notified yet). A failed request is an OSError after the attempt was recorded (the next try waits an hour)."""
    checks, notices = rust.firmware_run()
    return [Check(**c) for c in checks], notices


def status(c: Check) -> tuple[str, str]:
    """(kind, short text) of one check: update available, newer than published (updated elsewhere, e.g. by Armoury
    Crate), up to date, or unknown (not read / nothing published)."""
    from dataclasses import asdict
    return rust.firmware_status(asdict(c))


def status_line(state: dict) -> str:
    """One line for the window: what the last check found."""
    checks = [Check(**c) for c in state.get("checks") or []]
    when = state.get("checked")
    if not when:
        return "Firmware: not checked yet"
    stamp = time.strftime("%Y-%m-%d %H:%M", time.localtime(when))
    updates = [c for c in checks if c.update]
    if updates:
        return "Firmware update: " + ", ".join(f"{c.name} {shown(c.published, '?')}" for c in updates)
    return f"Firmware up to date (checked {stamp})"


def page_rows(devices, state: dict, installed: dict) -> list[tuple]:
    """Rows of the settings window's firmware page, in devices.json order: (name, installed, published, kind, text).
    From the last successful check; installed = {model id: version the window read} for the devices without a
    source (and before the first check)."""
    checks = [Check(**c) for c in state.get("checks") or []]
    rows = []
    for d in devices:
        if not d.firmware_source:
            rows.append((d.name, shown(installed.get(d.id)), "–", UNKNOWN, "No source known yet"))
            continue
        mine = [c for c in checks if c.device == d.id or c.receiver_of == d.id]
        for c in mine:
            rows.append((c.name, shown(c.installed), shown(c.published), *status(c)))
        if not mine:
            rows.append((d.name, shown(installed.get(d.id)), "–", UNKNOWN, "Not checked yet"))
    return rows
