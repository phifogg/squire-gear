"""The device models Squire knows (built into the Rust core from devices.json) and what the tray and window do with
them: battery and settings reads, Apply (apply_change), the --demo parse and the Show-bytes framing. Every packet is
built, checked against the device's allowlist and sent by the Rust core (squirelib/rust.py); nothing here touches a
device.

Devices are named by their model id ("keris-ii-origin") everywhere state is kept (pages, capabilities, batteries);
kind is only for icons and wording. KEYBOARD / MOUSE are the one model of each kind Squire supports today."""
from dataclasses import dataclass

from . import capabilities, rust
from .results import Battery, WriteResult


@dataclass(frozen=True)
class Model:
    """One device model: its id, name, kind, capability names (devices.json order) and whether its firmware can be
    checked."""
    id: str
    name: str
    kind: str
    capabilities: tuple
    firmware_source: bool = False

    def has(self, capability: str) -> bool:
        return capability in self.capabilities


class Models:
    def __init__(self, models: list):
        self.devices = tuple(models)

    def by_id(self, device: str) -> Model:
        return next(m for m in self.devices if m.id == device)

    def by_kind(self, kind: str) -> Model:
        """The one model of this kind (Squire supports one per kind today)."""
        found = [m for m in self.devices if m.kind == kind]
        if len(found) != 1:
            raise LookupError(f"{len(found)} models of kind {kind!r}")
        return found[0]


DEVICES = Models([Model(m["id"], m["name"], m["kind"], tuple(m["capabilities"]), m["firmware_source"])
                  for m in rust.devices()])
KEYBOARD = DEVICES.by_kind("keyboard")   # Falchion RX Low Profile
MOUSE = DEVICES.by_kind("mouse")         # Keris II Origin

CAPABILITIES = {m.id: capabilities.DeviceCapabilities(m) for m in DEVICES.devices}   # model id -> its capabilities


def capabilities_of(model) -> capabilities.DeviceCapabilities:
    return CAPABILITIES[model.id]


def read_all(debug: bool = False) -> list[Battery]:
    """Every battery: HID first (Omni, cable), Bluetooth only for a device without a HID value."""
    return rust.read_all(debug)


def read_settings(device: str, debug: bool = False):
    """Current settings of the device with this model id (active profile only; never switches profiles)."""
    return rust.read_settings(device, DEVICES.by_id(device).kind, debug)


def read_mouse_settings(debug: bool = False):
    return read_settings(MOUSE.id, debug)


def read_keyboard_settings(debug: bool = False):
    return read_settings(KEYBOARD.id, debug)


def apply_change(change: capabilities.Change, device: str, save: bool = False, debug: bool = False) -> WriteResult:
    """Run one Change on the device with this model id: awake check, read, write, read back, save only on a match."""
    return rust.write(device, change.edit, save, debug)


def parse_settings(device: str, connection: str, replies: list):
    """Settings filled from (read name, payload from the echoed command on) pairs, without a device: --demo."""
    return rust.parse_settings(device, DEVICES.by_id(device).kind, connection, replies)


def frame(device: str, connection: str, command: bytes) -> bytes:
    """`command` as it goes out to the device over `connection` (report ID, padded): Show bytes."""
    return rust.packet(device, connection, command)
