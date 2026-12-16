#!/usr/bin/env python3
"""Squire tray app for Linux: battery of the ROG keyboard and mouse in the top bar (AppIndicator).

Same features as the macOS menu bar app: one top bar entry with both devices, one menu with
battery bars, connection and warning level, low-battery notification, launch at login, a debug submenu,
refresh and quit. Reads every 60 seconds, off the main thread. Read-only: uses squirelib.core.read_all().
"""
import fcntl
import os
import sys
import threading
import time
from pathlib import Path
from typing import Optional

try:
    import squire
except ImportError:  # running from the repository: squire.py lives one folder up
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    import squire

import json  # noqa: E402

from squirelib import build, core, firmware, notify, rust  # noqa: E402  (squirelib/ sits next to squire.py)
from squirelib.routes import connection_label  # noqa: E402
from squirelib.session import Battery  # noqa: E402
from squirelib.state import state_dir  # noqa: E402

APP_ID = "squire-gear"
DEBUG = "--debug" in sys.argv[1:]
POLL_SECONDS = 60
# symbol in the top bar label per kind (U+FE0E: text style)
SYMBOLS = {"keyboard": "\u2328\ufe0e", "mouse": "\U0001f5b1\ufe0e"}
# model id, symbol, name shown before the first read: every model in devices.json, in its order
DEVICES = tuple((m.id, SYMBOLS.get(m.kind, "?"), m.name) for m in core.DEVICES.devices)
TEXT_STYLE = "\ufe0e"    # variation selector: draw symbols as monochrome text, never as colour emoji
BOLT = "\u26a1" + TEXT_STYLE
ICON = "squire-gear-symbolic"   # shield with blade, linux/icons/
STATUS_TEXT = {
    "asleep": "Asleep / not connected",
    "no-response": "No response",
    "no-access": "No access: install the udev rule (see README)",
    "error": "Error",
}


def config_dir() -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")


SETTINGS_FILE = config_dir() / APP_ID / "settings.json"
AUTOSTART_FILE = config_dir() / "autostart" / f"{APP_ID}.desktop"


# --- pure helpers (tested without GTK) ---------------------------------------------------------------------

def warning_level(b: Battery) -> int:
    return b.low_warning if b.low_warning is not None else notify.DEFAULT_LOW_WARNING


def panel_label(b: Optional[Battery]) -> str:
    if b is None or b.percent is None:
        return "–"
    return f"{b.percent}%" + (BOLT if b.charging else "")


def panel_text(batteries: dict) -> str:
    """Top bar label for both devices, like the Mac menu bar: "⌨ 78%  🖱 80%"."""
    return "  ".join(f"{symbol} {panel_label(batteries.get(device))}" for device, symbol, _ in DEVICES)


PANEL_GUIDE = "  ".join(f"{symbol} 100%{BOLT}" for _, symbol, _ in DEVICES)  # widest label, keeps the width stable


def panel_label_and_guide(batteries: dict, show_percentages: bool) -> tuple[str, str]:
    """Label + width guide for the indicator; empty for the icon-only mode (only the shield in the top bar)."""
    return (panel_text(batteries), PANEL_GUIDE) if show_percentages else ("", "")


REPO_URL = "https://github.com/phifogg/squire-gear"
ABOUT_COMMENTS = "Battery and settings for ASUS ROG keyboards and mice."
ABOUT_CREDITS = ("Protocol facts from G-Helper (GPL-3.0), libratbag and captures of Armoury Crate; no code copied.\n"
                 "Not affiliated with or endorsed by ASUS. ROG is a trademark of ASUSTeK Computer Inc.")


def about_info() -> dict:
    """Text for the About dialog (same as the Mac app's About panel)."""
    return {"name": "Squire", "version": build.full_version(), "comments": ABOUT_COMMENTS,
            "website": REPO_URL, "license": "MIT", "copyright": "© Daniel Draes", "credits": ABOUT_CREDITS}


def icon_dir() -> str:
    """Folder with the top bar icon: linux/icons in the repository, icons/ next to the installed script."""
    return str(Path(__file__).resolve().parent / "icons")


def bar(percent: int, width: int = 10) -> str:
    filled = max(0, min(width, round(percent * width / 100)))
    return "▰" * filled + "▱" * (width - filled)


def device_lines(b: Optional[Battery], fallback_name: str) -> list[str]:
    """Menu lines for one device: name, bar + percentage, connection + warning level."""
    if b is None:
        return [fallback_name, "Not found"]
    if b.percent is None:
        return [b.name, STATUS_TEXT.get(b.status, b.status)]
    state = " charging" if b.charging else (" low" if b.percent <= warning_level(b) else "")
    connection = connection_label(b.connection)
    if b.connection == "bluetooth":
        caption = f"{connection} · level only, no charging state"   # BlueZ has only the GATT battery level
    elif b.low_warning == 0:
        caption = f"{connection} · no low-battery warning"
    else:
        caption = f"{connection} · warning at {warning_level(b)}%"
    return [b.name, f"{bar(b.percent)}  {b.percent}%{(' ' + BOLT) if b.charging else ''}{state}", caption]


def load_settings(path: Path = SETTINGS_FILE) -> dict:
    settings = {"notify_when_low": True, "show_percentages": True}
    data = notify._load_state(path)
    for key in settings:
        if isinstance(data.get(key), bool):
            settings[key] = data[key]
    return settings


def save_settings(settings: dict, path: Path = SETTINGS_FILE) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(settings))
    except OSError:
        pass


def launch_command() -> str:
    """Exec line for the autostart entry, quoted for .desktop files. The packaged launcher sets SQUIRE_EXEC
    (/usr/bin/squire-tray); otherwise this interpreter and this script."""
    def quote(s: str) -> str:
        return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("`", "\\`").replace("$", "\\$") + '"'
    if os.environ.get("SQUIRE_EXEC"):
        return quote(os.environ["SQUIRE_EXEC"])
    return f"{quote(sys.executable)} {quote(str(Path(__file__).resolve()))}"


def autostart_entry() -> str:
    return ("[Desktop Entry]\nType=Application\nName=Squire\n"
            "Comment=Battery of ROG keyboard and mouse in the top bar\n"
            f"Exec={launch_command()}\nIcon={APP_ID}\nTerminal=false\nNoDisplay=true\n"
            "X-GNOME-Autostart-enabled=true\n")


def set_launch_at_login(enabled: bool, path: Path = AUTOSTART_FILE) -> bool:
    try:
        if enabled:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(autostart_entry())
        else:
            path.unlink(missing_ok=True)
    except OSError:
        pass
    return path.exists()


def settings_command() -> list[str]:
    """The settings window (GTK 4) runs as its own process; it sits next to this script."""
    return [sys.executable, str(Path(__file__).resolve().parent / "squire_settings.py")]


def open_settings() -> None:
    import subprocess
    try:
        # Adw.Application is single-instance: a second start raises the open window
        subprocess.Popen(settings_command(), start_new_session=True,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError as error:
        print(f"squire: cannot open settings: {error}", file=sys.stderr)


def unsnap_environment() -> None:
    """Started from a snap (e.g. the VS Code terminal), GTK 3 picks up the snap's GSettings schemas and
    aborts. Restore the session's own values before GTK loads."""
    for key in [k for k in os.environ if k.endswith("_VSCODE_SNAP_ORIG")]:
        original = os.environ.pop(key)
        name = key[:-len("_VSCODE_SNAP_ORIG")]
        if original:
            os.environ[name] = original
        else:
            os.environ.pop(name, None)
    for name in ("GSETTINGS_SCHEMA_DIR", "GTK_PATH", "GTK_EXE_PREFIX", "GTK_IM_MODULE_FILE", "GIO_MODULE_DIR"):
        if "/snap/" in os.environ.get(name, ""):
            os.environ.pop(name)


def single_instance_lock():
    """Returns an open lock file, or None if Squire is already running for this user."""
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR") or state_dir())
    runtime.mkdir(parents=True, exist_ok=True)
    handle = open(runtime / f"{APP_ID}.lock", "w")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        handle.close()
        return None
    return handle


# --- GTK app -------------------------------------------------------------------------------------------------

def run() -> int:
    unsnap_environment()
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("AyatanaAppIndicator3", "0.1")
    from gi.repository import AyatanaAppIndicator3 as AppIndicator, Gio, GLib, Gtk

    class Notifier:
        """org.freedesktop.Notifications over D-Bus (works without a registered .desktop app id)."""

        def __init__(self):
            self.ids: dict[str, int] = {}
            try:
                self.proxy = Gio.DBusProxy.new_for_bus_sync(
                    Gio.BusType.SESSION, Gio.DBusProxyFlags.NONE, None, "org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications", "org.freedesktop.Notifications", None)
            except GLib.Error:
                self.proxy = None

        def post(self, title: str, body: str, key: str = "") -> None:
            if self.proxy is None:
                return notify.send_notification(title, body)
            try:
                reply = self.proxy.call_sync(
                    "Notify", GLib.Variant("(susssasa{sv}i)", (
                        "Squire", self.ids.get(key, 0), APP_ID, title, body, [],
                        {"desktop-entry": GLib.Variant("s", APP_ID), "urgency": GLib.Variant("y", 1)}, -1)),
                    Gio.DBusCallFlags.NONE, 5000, None)
                if key:
                    self.ids[key] = reply.unpack()[0]   # replace instead of stacking per device
            except GLib.Error:
                notify.send_notification(title, body)

        def status(self) -> str:
            if self.proxy is None:
                return "no notification service"
            try:
                name, vendor, version, _ = self.proxy.call_sync(
                    "GetServerInformation", None, Gio.DBusCallFlags.NONE, 2000, None).unpack()
                return f"{name} {version}"
            except GLib.Error as error:
                return f"unavailable ({error.message})"

    about_dialog: list = []   # at most one open About dialog

    def show_about() -> None:
        if about_dialog:
            about_dialog[0].present()
            return
        info = about_info()
        dialog = Gtk.AboutDialog(program_name=info["name"], version=info["version"], comments=info["comments"],
                                 website=info["website"], website_label="GitHub", copyright=info["copyright"],
                                 license_type=Gtk.License.MIT_X11, logo_icon_name=APP_ID)
        dialog.add_credit_section("Thanks", [info["credits"]])
        dialog.connect("response", lambda d, _: (about_dialog.clear(), d.destroy()))
        about_dialog.append(dialog)
        dialog.present()

    class DeviceMenu:
        """The menu of the top bar entry, same items as the Mac popover."""

        def __init__(self, app: "TrayApp"):
            self.app = app
            self.menu = Gtk.Menu()
            self.rows: dict[str, list[Gtk.MenuItem]] = {}
            for device, _, _ in DEVICES:
                self.rows[device] = []
                for line in range(3):
                    item = Gtk.MenuItem(label="")
                    item.set_sensitive(line == 0)
                    self.menu.append(item)
                    self.rows[device].append(item)
                self.menu.append(Gtk.SeparatorMenuItem())

            settings_item = Gtk.MenuItem(label="Settings…")
            settings_item.connect("activate", lambda _: open_settings())
            self.menu.append(settings_item)
            self.menu.append(Gtk.SeparatorMenuItem())

            self.notify_item = Gtk.CheckMenuItem(label="Notify when low")
            self.notify_item.connect("toggled", self.on_notify)
            self.login_item = Gtk.CheckMenuItem(label="Launch at login")
            self.login_item.connect("toggled", self.on_login)
            self.percent_item = Gtk.CheckMenuItem(label="Show percentages in top bar")
            self.percent_item.connect("toggled", self.on_percentages)
            self.menu.append(self.notify_item)
            self.menu.append(self.login_item)
            self.menu.append(self.percent_item)
            self.menu.append(Gtk.SeparatorMenuItem())

            debug = Gtk.Menu()
            self.debug_status = Gtk.MenuItem(label="")
            self.debug_status.set_sensitive(False)
            self.debug_update = Gtk.MenuItem(label="")
            self.debug_update.set_sensitive(False)
            test = Gtk.MenuItem(label="Send test notification")
            test.connect("activate", lambda _: app.send_test_notification())
            reset = Gtk.MenuItem(label="Reset notification state")
            reset.connect("activate", lambda _: app.reset_notification_state())
            for item in (self.debug_status, self.debug_update, Gtk.SeparatorMenuItem(), test, reset):
                debug.append(item)
            debug_item = Gtk.MenuItem(label="Debug")
            debug_item.set_submenu(debug)
            self.menu.append(debug_item)
            self.menu.append(Gtk.SeparatorMenuItem())

            self.refresh_item = Gtk.MenuItem(label="Refresh now")
            self.refresh_item.connect("activate", lambda _: app.refresh())
            about_item = Gtk.MenuItem(label="About Squire")
            about_item.connect("activate", lambda _: show_about())
            quit_item = Gtk.MenuItem(label="Quit")
            quit_item.connect("activate", lambda _: app.quit())
            self.menu.append(self.refresh_item)
            self.menu.append(about_item)
            self.menu.append(quit_item)
            self.menu.show_all()
            self.updating = False

        def update(self) -> None:
            app = self.app
            self.updating = True   # programmatic set_active must not count as a click
            for device, _, fallback in DEVICES:
                lines = device_lines(app.batteries.get(device), fallback)
                if app.last_update is None:
                    lines = [fallback, "Looking for devices…"]
                for item, text in zip(self.rows[device], lines + [""] * 3):
                    item.set_label(text)
                    item.set_visible(bool(text))
            self.notify_item.set_active(app.settings["notify_when_low"])
            self.percent_item.set_active(app.settings["show_percentages"])
            self.login_item.set_active(AUTOSTART_FILE.exists())
            self.refresh_item.set_sensitive(not app.refreshing)
            self.debug_status.set_label(f"Notifications: {app.notification_status}")
            self.debug_update.set_label("Last update: " + (time.strftime("%H:%M:%S", time.localtime(app.last_update))
                                                           if app.last_update else "–"))
            self.updating = False

        def on_notify(self, item) -> None:
            if not self.updating:
                self.app.settings["notify_when_low"] = item.get_active()
                save_settings(self.app.settings)
                self.app.update_ui()

        def on_percentages(self, item) -> None:
            if not self.updating:
                self.app.settings["show_percentages"] = item.get_active()
                save_settings(self.app.settings)
                self.app.update_ui()

        def on_login(self, item) -> None:
            if not self.updating:
                set_launch_at_login(item.get_active())
                self.app.update_ui()

    class TrayApp:
        def __init__(self):
            self.settings = load_settings()
            self.batteries: dict[str, Battery] = {}
            self.last_update: Optional[float] = None
            self.refreshing = False
            self.checking_firmware = False
            self.notifier = Notifier()
            self.notification_status = self.notifier.status()
            self.indicator = AppIndicator.Indicator.new_with_path(
                APP_ID, ICON, AppIndicator.IndicatorCategory.HARDWARE, icon_dir())
            self.indicator.set_title("Squire")
            self.indicator.set_status(AppIndicator.IndicatorStatus.ACTIVE)
            self.menu = DeviceMenu(self)
            self.indicator.set_menu(self.menu.menu)
            self.update_ui()
            self.refresh()
            self.maybe_check_firmware()
            GLib.timeout_add_seconds(POLL_SECONDS, self.on_timer)

        def on_timer(self) -> bool:
            self.refresh()
            self.maybe_check_firmware()
            return True

        def maybe_check_firmware(self) -> None:
            """The daily check, only when the user turned it on in the settings window (state read every tick)."""
            state = firmware.load_state()
            if self.checking_firmware or not firmware.daily(state) or not firmware.is_due(state, time.time()):
                return
            self.checking_firmware = True
            receivers = {rid: r["name"] for rid, r in core.DEVICES.receivers.items()}

            def worker():
                checks, fresh, error = [], [], None
                try:
                    checks, fresh = firmware.run(core.DEVICES.devices, receivers,
                                                 lambda model: core.read_settings(model, DEBUG), time.time())
                except Exception as e:  # network, server or device: report, keep the app alive
                    error = str(e)
                GLib.idle_add(self.firmware_done, checks, fresh, error)

            threading.Thread(target=worker, name="squire-firmware", daemon=True).start()

        def firmware_done(self, checks, fresh, error) -> bool:
            """Notifies the updates not notified yet; the result is shown in the settings window."""
            self.checking_firmware = False
            if DEBUG:
                print("squire: firmware", [(c.device, c.installed, c.published, c.update) for c in checks], error,
                      file=sys.stderr)
            for c in fresh:
                self.notifier.post(*firmware.notice(c), key=f"firmware-{c.device}")
            return False

        def refresh(self) -> None:
            if self.refreshing:
                return
            self.refreshing = True
            self.update_ui()

            def worker():
                try:
                    results = core.read_all(debug=DEBUG)
                except Exception as error:  # keep the app alive whatever the device does
                    print(f"squire: read failed: {error}", file=sys.stderr)
                    results = []
                GLib.idle_add(self.apply, results)

            threading.Thread(target=worker, name="squire-read", daemon=True).start()

        def apply(self, results: list[Battery]) -> bool:
            self.refreshing = False
            self.last_update = time.time()
            if DEBUG:
                print("squire:", [(b.device, b.percent, b.charging, b.status) for b in results], file=sys.stderr)
            self.batteries = {b.device: b for b in results}
            self.notification_status = self.notifier.status()
            if self.settings["notify_when_low"]:
                notify.check_low_battery(results, notify=self.post_low)
            self.update_ui()
            return False

        def post_low(self, title: str, body: str) -> None:
            self.notifier.post(title, body, key=title)

        def update_ui(self) -> None:
            self.indicator.set_label(*panel_label_and_guide(self.batteries, self.settings["show_percentages"]))
            self.menu.update()

        def send_test_notification(self) -> None:
            self.notifier.post("Squire test: battery low", "This is a test notification. No real battery is low.")

        def reset_notification_state(self) -> None:
            try:
                notify.STATE_FILE.unlink(missing_ok=True)
            except OSError:
                pass

        def quit(self) -> None:
            Gtk.main_quit()

    TrayApp()
    try:
        gi.require_version("GLibUnix", "2.0")
        from gi.repository import GLibUnix
        signal_add = GLibUnix.signal_add
    except (ImportError, ValueError):
        signal_add = GLib.unix_signal_add
    for signal in (2, 15):  # SIGINT, SIGTERM
        signal_add(GLib.PRIORITY_DEFAULT, signal, lambda: Gtk.main_quit() or False)
    Gtk.main()
    return 0


def main() -> int:
    if "--version" in sys.argv[1:]:
        print(f"squire-tray {build.full_version()}")
        return 0
    lock = single_instance_lock()
    if lock is None:
        print("Squire is already running.", file=sys.stderr)
        return 0
    if DEBUG:   # which core reads (squirelib/rust.py): the Rust one unless SQUIRE_CORE=python or its module is missing
        print(f"squire {build.full_version()}: core {rust.name()}" + (f" ({rust.why_not})" if rust.why_not else ""), file=sys.stderr)
    return run()


if __name__ == "__main__":
    sys.exit(main())
