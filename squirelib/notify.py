"""Low-battery notification: once per device when its battery falls to the device's own warning level."""
import json
import subprocess
from pathlib import Path
from typing import Callable

from .session import Battery
from .state import IS_LINUX, state_dir


DEFAULT_LOW_WARNING = 20   # used when a device does not report a plausible warning level


STATE_FILE = state_dir() / "notified.json"


def send_notification(title: str, message: str) -> None:
    """Desktop notification: notify-send on Linux, osascript on macOS.
    Arguments are passed separately, never interpolated into a script."""
    if IS_LINUX:
        try:
            subprocess.run(["notify-send", "--app-name=Squire", "--icon=squire-gear", "--", title, message],
                           check=False, timeout=10, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except (OSError, subprocess.SubprocessError):
            pass
        return
    script = "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run"
    try:
        subprocess.run(["osascript", "-e", script, title, message], check=False, timeout=10,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.SubprocessError):
        pass


def _load_state(path: Path) -> dict:
    try:
        data = json.loads(path.read_text())
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def check_low_battery(results: list[Battery], state_path: Path = STATE_FILE,
                      notify: Callable[[str, str], None] = send_notification) -> list[str]:
    """Notify once per device when the battery falls to the device's own warning level.

    The flag resets when the device charges or recovers above the level. Asleep devices keep their state.
    Returns the devices that were notified."""
    state = _load_state(state_path)
    original = dict(state)
    notified = []
    for b in results:
        if b.percent is None:
            continue
        level = b.low_warning if b.low_warning is not None else DEFAULT_LOW_WARNING
        if level == 0 or b.charging or b.percent > level:          # 0: the device is set to never warn
            state.pop(b.device, None)
        elif not state.get(b.device):
            notify(f"{b.name}: battery low", f"{b.percent}% left (device warning level {level}%)")
            state[b.device] = True
            notified.append(b.device)
    if state != original:
        try:
            state_path.parent.mkdir(parents=True, exist_ok=True)
            state_path.write_text(json.dumps(state))
        except OSError:
            pass
    return notified
