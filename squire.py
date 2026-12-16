#!/usr/bin/env python3
"""Squire: battery monitor and mouse settings for ASUS ROG Falchion RX Low Profile + Keris II Origin (macOS, Linux).

Battery display and --settings only send *get* requests (keyboard 12 01, mouse 12 07 and the settings reads).
Writes only on an explicit --set-... (+ --save) or Apply in the settings window, only from the device's own
allowlist (is_allowed_write(command, device)), each read back before it is saved. It never touches firmware or switches profiles.

Protocol facts (byte positions relative to the echoed command, i.e. without report ID):
  keyboard  12 01 -> [10] battery %, [5] battery % (copy), [8] charging, [9] low-battery warning %
  mouse     12 07 -> [4]  battery %, [9] charging, [6] low-battery warning %
  error reply: ff aa (device asleep / command not supported)
Source: G-Helper (GPL-3.0) app/Peripherals/{Keyboard,Mouse}; facts only, no code copied.

Backends: hidapi on macOS; on Linux /dev/hidraw* directly (standard library only), because Ubuntu's hidapi
package uses libusb, which reports no usage pages and would have to detach kernel drivers.
"""
__version__ = "0.8.0"

import argparse
import json
import sys
import time
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))   # squirelib/ sits next to squire.py (repo and installs)

# squire.py is the command line; the code lives in squirelib/ (core: device models, capabilities, sessions, reads;
# writes: the set_* calls; bluetooth, presets, notify, swiftbar). The CLI talks to the one mouse and keyboard model
# devices.json has (core.MOUSE / core.KEYBOARD).
from squirelib.bluetooth import read_bluetooth  # noqa: E402
from squirelib.board import read_board  # noqa: E402
from squirelib.build import full_version  # noqa: E402
from squirelib.capabilities import kb_lighting  # noqa: E402
from squirelib.core import (  # noqa: E402
    BLUETOOTH_PIDS, CAPABILITIES, DEVICES, KEYBOARD, MOUSE, SESSIONS, VID, read_all, read_keyboard_settings,
    read_mouse_settings, read_settings)
from squirelib import firmware  # noqa: E402
from squirelib.notify import check_low_battery  # noqa: E402
from squirelib.presets import builtin_key_presets, delete_key_preset, key_presets, save_key_preset  # noqa: E402
from squirelib.settings import KeyboardSettings, MouseSettings, warning_text  # noqa: E402
from squirelib.swiftbar import label, swiftbar  # noqa: E402
from squirelib.transport import load_backend  # noqa: E402
from squirelib.writes import (  # noqa: E402
    set_active_stage, set_angle_snapping, set_angle_tuning, set_dpi, set_keyboard_keys, set_keyboard_light,
    set_keyboard_sleep, set_keyboard_warning, set_led, set_liftoff, set_polling, set_power, set_stage_count,
    set_surface)

_M, _K = CAPABILITIES[MOUSE.id], CAPABILITIES[KEYBOARD.id]   # the CLI's mouse and keyboard
_led, _surface, _kbl = _M["led_zones"], _M["surface"], _K["kb_lighting"]



def print_keyboard_settings(s: KeyboardSettings) -> None:
    if s.status != "ok":
        print(f"{s.name}: {s.status}")
        return
    firmware = f", firmware {s.firmware}" if s.firmware else ""
    receiver = f", receiver {s.receiver_firmware}" if s.receiver_firmware else ""
    print(f"{s.name} ({s.connection}){firmware}{receiver}, profile {s.profile}")
    layout = s.layout or f"unknown id {s.layout_id}"
    print(f"  Layout:       {layout}{' (ISO)' if s.iso else ''}")
    print(f"  Lighting:     {s.light_mode} (the colour cannot be read)")
    sleep = "never sleeps" if s.sleep_minutes is None else f"sleep after {s.sleep_minutes} min"
    print(f"  Power:        {sleep}, low-battery warning {warning_text(s.low_warning)}")


def print_mouse_settings(s: MouseSettings) -> None:
    if s.status != "ok":
        print(f"{s.name}: {s.status}")
        return
    stages = ", ".join(f"{'*' if s.dpi_stage == i + 1 else ''}{d}" for i, d in enumerate(s.dpi))
    receiver = f", receiver {s.receiver_firmware}" if s.receiver_firmware else ""
    print(f"{s.name} ({s.connection}), firmware {s.firmware}{receiver}, profile {s.profile}")
    print(f"  DPI stages:   {stages}   (* = active)")
    if s.dpi_xy:
        print(f"  DPI X/Y:      {', '.join(f'{x}/{y}' for x, y in s.dpi_xy)}")
    if s.dpi_colors:
        print(f"  DPI colors:   {', '.join(s.dpi_colors)}")
    debounce = f"{s.debounce_ms} ms" if s.debounce_ms else f"index {s.debounce_index}"
    print(f"  DPI button:   cycles through {s.dpi_stage_count} stages")
    print(f"  Polling rate: {s.polling_hz} Hz (raw 0x{s.polling_raw or 0:02x})   debounce {debounce}")
    print(f"  Angle:        snapping {'on' if s.angle_snapping else 'off'}, tuning {s.angle_tuning}°")
    params = f" ({s.surface_params})" if s.surface_params else ""
    print(f"  Lift-off:     {s.liftoff}, surface {_surface.surface_name(s.surface_id)}{params}")
    for zone in _led.zones:
        led = s.leds.get(zone)
        if led:
            print(f"  LED {zone:<6}    {led['mode']}, {led['brightness']} %, {led['color']}")
    power = "never" if s.power_off_minutes is None else f"{s.power_off_minutes} min"
    print(f"  Power:        off after {power}, low-battery warning {s.low_warning} %")


def check_firmware(debug: bool = False, as_json: bool = False) -> int:
    """--check-firmware: the installed versions (settings reads) against ASUS Gear Link. Asks the server only here."""
    receivers = {rid: r["name"] for rid, r in DEVICES.receivers.items()}
    try:
        checks, _ = firmware.run(DEVICES.devices, receivers, lambda model: read_settings(model, debug),
                                 time.time())
    except (OSError, ValueError) as error:
        print(f"firmware check failed: {error}", file=sys.stderr)
        return 1
    if as_json:
        print(json.dumps([asdict(c) for c in checks], indent=2))
    else:
        covered = {c.device for c in checks}
        for c in checks:
            state = "update available" if c.update else c.note or "up to date"
            print(f"{c.name:<22} installed {firmware.shown(c.installed, '?'):<9} published {firmware.shown(c.published, '-'):<9} {state}")
        for d in DEVICES.devices:
            if d.id not in covered:
                print(f"{d.name:<22} no published source known")
    return 0


def list_devices(hid=None) -> None:
    for info in (hid or load_backend()).enumerate(VID, 0):
        pages = info.get("collections")
        usage = (" collections=" + ",".join(f"{p:04x}:{u:04x}" for p, u in pages) if pages is not None else
                 f" usage_page={info.get('usage_page', 0):04x} usage={info.get('usage', 0):04x}")
        print(f"pid={info['product_id']:04x} iface={info.get('interface_number')}{usage} "
              f"name={info.get('product_string')!r} path={info['path']!r}")
    if hid is None:   # Bluetooth (Linux: what BlueZ already holds; sends nothing to the device)
        for b in read_bluetooth():
            pid = next(p for p, d in BLUETOOTH_PIDS.items() if d == b.device)
            level = f"{b.percent}%" if b.percent is not None else b.status
            print(f"pid={pid:04x} bluetooth battery={level} name={b.name!r} ({b.raw.split()[0]})")
        board = read_board()   # Linux DMI: identity only, nothing is sent
        if board:
            print(f"board: {board.model}  BIOS {board.bios()}  vendor={board.vendor!r}  [display only, not configurable]")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--json", action="store_true", help="JSON output")
    mode.add_argument("--swiftbar", action="store_true", help="SwiftBar/xbar menu bar output")
    mode.add_argument("--list", action="store_true", help="List ASUS HID collections; sends nothing")
    ap.add_argument("--notify", action="store_true",
                    help="Send a desktop notification when a battery reaches the device's low-battery warning level")
    ap.add_argument("--set-led", metavar="ZONE", choices=list(_led.zone_index),
                    help="WRITE: set one LED zone of the mouse (logo, wheel, side); use with --mode, "
                         "--brightness, --color; --dry-run prints the bytes only; --save also stores it")
    ap.add_argument("--set-power", nargs=2, metavar=("OFF", "WARN"),
                    help="WRITE: auto power-off (1, 2, 3, 5, 10 min or never) and low-battery warning "
                         "(10-50 %%), e.g. --set-power 5 20; --dry-run / --save as for --set-led")
    ap.add_argument("--set-angle-snapping", choices=["on", "off"], help="WRITE: angle snapping on or off")
    ap.add_argument("--set-angle-tuning", type=int, metavar="DEG",
                    help="WRITE: angle tuning in degrees, -20..20 in steps of 5")
    ap.add_argument("--set-dpi", nargs=2, type=int, metavar=("STAGE", "DPI"),
                    help="WRITE: DPI of one stage (1-4), X and Y alike, 100-42000 in steps of 50; --color also "
                         "sets the stage colour")
    ap.add_argument("--set-dpi-stage", type=int, metavar="N", help="WRITE: the active DPI stage (1-4)")
    ap.add_argument("--set-dpi-count", type=int, metavar="N", help="WRITE: stages on the DPI button (1-4)")
    ap.add_argument("--set-polling", type=int, choices=sorted(_M["polling"].write_hz), metavar="HZ",
                    help="WRITE: polling rate, 125, 250, 500 or 1000 Hz")
    ap.add_argument("--set-surface", metavar="ID",
                    help="WRITE: surface (mouse pad) preset by hex id (see --list-surfaces) or 'none'; keeps the lift-off")
    ap.add_argument("--list-surfaces", action="store_true", help="List the surface presets; sends nothing")
    ap.add_argument("--set-liftoff", choices=list(_surface.liftoff_codes),
                    help="WRITE: lift-off distance, keeps the surface (mouse pad) setting; --dry-run reads it "
                         "and prints the bytes")
    ap.add_argument("--set-kb-light", metavar="EFFECT", choices=_kbl.effects,
                    help="WRITE: keyboard lighting effect (" + ", ".join(_kbl.effects) + "); with "
                         "--brightness, --color, --speed and the effect's options (--gradient, --direction, "
                         "--thickness, --color-mode, --color2, --background); only the effect can be read back")
    ap.add_argument("--gradient", metavar="NAME|POS:RRGGBB,...",
                    help="keyboard rainbow / ripple colours: " + ", ".join(_kbl.gradients) + " (default spectrum)"
                         " or 2-7 stops like 14:ff0000,100:0000ff")
    ap.add_argument("--direction", choices=sorted({d for ds in _kbl.directions.values() for d in ds}
                                                  | set(kb_lighting.DIRECTION_ALIASES)),
                    help="keyboard rainbow direction (default right = left to right), quicksand down / up")
    ap.add_argument("--thickness", choices=list(_kbl.thickness), help="keyboard rainbow / ripple (default strong)")
    ap.add_argument("--color-mode", choices=sorted(set(_kbl.colour_modes) | set(_kbl.quicksand_modes)),
                    help="keyboard starry night / current / raindrop: single, double, random; quicksand: scale, random")
    ap.add_argument("--color2", help="#rrggbb: second keyboard colour (double / random; default #ff00ff)")
    ap.add_argument("--background", help="#rrggbb or none: keyboard background (starry night, current, raindrop)")
    ap.add_argument("--speed", choices=["fast", "normal", "slow", "none"],
                    help="keyboard effect speed (default: normal, or the effect's only speed)")
    ap.add_argument("--set-kb-keys", metavar="KEY=RRGGBB,...",
                    help="WRITE (test): per-key colours, hex key id = column * 8 + row, rows 1..5 (Esc 01, Q 0a) or all; "
                         "lost at off/on, cannot be saved, nothing read back; @NAME sends a key preset")
    ap.add_argument("--save-kb-preset", metavar="NAME",
                    help="store --set-kb-keys' colours as a key preset in Squire (sends nothing)")
    ap.add_argument("--delete-kb-preset", metavar="NAME", help="delete a key preset (sends nothing)")
    ap.add_argument("--kb-presets", action="store_true", help="list the key presets; sends nothing")
    ap.add_argument("--set-kb-sleep", metavar="MIN", help="WRITE: keyboard sleep after 1, 2, 3, 5, 10 min or never")
    ap.add_argument("--set-kb-warning", metavar="PCT",
                    help="WRITE: keyboard low-battery warning in %% (" + ", ".join(map(str, _M["power"].warning_levels))
                         + ") or never")
    ap.add_argument("--mode", choices=list(_led.write_modes), default="static")
    ap.add_argument("--brightness", type=int, default=100)
    ap.add_argument("--color", help="#rrggbb: LED colour (default #ffffff), or the DPI stage colour (default: keep)")
    ap.add_argument("--dry-run", action="store_true", help="print the bytes a write would send, send nothing")
    ap.add_argument("--save", action="store_true", help="after a write, store it in the device (mouse 50 03, keyboard 50 55)")
    ap.add_argument("--settings", action="store_true",
                    help="Read the mouse settings (DPI, LEDs, sensor, power); read-only, add --json for JSON")
    ap.add_argument("--keyboard-settings", action="store_true",
                    help="Read the keyboard settings (profile, layout, lighting effect); read-only, add --json")
    ap.add_argument("--check-firmware", action="store_true",
                    help="compare the firmware versions with ASUS Gear Link (one web request: the cable pid only)")
    ap.add_argument("--debug", action="store_true", help="Print raw replies to stderr")
    ap.add_argument("--version", action="version", version=f"%(prog)s {full_version()}")
    args = ap.parse_args()
    try:
        if args.list:
            list_devices()
            return 0
        if args.kb_presets or args.save_kb_preset or args.delete_kb_preset:
            try:
                if args.save_kb_preset:
                    if not args.set_kb_keys or args.set_kb_keys.startswith("@"):
                        raise ValueError("--save-kb-preset needs --set-kb-keys KEY=RRGGBB,...")
                    keys = {k: "#" + bytes(rgb).hex() for k, rgb in _K["per_key"].keys_value(args.set_kb_keys).items()}
                    save_key_preset(args.save_kb_preset, keys)
                    print(f"saved key preset {args.save_kb_preset!r} ({len(keys)} keys); nothing sent")
                elif args.delete_kb_preset:
                    if not delete_key_preset(args.delete_kb_preset):
                        raise ValueError(f"no key preset {args.delete_kb_preset!r}")
                    print(f"deleted key preset {args.delete_kb_preset!r}")
                else:
                    for name, keys in key_presets().items():
                        print(f"  {name}  ({len(keys)} keys)")
                    for name in builtin_key_presets():
                        print(f"  {name}  (Squire default)")
            except (ValueError, OSError) as error:
                print(f"refused: {error}", file=sys.stderr)
                return 2
            return 0
        if args.list_surfaces:
            for sid in sorted(_surface.surface_params,
                              key=lambda i: (i == _surface.no_surface, _surface.surface_name(i))):
                print(f"  {'none' if sid == _surface.no_surface else f'{sid:02x}'}  {_surface.surface_name(sid)}")
            return 0
        writes = [w for w in (args.set_led, args.set_power, args.set_angle_snapping,
                              args.set_angle_tuning is not None or None, args.set_liftoff, args.set_polling,
                              args.set_surface, args.set_dpi, args.set_dpi_stage, args.set_dpi_count,
                              args.set_kb_light, args.set_kb_sleep, args.set_kb_warning,
                              args.set_kb_keys) if w]
        if len(writes) > 1:
            print("refused: one write per call", file=sys.stderr)
            return 2
        if writes:
            options = dict(save=args.save, dry_run=args.dry_run, debug=args.debug)
            try:
                if args.set_led:
                    result = set_led(args.set_led, args.mode, args.brightness, args.color or "#ffffff", **options)
                elif args.set_power:
                    off, warn = args.set_power
                    minutes = None if off == "never" else int(off) if off.isdigit() else -1
                    result = set_power(minutes, int(warn) if warn.isdigit() else -1, **options)
                elif args.set_angle_snapping:
                    result = set_angle_snapping(args.set_angle_snapping == "on", **options)
                elif args.set_liftoff:
                    result = set_liftoff(args.set_liftoff, **options)
                elif args.set_dpi:
                    result = set_dpi(*args.set_dpi, color=args.color, **options)
                elif args.set_dpi_stage:
                    result = set_active_stage(args.set_dpi_stage, **options)
                elif args.set_dpi_count:
                    result = set_stage_count(args.set_dpi_count, **options)
                elif args.set_polling:
                    result = set_polling(args.set_polling, **options)
                elif args.set_kb_light:
                    background = None if (args.background or "").lower() in ("", "none") else args.background
                    result = set_keyboard_light(args.set_kb_light, args.brightness, args.color or "#ffffff",
                                                args.speed, args.gradient, args.direction, thickness=args.thickness,
                                                mode=args.color_mode, color2=args.color2, background=background,
                                                **options)
                elif args.set_kb_keys:
                    result = set_keyboard_keys(args.set_kb_keys, **options)
                elif args.set_kb_sleep:
                    off = args.set_kb_sleep
                    result = set_keyboard_sleep(None if off == "never" else int(off) if off.isdigit() else -1, **options)
                elif args.set_kb_warning:
                    warn = args.set_kb_warning.lower()
                    result = set_keyboard_warning(0 if warn == "never" else int(warn) if warn.isdigit() else -1,
                                                  **options)
                elif args.set_surface:
                    sid = _surface.no_surface if args.set_surface.lower() == "none" else int(args.set_surface, 16)
                    result = set_surface(sid, **options)
                else:
                    result = set_angle_tuning(args.set_angle_tuning, **options)
            except ValueError as error:
                print(f"refused: {error}", file=sys.stderr)
                return 2
            if args.json:
                print(json.dumps(asdict(result), indent=2))
            else:
                print(f"{result.status}{': ' + result.message if result.message else ''}")
                for line in result.sent:
                    print(f"  > {line}")
                if result.before is not None:
                    print(f"  before: {result.before}")
                if result.after is not None:
                    print(f"  after:  {result.after}")
                if result.saved:
                    print("  saved (keyboard 50 55)" if args.set_kb_light or args.set_kb_sleep or args.set_kb_warning or args.set_kb_keys
                          else "  saved in the mouse (50 03)")
            if args.save and result.status == "ok" and not result.saved:
                return 1
            return 0 if result.status in ("ok", "dry-run") else 1
        if args.check_firmware:
            return check_firmware(args.debug, args.json)
        if args.keyboard_settings:
            settings = read_keyboard_settings(args.debug)
            if args.json:
                print(json.dumps(asdict(settings), indent=2, ensure_ascii=False))
            else:
                print_keyboard_settings(settings)
            return 0
        if args.settings:
            settings = read_mouse_settings(args.debug)
            if args.json:
                print(json.dumps(asdict(settings), indent=2, ensure_ascii=False))
            else:
                print_mouse_settings(settings)
            return 0
        results = read_all(args.debug)
    except ImportError:
        msg = "Python module 'hid' is missing: pip install hidapi"
        print(f":keyboard: ! | color=red\n---\n{msg}" if args.swiftbar else msg, file=sys.stdout if args.swiftbar else sys.stderr)
        return 0 if args.swiftbar else 1
    if args.notify:
        check_low_battery(results)
    if args.json:
        print(json.dumps([asdict(b) for b in results], indent=2, ensure_ascii=False))
    elif args.swiftbar:
        print(swiftbar(results))
    else:
        if not results:
            print("No ASUS devices found.")
        for b in results:
            print(f"{b.name:<22} {label(b, bolt=False):>5}{' charging' if b.charging else ''}  ({b.connection}, {b.status})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
