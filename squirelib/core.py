"""The loaded device models: devices.json (checked), the capabilities and HID routes of every model, the device
sessions (every packet goes through SESSIONS.packet, the allowlist gate) and the reads and writes built on them.

Devices are named by their model id ("keris-ii-origin") everywhere state is kept (sessions, capabilities, batteries);
kind is only for icons and wording. KEYBOARD / MOUSE are the one model of each kind Squire supports today.

The device reads, Apply (apply_change) and the firmware request run in the Rust core when squirelib/rust.py finds it
(squire_rust, built from this version; SQUIRE_CORE=python picks this Python core); a fake device (`hid`) and dry
runs always use the Python core."""
from typing import Callable, Optional

from . import capabilities, registry, routes, rust, session
from .session import Battery, WriteResult
from .settings import KeyboardSettings, MouseSettings
from .state import IS_LINUX
from .transport import device_lock


# Device models (ids, routes, commands, capability parameters) come from devices.json; load() refuses a file that
# fails the checker.
DEVICES = registry.load()
KEYBOARD = DEVICES.by_kind("keyboard")   # Falchion RX Low Profile
MOUSE = DEVICES.by_kind("mouse")         # Keris II Origin


def _pid(device, connection: str) -> int:
    return int(device.route(connection)["pid"], 16)


VID = DEVICES.vendor_id
PID_OMNI = int(DEVICES.receivers["rog-omni"]["pid"], 16)   # ROG Omni receiver (keyboard + mouse share it)
PID_FALCHION_RX_LP = _pid(KEYBOARD, "wired")
PID_KERIS_II_ORIGIN = _pid(MOUSE, "wired")
# Paired directly over Bluetooth LE (macOS 2026-11-26, Linux 2026-11-27): only the normal input collections, no
# vendor page, so no 12 xx query. Squire reads only the standard battery level (GATT 180F / 2A19) the OS holds.
BLUETOOTH_PIDS = {_pid(d, "bluetooth"): d.id for d in DEVICES.devices if d.route("bluetooth")}   # pid -> model id
# Interface of the vendor collection per HID pid (Omni 2, wired keyboard 1, wired mouse 0).
HID_INTERFACES = {int(r["pid"], 16): r["interface"] for d in DEVICES.devices for r in d.routes()
                  if r["connection"] != "bluetooth"}

KEYBOARD_QUERY = KEYBOARD.read(KEYBOARD.capability("battery")["read"])
MOUSE_QUERY = MOUSE.read(MOUSE.capability("battery")["read"])


# Every HID route (Omni first, then the cable) from devices.json; see squirelib/routes.py.
TARGETS = routes.build_targets(DEVICES)


# Read-only commands ("get" requests all start with 0x12; writes start with 0x50/0x51 and are not on any list
# here), in devices.json's order, without the battery query. Keris II Origin, facts only: libratbag src/asus.c +
# driver-asus.c (MIT, confirmed on this mouse in the owner's libratbag fork) and G-Helper AsusMouse.cs (GPL-3.0):
# profile (active profile, DPI stage, firmware), settings (DPI, polling, debounce, angle snapping/tuning), dpi_xy,
# dpi_colors, led_logo / led_wheel / led_side (zones 0 / 1 / 2; G-Helper/libratbag: "underglow"), liftoff (lift-off
# + surface). Falchion RX Low Profile (approved 2026-11-13), G-Helper AsusKeyboard.cs; rogdriver sends the same two:
# profile (firmware, lighting effect, active profile), layout (factory layout id, ISO / ANSI).
MOUSE_SETTINGS_QUERIES = {n: c for n, c in MOUSE.reads().items() if n != MOUSE.capability("battery")["read"]}
KEYBOARD_SETTINGS_QUERIES = {n: c for n, c in KEYBOARD.reads().items() if n != KEYBOARD.capability("battery")["read"]}
# The transport refuses anything not on the list of the device it talks to: the keyboard never gets a mouse
# command and the other way round (same bytes can mean something else on the other device). Only commands
# devices.json marks "confirmed" are on it.
ALLOWED_READS = {d.id: frozenset(d.reads().values()) for d in DEVICES.devices}   # model id -> confirmed reads
ALLOWED_COMMANDS = frozenset().union(*ALLOWED_READS.values())   # all reads, for checks over every device


# --- Capabilities ---------------------------------------------------------------------------------------------
# One module per capability in squirelib/capabilities/ (parameters from devices.json): its write builders, the byte
# check of its writes, the parser of its part of the read replies and the read-back check of a write (a Change).
# The write allowlist of a device = the writes its capabilities accept, with a prefix devices.json marks confirmed.
CAPABILITIES = {d.id: capabilities.for_device(d) for d in DEVICES.devices}   # model id -> DeviceCapabilities
_M, _K = CAPABILITIES[MOUSE.id], CAPABILITIES[KEYBOARD.id]


def capabilities_of(model) -> "capabilities.DeviceCapabilities":
    """The capabilities of a devices.json model (the loaded ones from CAPABILITIES, any other one built on the spot)."""
    return CAPABILITIES.get(model.id) or capabilities.for_device(model)


# Confirmed write prefixes per device (devices.json status): a write needs one of them. Changing this dict changes
# nothing; the check reads DeviceCapabilities.confirmed_prefixes.
WRITE_PREFIXES = {device: caps.confirmed_prefixes for device, caps in CAPABILITIES.items()}


def reply_expected(command: bytes) -> Optional[bytes]:
    """The reply that acknowledges a command that is not echoed: per-key colours c0 81 <n> 00 -> c0 82 <n> 00."""
    return next((r for caps in CAPABILITIES.values() if (r := caps.reply_expected(command)) is not None), None)


def is_allowed_write(command: bytes, device: str) -> bool:
    """Writes are allowed per device (model id): a mouse command is never sent to the keyboard and the other way round.
    The command must start with a prefix devices.json marks confirmed for the device, and pass the byte check of
    the capability that sends it."""
    caps = CAPABILITIES.get(device)
    return caps is not None and caps.is_allowed_write(command)


# Battery reply layout per device (devices.json capabilities.battery, capabilities/battery.py).
BATTERY_LAYOUT = {device: caps["battery"].params for device, caps in CAPABILITIES.items()}


def parse(device: str, reply: bytes, base: int) -> tuple[Optional[int], bool]:
    return CAPABILITIES[device]["battery"].reading(reply, base)


def parse_warning(device: str, reply: bytes, base: int) -> Optional[int]:
    """Low-battery warning level (%) configured on the device, or None if absent/implausible."""
    return CAPABILITIES[device]["battery"].warning(reply, base)


def parse_mouse_settings(s: MouseSettings, name: str, p: bytes) -> None:
    """Fill s from one reply payload p (starting at the echoed command); each capability parses its part."""
    if len(p) < 20:
        return
    _M.parse(s, name, p)


def read_mouse_settings(debug: bool = False, hid=None) -> MouseSettings:
    """Current settings of the Keris II Origin (active profile only; never switches profiles).

    Sends only the read commands in MOUSE_SETTINGS_QUERIES plus the battery query."""
    return read_settings(MOUSE.id, debug, hid)


def parse_keyboard_settings(s: KeyboardSettings, name: str, p: bytes) -> None:
    """Fill s from one reply payload p (starting at the echoed command)."""
    if len(p) < 14:
        return
    _K.parse(s, name, p)


def read_keyboard_settings(debug: bool = False, hid=None) -> KeyboardSettings:
    return read_settings(KEYBOARD.id, debug, hid)


def read_settings(device: str, debug: bool = False, hid=None):
    """Current settings of the device with this model id (active profile only; never switches profiles), in the
    Rust core when it answers."""
    if hid is None and rust.module():
        return rust.read_settings(device, DEVICES.by_id(device).kind, debug)
    return SESSIONS.read_settings(device, debug, hid)


# --- Sessions (squirelib/session.py): every packet is built by SESSIONS.packet, the allowlist gate ---
SETTINGS_READERS = {   # per kind: the settings object and parser its models share (one per kind today)
    "mouse": session.SettingsReader(lambda name, connection: MouseSettings(name, connection), parse_mouse_settings),
    "keyboard": session.SettingsReader(lambda name, connection: KeyboardSettings(name, connection),
                                       parse_keyboard_settings),
}
SESSIONS = session.Sessions(DEVICES, CAPABILITIES, TARGETS,
                            {d.id: SETTINGS_READERS[d.kind] for d in DEVICES.devices if d.kind in SETTINGS_READERS})
packet, build_packet, exchange, query = SESSIONS.packet, SESSIONS.build_packet, SESSIONS.exchange, SESSIONS.query
enumerate_paths, write_verified, target = SESSIONS.enumerate_paths, SESSIONS.write_verified, SESSIONS.target


def _read_all(debug: bool = False, hid=None) -> list[Battery]:
    return SESSIONS.read_batteries(debug, hid)


def read_all(debug: bool = False, hid=None, bluetooth: Optional[Callable[[bool], list]] = None) -> list[Battery]:
    """HID first (Omni, cable); Bluetooth only fills in a device without a HID value.

    bluetooth: reader for the Bluetooth levels; default read_bluetooth on Linux when no fake hid is given. The Rust
    core, when it answers, reads both itself (hidraw, then BlueZ)."""
    if hid is None and bluetooth is None and rust.module():
        return rust.read_all(debug)
    with device_lock():
        results = _read_all(debug, hid)
    if bluetooth is None and hid is None and IS_LINUX:
        from .bluetooth import read_bluetooth   # imports core: not at the top
        bluetooth = read_bluetooth
    if bluetooth is None or (len(results) == len(DEVICES.devices) and all(b.percent is not None for b in results)):
        return results   # nothing missing: no D-Bus call
    return merge_bluetooth(results, bluetooth(debug))


def merge_bluetooth(hid: list[Battery], bluetooth: list[Battery]) -> list[Battery]:
    """HID wins when it has a value; otherwise the Bluetooth reading, if any; otherwise HID's status
    (same rule as Bluetooth.merge in SquireCore; squirelib.routes.best_reading)."""
    return routes.best_reading(hid, bluetooth, [d.id for d in DEVICES.devices])


def apply_change(change, device: str, save: bool = False, dry_run: bool = False, debug: bool = False,
                 hid=None) -> WriteResult:
    """Run one capability Change (caps[...].change(...)) through write_verified on the device with this model id:
    awake check, read, write, read back, save only on a match. The settings window and squirelib.writes use it.
    The Rust core runs it when it answers and the change carries its edit (every capability's does)."""
    if hid is None and not dry_run and change.edit is not None and rust.module():
        return rust.write(device, change.edit, save, debug)
    return write_verified(change.command, change.reads, change.extract, change.matches, save, dry_run, debug, hid,
                          device=device)
