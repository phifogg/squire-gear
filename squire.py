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
__version__ = "0.5.0"

import argparse
import json
import subprocess  # noqa: F401  (tests patch squire.subprocess.run for the BlueZ call)
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))   # squirelib/ sits next to squire.py (repo and installs)
# squire.py is the CLI. The code lives in squirelib/: core (device models, capabilities, sessions, reads and
# apply_change), settings, bluetooth, writes (set_*), lighting_memory, presets, notify, swiftbar. The names below are
# re-exported so `import squire` keeps working for the window, the tray and the tests (cleanup step 4b removes them).
from squirelib import capabilities, registry, routes, session, transport  # noqa: E402,F401
from squirelib.session import Battery, WriteResult  # noqa: E402,F401
from squirelib.capabilities import kb_lighting  # noqa: E402,F401
from squirelib.protocol import Exchange, find_echo, is_error, MAX_READS  # noqa: E402,F401
from squirelib.routes import CONNECTION_LABELS, Target, connection_label  # noqa: E402,F401
from squirelib.state import IS_LINUX, state_dir  # noqa: E402,F401
from squirelib.transport import (DRAIN_TIMEOUT_MS, READ_TIMEOUT_MS, HidrawBackend, HidrawDevice,  # noqa: E402,F401
                                 descriptor_collections, device_lock, load_backend)
from squirelib.transport.bluez import bluez_objects  # noqa: E402,F401
from squirelib.settings import (  # noqa: E402,F401
    warning_text, MouseSettings, KeyboardSettings)
from squirelib.core import (  # noqa: E402,F401
    DEVICES, KEYBOARD, MOUSE, _pid, VID, PID_OMNI, PID_FALCHION_RX_LP, PID_KERIS_II_ORIGIN, BLUETOOTH_PIDS,
    HID_INTERFACES, KEYBOARD_QUERY, MOUSE_QUERY, TARGETS, MOUSE_SETTINGS_QUERIES, KEYBOARD_SETTINGS_QUERIES,
    ALLOWED_READS, ALLOWED_COMMANDS, CAPABILITIES, capabilities_of, WRITE_PREFIXES, reply_expected, is_allowed_write,
    BATTERY_LAYOUT, parse, parse_warning, parse_mouse_settings, read_mouse_settings, parse_keyboard_settings,
    read_keyboard_settings, SETTINGS_READERS, SESSIONS, packet, build_packet, exchange, query, enumerate_paths,
    write_verified, target, _read_all, read_all, merge_bluetooth, apply_change)
from squirelib.bluetooth import (  # noqa: E402,F401
    _modalias_pid, parse_bluez_objects, read_bluetooth)
from squirelib.lighting_memory import (  # noqa: E402,F401
    keyboard_light_file, remembered_keyboard_light, KEYBOARD_LIGHT_FILE_VERSION, _keyboard_light_data,
    remember_keyboard_light, keyboard_light_written)
from squirelib.presets import (  # noqa: E402,F401
    KEY_PRESETS_VERSION, KEY_GROUPS, _hue, _blend, builtin_key_presets, all_key_presets, key_presets_file,
    key_presets, _write_key_presets, save_key_preset, delete_key_preset, key_preset_colours, keyboard_keys_spec)
from squirelib.notify import (  # noqa: E402,F401
    DEFAULT_LOW_WARNING, STATE_FILE, send_notification, _load_state, check_low_battery)
from squirelib.swiftbar import (  # noqa: E402,F401
    SF_ICONS, color_for, label, swiftbar)
from squirelib.writes import (  # noqa: E402,F401
    keyboard_light_commands, keyboard_light_command, _apply, set_led, set_power, set_angle_snapping, set_angle_tuning,
    set_liftoff, set_surface, set_polling, set_dpi, set_active_stage, set_stage_count, set_keyboard_light,
    set_keyboard_keys, set_keyboard_key_colours, keyboard_keys_written, set_keyboard_sleep, set_keyboard_warning)


# --- Capability parameters and builders under the names Squire has always used (window editors, tests) -----------
# They point into the capabilities of the one mouse / keyboard model; cleanup step 4b moves their users to page.caps.
_M, _K = CAPABILITIES[MOUSE.id], CAPABILITIES[KEYBOARD.id]
_rgb = capabilities.rgb
# Mouse LED zones (51 28 zone 00 mode brightness r g b 00 00 00; 50 03 save): capabilities/led_zones.py
_led = _M["led_zones"]
LED_WRITE, SAVE_COMMAND = _led.write_prefix, _led.save
LED_ZONE_INDEX, LED_ZONES = _led.zone_index, _led.zones
LED_WRITE_MODES, LED_MODES = _led.write_modes, _led.modes
led_command, led_matches = _led.command, _led.matches

# Mouse power (51 37 00 00 <power-off code> 00 <warning %>): capabilities/power.py
_power = _M["power"]
POWER_WRITE = _power.write_prefix
POWER_OFF_CODES, POWER_OFF_MINUTES = _power.power_off_codes, _power.power_off_minutes   # minutes (None = never)
LOW_WARNING_LEVELS = _power.warning_levels
power_command = _power.command

# Mouse sensor (51 31 06 angle snapping, 51 31 0b angle tuning): capabilities/sensor.py
_sensor = _M["sensor"]
SENSOR_WRITE = _sensor.write_prefix                       # 51 31 <field> 00 <value lo> <value hi>
ANGLE_SNAPPING_FIELD, ANGLE_TUNING_FIELD = _sensor.snapping_field, _sensor.tuning_field
ANGLE_TUNING_DEGREES = _sensor.tuning_degrees
angle_snapping_command, angle_tuning_command = _sensor.snapping_command, _sensor.tuning_command

# Mouse polling rate (51 31 04 00 <index>): capabilities/polling.py
_polling = _M["polling"]
POLLING_FIELD, POLLING_WRITE_HZ, POLLING_RATES_HZ = _polling.field, _polling.write_hz, _polling.read_rates_hz
polling_command = _polling.command

# Mouse lift-off + surface (51 35): capabilities/surface.py
_surface = _M["surface"]
LIFTOFF_WRITE, NO_SURFACE, LIFTOFF_CODES = _surface.write_prefix, _surface.no_surface, _surface.liftoff_codes
SURFACES, SURFACE_PARAMS = _surface.surfaces, _surface.surface_params
surface_name, liftoff_command, surface_command = _surface.surface_name, _surface.liftoff_command, _surface.surface_command

# Mouse DPI (51 31 <stage> / 09 active stage / 0a stage count): capabilities/dpi.py
_dpi = _M["dpi"]
ACTIVE_STAGE_FIELD, STAGE_COUNT_FIELD = _dpi.active_stage_field, _dpi.stage_count_field
DPI_STAGES, DPI_MIN, DPI_MAX, DPI_STEP = _dpi.stages, _dpi.min, _dpi.max, _dpi.step
dpi_command, active_stage_command, stage_count_command = _dpi.command, _dpi.active_stage_command, _dpi.stage_count_command

# Keyboard lighting (51 2c, 50 55 save): capabilities/kb_lighting.py
_kbl = _K["kb_lighting"]
KEYBOARD_LIGHT_MODES = _kbl.modes                 # 12 00 [9] effect id -> name
KEYBOARD_SAVE_COMMAND, KEYBOARD_LIGHT_WRITE = _kbl.save, _kbl.write_prefix
KEYBOARD_LIGHT_SPEEDS, KEYBOARD_LIGHT_IDS = _kbl.speeds, _kbl.ids
KEYBOARD_OFF, KEYBOARD_OFF_BRIGHTNESS, KEYBOARD_EFFECTS = kb_lighting.OFF, _kbl.off_brightness, _kbl.effects
KEYBOARD_SINGLE_COLOUR, KEYBOARD_OPTION_EFFECTS = kb_lighting.SINGLE_COLOUR, kb_lighting.OPTION_EFFECTS
KEYBOARD_COLOUR_MODES, KEYBOARD_SECOND_COLOUR = _kbl.colour_modes, kb_lighting.SECOND_COLOUR
KEYBOARD_GRADIENT_EFFECTS, KEYBOARD_GRADIENTS = kb_lighting.GRADIENT_EFFECTS, _kbl.gradients
KEYBOARD_GRADIENT_STOPS = _kbl.gradient_stops
KEYBOARD_DIRECTIONS, KEYBOARD_DIRECTION_ALIASES = _kbl.directions, kb_lighting.DIRECTION_ALIASES
KEYBOARD_THICKNESS = _kbl.thickness
KEYBOARD_QUICKSAND_SCALE, KEYBOARD_QUICKSAND_MODES = _kbl.quicksand_scale, _kbl.quicksand_modes
KEYBOARD_COLOURLESS, KEYBOARD_LIGHT_FIELDS = kb_lighting.COLOURLESS, kb_lighting.FIELDS
keyboard_effect_read, keyboard_speed, keyboard_direction = _kbl.effect_read, _kbl.speed, _kbl.direction
keyboard_gradient_stops, keyboard_gradient_name = _kbl.gradient_stops_of, _kbl.gradient_name
keyboard_light_value, keyboard_light_from, keyboard_light_packets = _kbl.value, _kbl.value_from, _kbl.packets

# Keyboard sleep (51 38) and low-battery warning (51 3a): capabilities/kb_sleep.py, kb_warning.py
_kb_sleep, _kb_warning = _K["kb_sleep"], _K["kb_warning"]
KEYBOARD_SLEEP_WRITE, KEYBOARD_WARNING_WRITE = _kb_sleep.write_prefix, _kb_warning.write_prefix
KEYBOARD_SLEEP_CODES, KEYBOARD_SLEEP_MINUTES = _kb_sleep.codes, _kb_sleep.minutes   # minutes (None = never)
KEYBOARD_WARNING_LEVELS = _kb_warning.levels       # 0 = never
keyboard_sleep_command, keyboard_warning_command = _kb_sleep.command, _kb_warning.command

# Keyboard per-key colours (c0 81 -> c0 82, RAM only): capabilities/per_key.py
_per_key = _K["per_key"]
KEYBOARD_DIRECT_WRITE, KEYBOARD_DIRECT_ACK = _per_key.write_prefix, _per_key.ack
KEYBOARD_DIRECT_PER_PACKET, KEYBOARD_DIRECT_KEYS = _per_key.per_packet, _per_key.keys
KEYBOARD_KEY_IDS = _per_key.layouts               # drawing order per layout (iso / ansi)
keyboard_key_ids, keyboard_keys_value, keyboard_direct_packets = _per_key.key_ids, _per_key.keys_value, _per_key.packets

# Keyboard layout (12 12 [5]): capabilities/kb_layout.py
KEYBOARD_LAYOUTS, KEYBOARD_ISO_LAYOUTS = _K["kb_layout"].layouts, _K["kb_layout"].iso_layouts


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
    print(f"  Lift-off:     {s.liftoff}, surface {surface_name(s.surface_id)}{params}")
    for zone in LED_ZONES:
        led = s.leds.get(zone)
        if led:
            print(f"  LED {zone:<6}    {led['mode']}, {led['brightness']} %, {led['color']}")
    power = "never" if s.power_off_minutes is None else f"{s.power_off_minutes} min"
    print(f"  Power:        off after {power}, low-battery warning {s.low_warning} %")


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


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--json", action="store_true", help="JSON output")
    mode.add_argument("--swiftbar", action="store_true", help="SwiftBar/xbar menu bar output")
    mode.add_argument("--list", action="store_true", help="List ASUS HID collections; sends nothing")
    ap.add_argument("--notify", action="store_true",
                    help="Send a desktop notification when a battery reaches the device's low-battery warning level")
    ap.add_argument("--set-led", metavar="ZONE", choices=list(LED_ZONE_INDEX),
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
    ap.add_argument("--set-polling", type=int, choices=sorted(POLLING_WRITE_HZ), metavar="HZ",
                    help="WRITE: polling rate, 125, 250, 500 or 1000 Hz")
    ap.add_argument("--set-surface", metavar="ID",
                    help="WRITE: surface (mouse pad) preset by hex id (see --list-surfaces) or 'none'; keeps the lift-off")
    ap.add_argument("--list-surfaces", action="store_true", help="List the surface presets; sends nothing")
    ap.add_argument("--set-liftoff", choices=list(LIFTOFF_CODES),
                    help="WRITE: lift-off distance, keeps the surface (mouse pad) setting; --dry-run reads it "
                         "and prints the bytes")
    ap.add_argument("--set-kb-light", metavar="EFFECT", choices=KEYBOARD_EFFECTS,
                    help="WRITE: keyboard lighting effect (" + ", ".join(KEYBOARD_EFFECTS) + "); with "
                         "--brightness, --color, --speed and the effect's options (--gradient, --direction, "
                         "--thickness, --color-mode, --color2, --background); only the effect can be read back")
    ap.add_argument("--gradient", metavar="NAME|POS:RRGGBB,...",
                    help="keyboard rainbow / ripple colours: " + ", ".join(KEYBOARD_GRADIENTS) + " (default spectrum)"
                         " or 2-7 stops like 14:ff0000,100:0000ff")
    ap.add_argument("--direction", choices=sorted({d for ds in KEYBOARD_DIRECTIONS.values() for d in ds}
                                                  | set(KEYBOARD_DIRECTION_ALIASES)),
                    help="keyboard rainbow direction (default right = left to right), quicksand down / up")
    ap.add_argument("--thickness", choices=list(KEYBOARD_THICKNESS), help="keyboard rainbow / ripple (default strong)")
    ap.add_argument("--color-mode", choices=sorted(set(KEYBOARD_COLOUR_MODES) | set(KEYBOARD_QUICKSAND_MODES)),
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
                    help="WRITE: keyboard low-battery warning in %% (" + ", ".join(map(str, LOW_WARNING_LEVELS))
                         + ") or never")
    ap.add_argument("--mode", choices=list(LED_WRITE_MODES), default="static")
    ap.add_argument("--brightness", type=int, default=100)
    ap.add_argument("--color", help="#rrggbb: LED colour (default #ffffff), or the DPI stage colour (default: keep)")
    ap.add_argument("--dry-run", action="store_true", help="print the bytes a write would send, send nothing")
    ap.add_argument("--save", action="store_true", help="after a write, store it in the device (mouse 50 03, keyboard 50 55)")
    ap.add_argument("--settings", action="store_true",
                    help="Read the mouse settings (DPI, LEDs, sensor, power); read-only, add --json for JSON")
    ap.add_argument("--keyboard-settings", action="store_true",
                    help="Read the keyboard settings (profile, layout, lighting effect); read-only, add --json")
    ap.add_argument("--debug", action="store_true", help="Print raw replies to stderr")
    ap.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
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
                    keys = {k: "#" + bytes(rgb).hex() for k, rgb in keyboard_keys_value(args.set_kb_keys).items()}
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
            for sid in sorted(SURFACE_PARAMS, key=lambda i: (i == NO_SURFACE, surface_name(i))):
                print(f"  {'none' if sid == NO_SURFACE else f'{sid:02x}'}  {surface_name(sid)}")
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
                    sid = NO_SURFACE if args.set_surface.lower() == "none" else int(args.set_surface, 16)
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
