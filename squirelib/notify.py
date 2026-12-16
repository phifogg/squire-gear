"""Low-battery notices: once per device when its battery falls to the device's own warning level. The rule and its
state (notified.json) are the Rust core's; the tray shows the notices through its own notifier."""
from typing import Callable

from . import rust
from .results import Battery
from .state import state_dir

DEFAULT_LOW_WARNING = 20   # used when a device does not report a plausible warning level (squire_core::battery)
STATE_FILE = state_dir() / "notified.json"


def send_notification(title: str, message: str) -> None:
    """Desktop notification (notify-send); best effort."""
    rust.send_notification(title, message)


def check_low_battery(results: list[Battery], notify: Callable[[str, str], None] = send_notification) -> list[str]:
    """Notify once per device when the battery falls to the device's own warning level; the flag resets when it
    charges or recovers. Returns the devices notified."""
    notified = []
    for device, title, body in rust.low_battery(results):
        notify(title, body)
        notified.append(device)
    return notified
