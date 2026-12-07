"""The settings window: devices on the left, the selected device's page (stage + editor) in the middle and on the
right, the apply bar below the editor. Generic over the pages (pages/): one page per model in devices.json
(the class by its kind), the sidebar lists the devices a read found, a page shows a status when its device cannot
be read, and runs Apply the same way for each: write every change and read it back,
save once with the last saved change and only if all of them matched, stop at the first failure.

Imports GTK: only import it from squire_settings.run(), after unsnap_environment()."""
import sys
import threading
import time

from squirelib import core, firmware, notify
from squirelib.board import read_board
from squirelib.session import WriteResult

from . import common
from .pages import NO_DEVICES, is_present, pick, sidebar_text
from .pages import board as board_page
from .pages.keyboard import KB_ZONE_TITLES, KeyboardPage
from .pages.mouse import MousePage, demo_data
from .widgets import Adw, Gdk, Gio, GLib, Gtk, row, texture

APP_ID = "io.github.phifogg.Squire.Settings"
PAGE_CLASSES = {"mouse": MousePage, "keyboard": KeyboardPage}   # page class per model kind
FIRMWARE = "squire.firmware"   # the sidebar entry below the devices (not a model id)
BOARD = "squire.board"         # the ASUS motherboard, listed after the devices (read-only, not a model id)

CSS = """
.squire-stage { background: alpha(@view_fg_color, 0.03); }
.squire-hotspot { min-width: 0; min-height: 0; padding: 0; background: transparent; box-shadow: none;
  border: 2px dashed alpha(@view_fg_color, 0.45); border-radius: 12px; }
.squire-hotspot:hover { background: alpha(@accent_bg_color, 0.12); }
.squire-hotspot.selected { border: 2px solid @accent_bg_color; background: alpha(@accent_bg_color, 0.16); }
.squire-callout { padding: 8px 10px; border-radius: 8px; }
.squire-callout.selected { outline: 2px solid @accent_bg_color; outline-offset: -2px; }
.squire-line { min-height: 0; border-top: 1px dashed alpha(@view_fg_color, 0.45); }
.squire-line.selected { border-top: 1px solid @accent_bg_color; }
/* the keyboard: a large hotspot over all keys gets only an outline, no tint (a tint would look like an LED colour) */
.squire-hotspot.outline-only.selected, .squire-hotspot.outline-only:hover { background: transparent; }
.squire-vline { min-width: 0; border-left: 1px dashed alpha(@view_fg_color, 0.45); }
.squire-vline.selected { border-left: 1px solid @accent_bg_color; }
.squire-bytes { font-family: monospace; font-size: 0.9em; }
"""


class Window(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Squire", default_width=1320, default_height=800)
        # one page per model, in devices.json order; keyed by the model id
        self.pages = {m.id: PAGE_CLASSES[m.kind](self, m) for m in core.DEVICES.devices if m.kind in PAGE_CLASSES}
        self.batteries: dict = {}
        self.board = None              # the ASUS motherboard from DMI (squirelib.board), display only
        self.device = None             # model id of the page shown; None = no device found (or not read yet)
        self.rebuilding = False
        self.loading = False
        self.applying = False
        self.apply_label = None
        self.checking_firmware = False
        self.firmware_error = None
        # "Show bytes" is a developer aid: hidden until Alt is pressed while the window is open (the Mac: Option),
        # then shown until the window closes
        self.bytes_unlocked = False
        keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        keys.connect("key-pressed", self.on_key)
        self.add_controller(keys)

        self.content_view = Adw.ToolbarView()
        header = Adw.HeaderBar()
        # one button, the page's action: read the devices again, or (firmware page) check for new firmware
        self.refresh_button = Gtk.Button(icon_name="view-refresh-symbolic", tooltip_text="Read devices again")
        self.refresh_button.connect("clicked", lambda _: self.check_firmware() if self.device == FIRMWARE
                                    else self.refresh())
        header.pack_start(self.refresh_button)
        self.content_view.add_top_bar(header)
        self.banner = Adw.Banner(title="Nothing is sent until you click Apply.", revealed=False)   # per page
        self.content_view.add_top_bar(self.banner)
        split = Adw.NavigationSplitView(min_sidebar_width=240, max_sidebar_width=280)
        split.set_sidebar(self.build_sidebar())
        split.set_content(Adw.NavigationPage(title="Settings", child=self.content_view))
        self.toasts = Adw.ToastOverlay(child=split)
        self.set_content(self.toasts)
        self.show_status("Reading your devices…", "Squire reads the current settings. This takes about a second.",
                         spinner=True)
        self.refresh()

    def page(self):
        return self.pages.get(self.device)

    def page_of_kind(self, kind):
        return next(p for p in self.pages.values() if p.model.kind == kind)

    # sidebar -----------------------------------------------------------------------------------------------
    def build_sidebar(self):
        """Filled by update_sidebar() after each read: only the devices found."""
        self.device_list = Gtk.ListBox(css_classes=["navigation-sidebar"])
        self.device_list.connect("row-selected", self.on_device)
        self.device_rows = {}
        # "Firmware updates" pinned to the bottom, below a separator: stays put while the devices are read in
        self.firmware_list = Gtk.ListBox(css_classes=["navigation-sidebar"])
        self.firmware_list.append(self.firmware_row())
        self.firmware_list.connect("row-selected", self.on_device)
        column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        column.append(Gtk.ScrolledWindow(child=self.device_list, vexpand=True,
                                         hscrollbar_policy=Gtk.PolicyType.NEVER))
        column.append(Gtk.Separator())
        column.append(self.firmware_list)
        toolbar = Adw.ToolbarView()
        toolbar.add_top_bar(Adw.HeaderBar(show_title=True))
        toolbar.set_content(column)
        return Adw.NavigationPage(title="Devices", child=toolbar)

    def on_device(self, box, r):
        if r is None or self.rebuilding:
            return
        self.rebuilding = True   # one selection across both lists
        (self.device_list if box is self.firmware_list else self.firmware_list).unselect_all()
        self.rebuilding = False
        self.device = r.device
        self.render()

    def on_key(self, _controller, keyval, _code, _state):
        if keyval in (Gdk.KEY_Alt_L, Gdk.KEY_Alt_R) and not self.bytes_unlocked:
            self.bytes_unlocked = True
            if getattr(self, "bytes_toggle", None) is not None:
                self.bytes_toggle.set_visible(True)
        return False   # Alt still reaches GTK (mnemonics)

    def firmware_row(self):
        r = Adw.ActionRow(title="Firmware updates", subtitle="Newest firmware from ASUS")
        r.add_prefix(Gtk.Image(icon_name="software-update-available-symbolic"))
        r.device = FIRMWARE
        return r

    def listed(self) -> list:
        return [device for device, page in self.pages.items() if is_present(page.battery, page.data)]

    def update_sidebar(self):
        """One row per device found, in devices.json order; keeps the selection while that device is listed."""
        listed = self.listed()
        if self.device not in (FIRMWARE, BOARD) or (self.device == BOARD and self.board is None):
            self.device = pick(listed, self.device)
        self.rebuilding = True
        self.device_list.remove_all()
        self.device_rows = {}
        for device in listed:
            page = self.pages[device]
            r = Adw.ActionRow(title=page.title, subtitle=sidebar_text(page.battery))
            r.add_prefix(Gtk.Image(icon_name=page.icon))
            r.device = device
            self.device_list.append(r)
            self.device_rows[device] = r
        if not listed:
            self.device_list.append(Gtk.ListBoxRow(child=Gtk.Label(
                label="No devices found", css_classes=["dim-label"], margin_top=12, margin_bottom=12),
                activatable=False, selectable=False))
        if self.board is not None:
            r = Adw.ActionRow(title=self.board.model, subtitle=board_page.TITLE, use_markup=False)
            r.add_prefix(Gtk.Image(icon_name="application-x-firmware-symbolic"))
            r.device = BOARD
            self.device_list.append(r)
            self.device_rows[BOARD] = r
        if self.device == FIRMWARE:
            self.firmware_list.select_row(self.firmware_list.get_row_at_index(0))
        elif self.device in self.device_rows:
            self.device_list.select_row(self.device_rows[self.device])
        self.rebuilding = False

    # reading -----------------------------------------------------------------------------------------------
    def refresh(self):
        if self.loading or self.applying:
            return
        self.loading = True
        self.refresh_button.set_sensitive(False)

        pages = dict(self.pages)

        def worker():
            try:
                batteries = demo_data()[0] if common.DEMO else {b.device: b for b in core.read_all()}
            except Exception as error:  # keep the window alive whatever the device does
                print(f"squire-settings: battery read failed: {error}", file=sys.stderr)
                batteries = {}
            data = {}
            for device, page in pages.items():
                try:
                    data[device] = page.read()
                except Exception as error:
                    print(f"squire-settings: {page.noun} read failed: {error}", file=sys.stderr)
                    data[device] = page.error_data()
            try:
                board = board_page.demo_board() if common.DEMO else read_board()
            except Exception as error:
                print(f"squire-settings: board read failed: {error}", file=sys.stderr)
                board = None
            GLib.idle_add(self.loaded, batteries, data, board)

        threading.Thread(target=worker, name="squire-read", daemon=True).start()

    def update_refresh_button(self):
        """The top bar button follows the page: Check for new firmware there, Read devices again elsewhere."""
        firmware_page = self.device == FIRMWARE
        self.refresh_button.set_tooltip_text("Check for new firmware" if firmware_page else "Read devices again")
        self.refresh_button.set_sensitive(not self.checking_firmware if firmware_page
                                          else not (self.loading or self.applying))

    def loaded(self, batteries, data, board=None):
        self.loading = False
        self.refresh_button.set_sensitive(True)
        self.batteries = batteries
        self.board = board
        for device, page in self.pages.items():
            page.load(data[device])
        self.update_sidebar()
        self.render()
        if common.SCREENSHOT:
            GLib.timeout_add(800, self.capture)
        return False

    def capture(self):
        """--screenshot PATH [ZONE] [edit ...] [nobytes]: save the window as PNG and quit (development aid)."""
        path, zone = common.SCREENSHOT[0], (common.SCREENSHOT[1:] or [None])[0]
        flags = common.SCREENSHOT[2:]
        if zone == "firmware":           # the firmware page (last check from the firmware state)
            if self.device != FIRMWARE:
                self.firmware_list.select_row(self.firmware_list.get_row_at_index(0))
                GLib.timeout_add(400, self.capture)
                return False
            zone = None
        if zone == "board":              # the motherboard page (--demo: the sample board)
            if self.device != BOARD:
                self.device_list.select_row(self.device_rows[BOARD])
                GLib.timeout_add(400, self.capture)
                return False
            zone = None
        mouse, keyboard = self.page_of_kind("mouse"), self.page_of_kind("keyboard")
        if zone and zone not in KB_ZONE_TITLES and zone != "keyboard" and self.device != mouse.model.id:
            self.device_list.select_row(self.device_rows[mouse.model.id])     # a mouse zone
            GLib.timeout_add(400, self.capture)
            return False
        if zone in KB_ZONE_TITLES:       # a keyboard zone: kb_light, kb_profile, kb_layout, kb_power
            if keyboard.selected != zone:
                keyboard.selected = zone
                self.render()
                GLib.timeout_add(400, self.capture)     # let the new page lay out before the snapshot
                return False
            zone = "keyboard"
        if zone == "keyboard" and self.device != keyboard.model.id:
            self.device_list.select_row(self.device_rows[keyboard.model.id])
            GLib.timeout_add(400, self.capture)
            return False
        if zone == "keyboard" and keyboard.demo_edit(flags):                       # not sent
            self.render()
            self.bytes_toggle.set_active(not {"perkey", "nobytes"} & set(flags))   # per-key: show the editor rows
            GLib.timeout_add(600, self.capture)
            return False
        if zone and zone != "keyboard" and zone != mouse.selected:
            mouse.select(zone)
            GLib.timeout_add(400, self.capture)
            return False
        if mouse.demo_edit(zone, flags):                                             # not sent
            self.render()
            self.bytes_toggle.set_active(True)
            GLib.timeout_add(600, self.capture)
            return False
        w, h = self.get_width(), self.get_height()
        snapshot = Gtk.Snapshot()
        Gtk.WidgetPaintable.new(self).snapshot(snapshot, w, h)
        self.get_renderer().render_texture(snapshot.to_node(), None).save_to_png(path)
        print(f"saved {path}", file=sys.stderr)
        self.get_application().quit()
        return False

    # content -----------------------------------------------------------------------------------------------
    def show_status(self, title, description, icon="input-mouse-symbolic", spinner=False):
        page = Adw.StatusPage(title=title, description=description)
        if spinner:
            page.set_paintable(Adw.SpinnerPaintable.new(page))
        else:
            page.set_icon_name(icon)
        self.content_view.set_content(page)

    def render(self):
        self.update_refresh_button()
        if self.device == FIRMWARE:
            self.banner.set_revealed(False)
            self.content_view.set_content(self.build_firmware_page())
            return
        if self.device == BOARD and self.board is not None:
            self.banner.set_revealed(True)
            self.banner.set_title(board_page.BANNER)
            self.content_view.set_content(self.build_board_page(self.board))
            return
        page = self.page()
        if page is None:
            if not self.loading:
                self.banner.set_revealed(False)          # nothing to apply
                self.show_status(*NO_DEVICES)
            return
        self.banner.set_revealed(True)
        self.banner.set_title(page.banner)
        data = page.data
        if data is None:
            return
        if data.status != "ok":
            # no settings over Bluetooth (no vendor HID collection there), but the device is connected: say so
            # instead of "not found" / "asleep"
            bluetooth = common.bluetooth_status(page.battery, page.noun)
            if bluetooth:
                self.banner.set_title("Connected over Bluetooth: battery level only, no settings.")
            title, text = bluetooth or page.status_texts.get(
                data.status, (f"Could not read the {page.noun}", data.status))
            self.show_status(title, text, icon=page.icon)
            return
        page.value_labels = {}
        body = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        stage_scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.AUTOMATIC,
                                          vscrollbar_policy=Gtk.PolicyType.AUTOMATIC, hexpand=True)
        stage = page.build_stage()
        stage.set_halign(Gtk.Align.CENTER)
        stage_scroll.set_child(stage)
        stage_scroll.add_css_class("squire-stage")
        body.append(stage_scroll)
        body.append(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL))
        column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, hexpand=False)
        column.set_size_request(360, -1)
        inspector = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER, vexpand=True)
        inspector.set_child(page.build_inspector())
        column.append(inspector)
        column.append(Gtk.Separator())
        column.append(self.build_apply_bar())
        body.append(column)
        self.content_view.set_content(body)
        self.update_preview()

    # motherboard -------------------------------------------------------------------------------------------
    def build_board_page(self, board):
        """Name, drawing and vendor (the BIOS version is on the firmware page); a link to OpenRGB for the board's
        lighting and sensors."""
        page = Adw.StatusPage(title=board.model, description=board_page.DESCRIPTION)
        page.set_paintable(texture(board_page.board_svg()))
        group = Adw.PreferencesGroup(margin_start=12, margin_end=12, margin_top=8)
        group.add(row("Board vendor", board.vendor))
        hint = Adw.ActionRow(title="Lighting and sensors", subtitle="OpenRGB supports many ASUS boards",
                             use_markup=False)
        hint.add_suffix(Gtk.LinkButton(uri=board_page.OPENRGB, label="openrgb.org", valign=Gtk.Align.CENTER))
        group.add(hint)
        page.set_child(Adw.Clamp(maximum_size=460, child=group))
        return page

    # firmware ----------------------------------------------------------------------------------------------
    def build_firmware_page(self):
        """The daily switch (off by default), the last result and the versions; the header bar button checks. The tray runs the daily
        check and notifies; both read the switch from the firmware state."""
        state = firmware.load_state()
        prefs = Adw.PreferencesPage()
        check = Adw.PreferencesGroup(
            title="Firmware updates",
            description="Squire asks ASUS Gear Link (gearlink.asus.com) for the newest firmware of each device. "
                        "It sends the device's USB product id, nothing else.")
        daily = Adw.SwitchRow(title="Check daily", subtitle="Notifies once per new version", active=firmware.daily(state))
        daily.connect("notify::active", lambda row, _: firmware.set_daily(row.get_active()))
        check.add(daily)
        # the last result; "Check for new firmware" is the header bar button on this page
        now = Adw.ActionRow(title="Checking…" if self.checking_firmware else firmware.status_line(state),
                            subtitle=self.firmware_error or "")
        if self.checking_firmware:
            now.add_suffix(Adw.Spinner())
        check.add(now)
        prefs.add(check)

        versions = Adw.PreferencesGroup(title="Versions",
                                        description=firmware.HOW_TO_UPDATE + " Squire does not install firmware.")
        installed = {d: getattr(p.data, "firmware", None) for d, p in self.pages.items() if p.data is not None}
        rows = firmware.page_rows(core.DEVICES.devices, state, installed)
        if self.board is not None:
            rows.append(board_page.firmware_row(self.board))   # the motherboard's BIOS, display only
        versions.add(self.firmware_table(rows))
        prefs.add(versions)
        return prefs

    # icon and style per firmware.status kind: green check, yellow "updated elsewhere", accent "update available"
    FIRMWARE_ICONS = {firmware.OK: ("emblem-ok-symbolic", "success"),
                      firmware.NEWER: ("dialog-information-symbolic", "warning"),
                      firmware.UPDATE: ("software-update-available-symbolic", "accent"),
                      firmware.UNKNOWN: ("content-loading-symbolic", "dim-label")}

    def firmware_table(self, rows):
        """Device | Installed | Published | Status, the versions in their own columns."""
        grid = Gtk.Grid(column_spacing=24, row_spacing=10, margin_top=12, margin_bottom=12, margin_start=14,
                        margin_end=14)
        for col, title in enumerate(("Device", "Installed", "Published", "Status")):
            grid.attach(Gtk.Label(label=title, xalign=0, css_classes=["caption-heading", "dim-label"]), col, 0, 1, 1)
        for i, (name, mine, published, kind, text) in enumerate(rows, start=1):
            grid.attach(Gtk.Label(label=name, xalign=0, hexpand=True), 0, i, 1, 1)
            grid.attach(Gtk.Label(label=mine, xalign=0, css_classes=["numeric"]), 1, i, 1, 1)
            grid.attach(Gtk.Label(label=published, xalign=0, css_classes=["numeric"]), 2, i, 1, 1)
            icon, style = self.FIRMWARE_ICONS[kind]
            cell = Gtk.Box(spacing=6)
            cell.append(Gtk.Image(icon_name=icon, css_classes=[style]))
            cell.append(Gtk.Label(label=text, xalign=0, css_classes=[style] if kind != firmware.OK else []))
            grid.attach(cell, 3, i, 1, 1)
        return Gtk.Frame(child=grid, css_classes=["view"])

    def check_firmware(self):
        """Check for new firmware: the same check as the tray's daily one, in this process (device_lock serialises them)."""
        if self.checking_firmware:
            return
        self.checking_firmware, self.firmware_error = True, None
        self.render()
        receivers = {rid: r["name"] for rid, r in core.DEVICES.receivers.items()}

        def worker():
            fresh, error = [], None
            try:
                _, fresh = firmware.run(core.DEVICES.devices, receivers, core.SESSIONS.read_settings, time.time())
            except Exception as e:  # network, server or device: show it on the page
                error = f"Check failed: {e}"
            GLib.idle_add(self.firmware_done, fresh, error)

        threading.Thread(target=worker, name="squire-firmware", daemon=True).start()

    def firmware_done(self, fresh, error):
        self.checking_firmware, self.firmware_error = False, error
        for c in fresh:   # marked as notified: the tray will not notify these again
            notify.send_notification(*firmware.notice(c))
        if self.device == FIRMWARE:
            self.render()
        return False

    # apply bar ---------------------------------------------------------------------------------------------
    def build_apply_bar(self):
        bar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8, margin_top=12, margin_bottom=12,
                      margin_start=12, margin_end=12)
        self.apply_label = Gtk.Label(xalign=0, wrap=True, max_width_chars=40, css_classes=["dim-label", "caption"])
        bar.append(self.apply_label)
        buttons = Gtk.Box(spacing=8)
        self.bytes_toggle = Gtk.ToggleButton(label="Show bytes", visible=self.bytes_unlocked,
                                             tooltip_text="The packets Apply will send")
        # hidden unless unlocked (Alt); stays visible while on, so it can be turned off again
        self.bytes_toggle.connect("notify::active", lambda b, _: b.get_active() and b.set_visible(True))
        buttons.append(self.bytes_toggle)
        buttons.append(Gtk.Box(hexpand=True))
        self.revert_button = Gtk.Button(label="Revert")
        self.revert_button.connect("clicked", lambda _b: self.revert())
        self.apply_button = Gtk.Button(label="Apply", css_classes=["suggested-action"])
        self.apply_button.connect("clicked", lambda _b: self.apply_changes())
        buttons.append(self.revert_button)
        buttons.append(self.apply_button)
        bar.append(buttons)
        self.bytes_label = Gtk.Label(xalign=0, selectable=True, wrap=True, max_width_chars=40,
                                     css_classes=["squire-bytes"])
        revealer = Gtk.Revealer(child=self.bytes_label)
        self.bytes_toggle.bind_property("active", revealer, "reveal-child")
        bar.append(revealer)
        return bar

    def update_preview(self):
        """After an edit: the page's drawing and cards, then the apply bar (status, buttons, planned bytes)."""
        page = self.page()
        if page is None or page.data is None or page.data.status != "ok":
            return
        page.update_preview()
        if self.apply_label is not None:
            dirty = bool(page.changes())
            self.apply_label.set_label("Applying…" if self.applying else page.apply_status())
            self.apply_button.set_sensitive(dirty and not self.applying)
            self.revert_button.set_sensitive(dirty and not self.applying)
            lines = page.planned_packets()
            self.bytes_label.set_label("\n".join(lines) if lines else "Nothing to send.")

    def revert(self):
        if self.page() is not None:
            self.page().revert()
        self.render()

    # Apply -------------------------------------------------------------------------------------------------
    def apply_changes(self):
        page = self.page()
        keys = page.changes() if page is not None and page.data else []
        if self.applying or not keys:
            return
        self.applying = True
        self.refresh_button.set_sensitive(False)
        self.update_preview()
        work = {key: page.pending[key] for key in keys}
        saved_keys = page.saved_changes(work)

        def worker():
            # write each change, save once with the last saved one, and only if all of them matched; stop at the
            # first failure (nothing more is written and nothing is saved). Unsaved changes (per-key colours) go
            # after the saved ones.
            results = {}
            for key in keys:
                if common.DEMO:   # demo: nothing is sent
                    results[key] = WriteResult("ok", saved=key in saved_keys, message="demo")
                    continue
                try:
                    results[key] = page.write(key, work[key], save=bool(saved_keys) and key == saved_keys[-1])
                except Exception as error:  # keep the window alive
                    results[key] = WriteResult("error", message=str(error))
                if results[key].status != "ok":
                    break
            saved = all(key in results and results[key].status == "ok" for key in saved_keys) \
                and (not saved_keys or results[saved_keys[-1]].saved)
            for key, r in results.items():
                if key in saved_keys:
                    r.saved = saved
            GLib.idle_add(self.apply_done, page, results, work)

        threading.Thread(target=worker, name="squire-write", daemon=True).start()

    def apply_done(self, page, results, work):
        self.applying = False
        self.refresh_button.set_sensitive(True)
        failed = [(key, result) for key, result in results.items() if not page.accept(key, work[key], result)]
        if failed:
            texts = page.failure_texts
            body = "\n".join(f"{page.change_title(k)}: {texts.get(r.status, r.status + ' ' + r.message)}"
                             + (f" ({r.message})" if r.status == "ok" and r.message else "")
                             for k, r in failed)
            dialog = Adw.AlertDialog(heading="Not applied", body=body)
            dialog.add_response("ok", "OK")
            dialog.present(self)
        else:
            self.toasts.add_toast(Adw.Toast(title=page.success_title(work)
                                            + (" (demo, nothing sent)" if common.DEMO else "")))
        self.render()
        return False


class App(Adw.Application):
    def __init__(self):
        # single instance, except for --screenshot runs, which must not just raise an open window
        super().__init__(application_id=APP_ID,
                         flags=Gio.ApplicationFlags.NON_UNIQUE if common.SCREENSHOT
                         else Gio.ApplicationFlags.DEFAULT_FLAGS)
        self.window = None

    def do_startup(self):
        Adw.Application.do_startup(self)
        provider = Gtk.CssProvider()
        provider.load_from_string(CSS)
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), provider,
                                                  Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

    def do_activate(self):
        if self.window is None:
            Gtk.Window.set_default_icon_name("squire-gear")   # X11; Wayland takes it from the .desktop entry
            self.window = Window(self)
        self.window.present()
