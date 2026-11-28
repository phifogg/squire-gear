"""Battery levels of devices paired directly over Bluetooth: Linux reads BlueZ's org.bluez.Battery1 (what the OS
already holds; Squire never scans, pairs or subscribes), macOS does it in the Swift app (CoreBluetooth)."""
import sys
from typing import Optional

from . import transport
from .core import BLUETOOTH_PIDS, DEVICES, VID
from .session import Battery
from .state import IS_LINUX
from .transport.bluez import bluez_objects


def _modalias_pid(modalias: str) -> Optional[int]:
    """'usb:v0B05p1B08d0001' -> 0x1B08 for an ASUS device, else None."""
    return transport.bluez.modalias_pid(modalias, VID)


def parse_bluez_objects(objects: dict) -> list[Battery]:
    """Batteries from BlueZ's ObjectManager.GetManagedObjects (busctl --json: {"type": ..., "data": ...} per value).

    Only connected devices with a known ASUS Bluetooth PID. Percentage 0 = asleep (same rule as the HID replies),
    above 100 = error; no Battery1 interface yet (BlueZ reads it shortly after connecting) = no-response."""
    def value(props: dict, key: str):
        v = props.get(key)
        return v.get("data") if isinstance(v, dict) else v

    found: dict[str, Battery] = {}
    for path, interfaces in sorted(objects.items()):
        device_props = interfaces.get("org.bluez.Device1")
        if not device_props or not value(device_props, "Connected"):
            continue
        device = BLUETOOTH_PIDS.get(_modalias_pid(value(device_props, "Modalias") or "") or -1)
        if device is None:
            continue
        model = DEVICES.by_id(device)
        battery_props = interfaces.get("org.bluez.Battery1")
        level = value(battery_props, "Percentage") if battery_props else None
        b = Battery(device, model.name, "bluetooth", None, raw=f"{path} Percentage={level}", kind=model.kind)
        if level is None:
            b.status = "no-response"
        elif not isinstance(level, int) or not 0 <= level <= 100:
            b.status = "error"
        elif level == 0:
            b.status = "asleep"
        else:
            b.percent = level
        if device not in found or (found[device].percent is None and b.percent is not None):
            found[device] = b
    return [found[d.id] for d in DEVICES.devices if d.id in found]


def read_bluetooth(debug: bool = False) -> list[Battery]:
    """Battery levels of the devices paired over Bluetooth (Linux: BlueZ org.bluez.Battery1)."""
    if not IS_LINUX:
        return []   # macOS: CoreBluetooth in the Swift app (BluetoothReader)
    results = parse_bluez_objects(bluez_objects(debug))
    if debug:
        for b in results:
            print(f"[{b.device}] bluetooth: {b.raw} -> {b.percent} ({b.status})", file=sys.stderr)
    return results
