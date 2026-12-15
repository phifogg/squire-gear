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
on its own (both `[]`); Armoury Crate's own update channel is not known yet."""

from __future__ import annotations

import json
import time
import urllib.parse
import urllib.request
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Callable, Optional

from .state import state_dir

GEARLINK = "https://gearlink.asus.com/api/v1/firmware-update-tools/manifests"
TIMEOUT_S = 10
CHECK_INTERVAL_S = 24 * 3600     # the daily check (off by default: the tray / app setting turns it on)
RETRY_INTERVAL_S = 3600          # after a failed check (no network, device asleep) try again in an hour
STATE_FILE = state_dir() / "firmware.json"
# Shown with every notice: Squire only reports, ASUS's tools apply the update.
HOW_TO_UPDATE = "Update with Armoury Crate or ASUS Gear Link (Windows)."


@dataclass
class Published:
    """What ASUS publishes for one device (Gear Link's manifest entry)."""
    device: Optional[str] = None       # deviceFWVersion
    receiver: Optional[str] = None     # dongleFWVersion (the receiver the device ships with)
    tool: Optional[str] = None         # toolVersion
    tool_name: Optional[str] = None    # the zip's file name
    published: Optional[str] = None    # lastModified (HTTP date)


@dataclass
class Check:
    """One device or receiver: installed vs published version."""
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


def is_newer(published: Optional[str], installed: Optional[str]) -> bool:
    """True only if both are versions and published is higher (part by part, as numbers, like Gear Link)."""
    if not published or not installed:
        return False
    try:
        a, b = version_parts(published), version_parts(installed)
    except ValueError:
        return False
    n = max(len(a), len(b))
    return a + (0,) * (n - len(a)) > b + (0,) * (n - len(b))


def shown(version: Optional[str], missing: str = "–") -> str:
    """A version as the devices report it, two digits per part: Gear Link's '1.00.10' -> '01.00.10', so the
    installed and published columns line up. Anything that is not a version is shown as it is."""
    if not version:
        return missing
    try:
        return ".".join(f"{p:02d}" for p in version_parts(version))
    except ValueError:
        return version


def gearlink_url(pids: list) -> str:
    """The manifest URL for cable pids (hex strings from devices.json), sent as decimal numbers."""
    query = [("pids[]", str(int(pid, 16))) for pid in pids] + [("os", "Windows")]
    return f"{GEARLINK}?{urllib.parse.urlencode(query)}"


def parse_gearlink(body) -> dict:
    """Gear Link's answer -> {cable pid as 4 hex digits: Published}. Entries without a pid are skipped."""
    found = {}
    if not isinstance(body, list):
        raise ValueError("Gear Link answered something other than a list")
    for entry in body:
        if not isinstance(entry, dict) or not str(entry.get("pid", "")).isdigit():
            continue
        text = lambda key: entry.get(key) if isinstance(entry.get(key), str) and entry.get(key) else None
        found[f"{int(entry['pid']):04x}"] = Published(device=text("deviceFWVersion"), receiver=text("dongleFWVersion"),
                                                      tool=text("toolVersion"), tool_name=text("filename"),
                                                      published=text("lastModified"))
    return found


def fetch_gearlink(pids: list, timeout: float = TIMEOUT_S) -> dict:
    """One GET to Gear Link for these cable pids. Network errors propagate (the caller says so)."""
    if not pids:
        return {}
    from . import rust   # the Rust core makes the request when it answers (same URL, User-Agent and timeout)
    if rust.module():
        return parse_gearlink(rust.fetch_gearlink([int(pid, 16) for pid in pids]))
    request = urllib.request.Request(gearlink_url(pids), headers={"User-Agent": "Squire", "Accept": "application/json"})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return parse_gearlink(json.loads(response.read().decode("utf-8")))


def sources(devices) -> dict:
    """{model id: firmware_updates} of the models that have a source (registry.Registry.devices)."""
    return {d.id: d.data["firmware_updates"] for d in devices if d.data.get("firmware_updates")}


def compare(devices, receivers: dict, installed: dict, published: dict) -> list[Check]:
    """The checks for every model with a source.

    devices: registry devices; receivers: {receiver id: name}; installed: {model id: settings object with .firmware
    and .receiver_firmware (None if not read)}; published: {cable pid: Published} from fetch_gearlink."""
    checks = []
    for d in devices:
        source = d.data.get("firmware_updates")
        if not source:
            continue
        p = published.get(source["pid"])
        s = installed.get(d.id)
        mine = getattr(s, "firmware", None)
        check = Check(d.id, d.name, mine, p.device if p else None)
        check.update = is_newer(check.published, mine)
        if p is None:
            check.note = "nothing published"
        elif mine is None:
            check.note = "installed version not read (asleep or not connected?)"
        checks.append(check)
        receiver = source.get("receiver")
        if receiver and p and p.receiver:
            theirs = getattr(s, "receiver_firmware", None)
            r = Check(receiver, receivers.get(receiver, receiver), theirs, p.receiver, receiver_of=d.id)
            r.update = is_newer(r.published, theirs)
            if theirs is None:
                r.note = "receiver version not read (the device is not on it?)"
            elif not r.update and is_newer(theirs, r.published):
                r.note = "newer than this tool's (updated elsewhere)"
            checks.append(r)
    return checks


def check(devices, receivers: dict, read_installed: Callable[[str], object],
          fetch: Callable[[list], dict] = fetch_gearlink) -> list[Check]:
    """Reads the installed versions (read_installed(model id) -> settings, read-only) and asks Gear Link once."""
    srcs = sources(devices)
    installed = {model: read_installed(model) for model in srcs}
    published = fetch(sorted({s["pid"] for s in srcs.values() if s.get("source") == "gearlink"}))
    return compare(devices, receivers, installed, published)


# --- schedule, notices, state (shared by the tray, the CLI and, mirrored, SquireCore Firmware.swift) --------------

def daily(state: dict) -> bool:
    """The daily check is on (state["daily"], set in the settings window; off by default: it is a web request)."""
    return state.get("daily") is True


def set_daily(enabled: bool, path: Path = STATE_FILE) -> None:
    """Turns the daily check on or off (the window writes, the tray reads it before each tick)."""
    state = load_state(path)
    state["daily"] = bool(enabled)
    save_state(state, path)


def is_due(state: dict, now: float) -> bool:
    """Daily: due when the last successful check is a day old and the last attempt at least an hour."""
    last_ok, last_try = state.get("checked"), state.get("attempted")
    return ((last_ok is None or now - last_ok >= CHECK_INTERVAL_S)
            and (last_try is None or now - last_try >= RETRY_INTERVAL_S))


def succeeded(checks: list[Check]) -> bool:
    """A check counts (and waits a day) only if at least one installed version was read: an asleep mouse retries."""
    return any(c.installed for c in checks if c.receiver_of is None)


def new_notices(checks: list[Check], state: dict) -> list[Check]:
    """Updates not notified yet: once per device and published version. Marks them in state["notified"]."""
    notified = state.setdefault("notified", {})
    fresh = []
    for c in checks:
        if c.update and notified.get(c.device) != c.published:
            notified[c.device] = c.published
            fresh.append(c)
    return fresh


def notice(c: Check) -> tuple[str, str]:
    """Notification title and body for one available update."""
    return (f"{c.name}: firmware {shown(c.published, '?')} available",
            f"Installed: {shown(c.installed, '?')}. {HOW_TO_UPDATE}")


def status_line(state: dict) -> str:
    """One line for the menu: what the last check found."""
    checks = [Check(**c) for c in state.get("checks") or []]
    when = state.get("checked")
    if not when:
        return "Firmware: not checked yet"
    stamp = time.strftime("%Y-%m-%d %H:%M", time.localtime(when))
    updates = [c for c in checks if c.update]
    if updates:
        return "Firmware update: " + ", ".join(f"{c.name} {shown(c.published, '?')}" for c in updates)
    return f"Firmware up to date (checked {stamp})"


def load_state(path: Path = STATE_FILE) -> dict:
    try:
        data = json.loads(path.read_text())
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def save_state(state: dict, path: Path = STATE_FILE) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(state, indent=2))
    except OSError:
        pass


def run(devices, receivers: dict, read_installed: Callable[[str], object], now: float,
        fetch: Callable[[list], dict] = fetch_gearlink, path: Path = STATE_FILE) -> tuple[list[Check], list[Check]]:
    """One check (daily or manual): asks, records the result and returns (checks, new notices).
    A network error propagates after recording the attempt (the next try waits an hour)."""
    state = load_state(path)
    state["attempted"] = now
    try:
        checks = check(devices, receivers, read_installed, fetch)
    except (OSError, ValueError):
        state["daily"] = daily(load_state(path))
        save_state(state, path)
        raise
    if succeeded(checks):
        state["checked"] = now
        state["checks"] = [asdict(c) for c in checks]
    fresh = new_notices(checks, state)
    state["daily"] = daily(load_state(path))   # the window may have switched it while this check ran
    save_state(state, path)
    return checks, fresh


# Status of a page row: what the icon shows (Mac and Linux alike).
OK, NEWER, UPDATE, UNKNOWN = "ok", "newer", "update", "unknown"


def status(c: Check) -> tuple[str, str]:
    """(kind, short text) of one check, from the versions: update available, newer than published (updated
    elsewhere, e.g. by Armoury Crate), up to date, or unknown (not read / nothing published)."""
    if c.update:
        return UPDATE, "Update available"
    if not c.installed:
        return UNKNOWN, "Not read (asleep?)"
    if not c.published:
        return UNKNOWN, "Nothing published"
    if is_newer(c.installed, c.published):
        return NEWER, "Newer than published"
    return OK, "Up to date"


def page_rows(devices, state: dict, installed: dict) -> list[tuple]:
    """Rows of the settings window's firmware page, in devices.json order: (name, installed, published, kind, text).
    From the last successful check; installed = {model id: version the window read} for the devices without a
    source (and before the first check)."""
    checks = [Check(**c) for c in state.get("checks") or []]
    rows = []
    for d in devices:
        if not d.data.get("firmware_updates"):
            rows.append((d.name, shown(installed.get(d.id)), "–", UNKNOWN, "No source known yet"))
            continue
        mine = [c for c in checks if c.device == d.id or c.receiver_of == d.id]
        for c in mine:
            rows.append((c.name, shown(c.installed), shown(c.published), *status(c)))
        if not mine:
            rows.append((d.name, shown(installed.get(d.id)), "–", UNKNOWN, "Not checked yet"))
    return rows
