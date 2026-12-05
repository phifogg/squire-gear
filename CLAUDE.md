# Squire (squire-gear) – notes for Claude Code

Squire is a lightweight companion for ASUS ROG peripherals: battery level + charging state in the macOS menu bar
(Swift app) and the Linux top bar (Python, AppIndicator; primary target Ubuntu 26.04 / GNOME), plus a settings
window on both that configures the devices (since 0.3). The Python script with a SwiftBar plugin stays as testbed
and alternative on macOS. Public repo: https://github.com/phifogg/squire-gear (MIT, author Daniel Draes).
Private working notes (log, contacts, plans) live in `CLAUDE.local.md` (git-ignored, may be missing).

## Supported hardware
- Keyboard: ASUS ROG Falchion RX Low Profile (wired `0b05:1b04`, Bluetooth `0b05:1b08`)
- Mouse: ASUS ROG Keris II Origin (wired `0b05:1c0c`, Bluetooth `0b05:1c0f`)
- Both via the ROG Omni receiver `0b05:1ace`
- Confirmed on macOS and Linux: Omni, wired and Bluetooth (battery level only), both devices.

## Layout
```
squire.py          the CLI (--json, --swiftbar, --notify, --list, --settings, --keyboard-settings, --check-firmware,
                   --debug, --dry-run, --set-*, --version) + __version__ (release.yml, install.sh, build-packages.sh read it with sed);
                   nothing else: window, tray and tests import from squirelib (the CLI works on core.MOUSE / KEYBOARD)
devices.json       device models: ids, routes, commands + confirmation status, capability parameters + reply offsets
protocol.json      real replies / writes captured from hardware = shared test vectors (Python and Swift tests)
squirelib/         registry.py (loads + checks devices.json, stdlib only; `python3 -m squirelib.registry`)
                   transport/ (hidraw.py, lock.py = device_lock, bluez.py = busctl), protocol.py (frame, echo search,
                   ff aa, exchange), routes.py (Target per route, best_reading = Bluetooth merge), state.py,
                   capabilities/ (one module per devices.json capability: builders, byte check, parser, Change =
                   read-back check), session.py (Sessions: packet() gate, query, read_*, write_verified),
                   core.py (DEVICES, CAPABILITIES, TARGETS, SESSIONS, read_all, read_*_settings, apply_change),
                   settings.py (Mouse/KeyboardSettings), bluetooth.py (BlueZ levels), writes.py (set_* for the CLI),
                   lighting_memory.py (keyboard-lighting.json), presets.py (key presets), notify.py, swiftbar.py,
                   firmware.py (update check against Gear Link; the only module that talks to a server);
                   state.py: state_dir(), SQUIRE_STATE_DIR overrides it (every test module sets it to a temp folder)
test_*.py          unit tests, no hardware (fake HID device; test_devices.py: checker, installers copy every file)
install.sh         macOS: venv + hidapi into ~/Library/Application Support/squire-gear, SwiftBar plugin
                   squire-gear.5m.sh; on Linux hands over to linux/install.sh
linux/             squire_tray.py (AppIndicator + GTK 3: one indicator = one menu, never split per device; label
                   "⌨︎ 78%  🖱︎ 80%" with U+FE0E), squire_settings.py (entry point of the GTK 4 + libadwaita window, own
                   process), settings/ (window.py = sidebar, status pages, apply bar, one Apply flow; pages/ = a page
                   class per kind; editors/ = one per capability; drawings/ = SVG per model id; widgets.py; only
                   widgets.py and window.py import GTK at import time, a test checks it), install.sh,
                   70-squire-gear.rules, build-packages.sh + packaging/nfpm.yaml (one config for .deb + .rpm, arch all)
macos/             SwiftPM package + XcodeGen app project (project.yml)
  Sources/SquireCore   pure logic: DeviceModels (bundled Resources/devices.json, a copy kept equal by tests),
                       Capabilities/ (mirrors squirelib/capabilities), Routes, Protocol, Commands (allowlist),
                       Mouse/KeyboardSettings, SettingsEditing, KeyboardEditing, KeyboardWrites, KeyboardKeys,
                       Bluetooth, LowBattery (Swift Testing, read protocol.json)
  Sources/SquireHID    IOKitTransport, HIDReader (sessions), BluetoothReader (CoreBluetooth, GATT 2A19 only), DeviceLock
  Sources/squire-probe CLI diagnostics (--repeat N, --settings, --keyboard-settings, --bluetooth; read-only)
  App/                 SwiftUI MenuBarExtra app; Settings/ = the settings window like linux/settings/: SettingsWindow
                       (controller, sidebar, status pages, apply bar), SettingsStore (pages, batteries and the
                       device shown keyed by model id), Pages/ (Mouse, Keyboard: view + page state per model id,
                       built from that model's capabilities),
                       Editors/ (one per capability), Drawings/ (per model id; Drawings.swift = registry, --plain),
                       Widgets.swift. Sidebar rules + page zones in SquireCore (SettingsSidebar, PageZones); LED zones
                       are still a fixed Swift enum (logo / wheel / side): another zone name needs a case
  scripts/             build-release.sh (universal, ad-hoc signed zip), make-icon.swift
```

## Commands
```sh
python3 -m unittest -v                         # Python tests, no hardware
cd macos && swift test                         # Swift core tests (macOS only)
cd macos && swift run squire-probe [--settings|--keyboard-settings|--bluetooth|--repeat 60]
Squire.app/Contents/MacOS/Squire --demo --settings          # window with protocol.json captures, sends nothing
Squire.app/Contents/MacOS/Squire --demo --screenshot PATH [ZONE] [edit] [linked]  # PNG and quit (no sidebar in it)
Squire.app/Contents/MacOS/Squire --demo --settings --plain   # plain stage (no drawing) for every model
./install.sh ~/SwiftBar                        # install / update the SwiftBar plugin (macOS)
"$HOME/Library/Application Support/squire-gear/venv/bin/python" ".../squire.py" --list   # macOS: venv, not system python
# Linux (system python3, no hidapi):
python3 squire.py --list | --debug | --settings [--json] | --keyboard-settings [--json]   # read-only
python3 squire.py --check-firmware [--json]    # reads + one request to gearlink.asus.com
python3 linux/squire_tray.py --debug
python3 linux/squire_settings.py [--demo] [--plain] [--screenshot PATH [ZONE]]   # close the installed one first (same app id)
./linux/install.sh [--no-udev] [--no-start]
linux/build-packages.sh deb                    # local .deb -> linux/dist/
```
On Linux only the Python part applies; `macos/` needs macOS + Xcode (CI runs `swift test`).

## Architecture (agreed with the owner 2026-11-26)
Goal: a new device = an entry in devices.json + captures in protocol.json (+ maybe a drawing); code only for a new
capability. Same layers in Python and Swift:
1. **Transport**: moves bytes, lists devices, knows nothing about ASUS (hidraw, hidapi, IOKit, GATT, device_lock).
   The "vendor collections only" and timeout rules live here.
2. **Route**: how one device is reached (transport, PID, interface, report ID). Priority cable, Omni, Bluetooth;
   the Omni is a receiver several routes go through.
3. **Protocol**: ASUS v2 framing once: echo search, provisional `ff aa`, exchange, write_verified, save only on a
   match. Handles multi-chunk writes (each chunk echoed before the next), non-echo acks (`c0 81` -> `c0 82`), and
   reads a write depends on made in the same session right before it (`12 06`, `12 04 03`).
4. **Model = data**: devices.json (checked: stdlib checker in Python, strict Codable in Swift). Commands without
   "confirmed" only run as --dry-run. The model id (`keris-ii-origin`) keys state and UI; `kind` is only for icons
   and wording, so two mice can coexist.
5. **Capabilities = code**: one module per capability (battery, profile, led_zones, dpi, polling, sensor, surface,
   power, kb_profile, kb_layout, kb_lighting, kb_sleep, kb_warning, per_key) with reads, parser, builders, byte
   check, read-back Change. A device's write allowlist = confirmed prefix + the owning capability's `allows()`
   (longest prefix wins: `51 31 04` polling, `51 31 06/0b` sensor, `51 31 00..03/09/0a` dpi).
UI: a page per model, built from one editor per capability plus a drawing per model id; a model without a drawing
gets the plain stage (one card per zone, same editors). The sidebar lists only devices found (incl. asleep, no
access, Bluetooth only), "No devices found" + hint otherwise.

Status: stages 1–3 (devices.json, transport/route/protocol split, capabilities, Swift runtime loading + capability
split) merged in PRs #13–#15. Stage 4 (windows on editors) merged on 2026-11-28: Linux in PR #18 (.deb tested
by the owner on Ubuntu 26.04), macOS in PR #20 (tested on the owner's Mac). Review after stage 4 (2026-11-28): runtime
code still keyed on kind, so two models of a kind would collide. Before stage 5, five cleanup steps (no new bytes, checked
with behaviour snapshots and --demo screenshots), each its own branch + PR:
1. (done, PR #23) Model id as identity (Python): `Target.device`, `Battery.device`, `Sessions` and the capability maps keyed by model
   id (`kind` a field next to it); report IDs and packet lengths only from the `Target`, no route assumed (no Omni
   lookup per device). `--json` shows `device` = model id plus `kind`.
2. (done, PR #24) Pages on capabilities: a page holds `caps = core.capabilities_of(model)` and maps each pending key to one
   `Change` (`mouse_change` / `kb_change`); Show bytes lists `Change.commands(before)` (built on the read with the
   earlier changes applied), Apply runs `core.apply_change(change, model.id)`; no `set_*` / `*_command` in the window.
3. (done, PR #25; chunk repeat PR #26) Echo match length per command in devices.json: optional `"echo"` on a command; default = the whole read (incl.
   the sub-command: `12 03 01` echoes the zone, captures in mouse_settings), 2 bytes of a write; lighting `"echo": 4`
   (command + effect + chunk index). `Device.echo_length()` / `Model.echoLength()`; replaces `read_match()` and the
   chunk rule (Python matched `12 03 xx` on 2 bytes, Swift on 3).
4. (done, PRs #27 + 4b) squire.py down to CLI + `__version__`. 4a: the code moved into squirelib (core, settings,
   bluetooth, writes, lighting_memory, presets, notify, swiftbar). 4b: the re-exports and the old capability constants
   (LED_ZONES, DPI_MAX, KEYBOARD_EFFECTS, ...) are gone. Window helpers take the model's capabilities as their first
   argument (`changes(caps, s, pending)`, `kb_edit_light(caps, k, ...)`, `can_edit_liftoff(caps, s)`; former
   constants are functions: `editable_zones(caps)`, `dpi_keys(caps)`, `kb_effect_choices(caps)`); pages pass
   `page.caps`. A drawing binds to its own model (`drawings/keyboard.py` MODEL). Tests use `MC` / `KC` (the mouse's /
   keyboard's capabilities); protocol.json's builder names map through `BUILDERS` in test_squire.py. Tests that patch
   a function patch it where it lives.
5. (done, PRs #30 + #31) Swift the same. 5a: `Battery.device` / `Target.device` = model id (`Battery.Kind` next to it,
   icons and wording only); `Allowlist.Table` per model id (reads, write prefixes, report IDs from all routes, byte
   check via the model's capabilities); battery reply parsed from the devices.json layout; HIDReader / BluetoothReader
   / `Bluetooth.merge` keyed by model id; `MouseCapabilities.of(id)` / `KeyboardCapabilities.of(id)`, `.bundled` only
   where code picks the one mouse / keyboard. 5b: `MousePageState` / `KeyboardPageState` per model id with its caps;
   SettingsStore keeps pages, batteries and the device shown by model id; editors take tables from `page.caps`;
   `SettingChange` / `KeyboardChange` / SettingsEditing / KeyboardEditing take `caps:`. Still on the bundled keyboard:
   `KeyboardLightMemory` (stored per profile, not per model) and the keyboard drawing.
Then stage 5: a second model as proof, ideally another ASUS mouse on the same protocol (a Reddit user may test; owner
asks then).
Process (owner): merge each stage via PR, no release until the whole refactoring is done. Test each stage on the
.deb: /usr/share/squire-gear has every new file, squire --version / --list / --debug / --settings /
--keyboard-settings, tray + Settings… with both devices; on the Mac swift test, squire-probe, the app.
Checks used so far: behaviour snapshots (allowlist decisions, builders, parses) and --demo screenshots identical
before/after a refactoring step.
Checklist for every new file / folder: linux/install.sh, linux/packaging/nfpm.yaml (one entry per file, a test
checks it), the macOS install.sh (SwiftBar venv folder), `.github/workflows/release.yml` `paths:`. After editing
devices.json: `cp devices.json macos/Sources/SquireCore/Resources/devices.json` (tests fail on a difference).
Swift scope stays pragmatic: no split of SquireCore into separate SwiftPM targets while a Rust core is on the horizon.

## Direction
- Configuration on Linux and macOS (since 0.3, Linux first). Helping falchion-light with PRs stays welcome.
- Settings window, same layout and behaviour on both: devices on the left, the device drawn in the middle (own
  neutral artwork) with clickable zones, settings for the zone on the right, apply bar with Show bytes / Revert /
  Apply. Apply writes each changed zone, reads it back, saves once with the last and only if all matched. Keris LED
  zones: logo, wheel, side (G-Helper's "Underglow"). The DPI button is on the underside: DPI is a chip, no hotspot.
- macOS window: SwiftUI in an AppKit-managed NSWindow (never opens at launch); while open the app is a regular app
  (Dock, Cmd-Tab), on close back to accessory. Colour row = NSColorWell wrapper (LEDColorWell), not ColorPicker
  (that one wrote edits back as clamped sRGB and made the wheel jump).
- Linux window: separate GTK 4 process (GTK 3 tray and GTK 4 cannot share a process); squire.device_lock() (flock in
  XDG_RUNTIME_DIR) serialises tray, window and CLI. Own desktop entry io.github.phifogg.Squire.Settings (= app id);
  started from a VS Code terminal GNOME shows the VS Code icon, test from the app grid.
- Rust (decided 2026-11-13: not now): the core exists twice (Python + Swift), held together by protocol.json and
  devices.json. If it comes: Rust core + CLI (uniffi/swift-bridge into the Swift app; gtk4-rs + ksni on Linux), tested
  against the same vectors; UIs stay native. Cost: re-confirming every behaviour, per-arch Linux packages.
- Windows (decided 2026-11-13: no app): G-Helper covers it. At most a CLI port as capture/compare tool; an app only
  together with Rust.
- Icon: shield with a blade (`swift scripts/make-icon.swift` in `macos/`). No ASUS/ROG marks, fonts or artwork.

## Rules
- **Read-only by default, allowlist per device.** Only commands from devices.json marked confirmed are sent;
  `packet(..., device=...)` / `Packet.build(device:...)` check the device's own reads and writes, and the report ID
  must be the device's (02 keyboard, 03 mouse, none wired). A mouse command never reaches the keyboard and vice versa.
  Writes need `write=True` and `is_allowed_write(command, device)`; tests assert exact bytes; `--dry-run` prints them.
- **Any new command, read or write, is shown to the owner before it is sent**, and only once its bytes are known from
  a source or a capture. Writes only on an explicit click / CLI call, never in the background. Never send `50 02`
  (switch profile). Saves (`50 03` mouse, `50 55` keyboard) only with --save / Apply, and count only when echoed.
  Unsaved changes live in RAM and are lost at off/on.
- Approved reads: keyboard `12 01`, `12 00`, `12 12`; mouse `12 07`, `12 00`, `12 04 00`, `12 04 02`, `12 04 03`,
  `12 03 00..02`, `12 06`.
- Approved + confirmed mouse writes (sources: G-Helper facts, Armoury Crate captures in protocol.json `mouse_writes`):
  - LED zone `51 28 <zone> 00 <mode> <brightness %> <r g b> 00 00 00` (modes 00 static, 01 breathing, 02 cycle,
    04 react, 06 battery, f0 off). No LED speed (byte [11] is ignored by the Keris; AC has none either).
  - Power `51 37 00 00 <power-off> 00 <warning %>` (power-off 00..04 = 1/2/3/5/10 min, ff never; warning 10..50
    step 10; always both; read back 12 07 [5],[6]).
  - Angle snapping `51 31 06 00 <0/1>` (12 04 00 [16]); angle tuning `51 31 0b 00 <lo> <hi>` (signed LE16,
    -20..20 step 5; [18..19]); polling `51 31 04 00 <0..3>` (125/250/500/1000 Hz; [12] low 3 bits).
  - Lift-off / surface `51 35 00 00 <surface id> <lift-off 0/1> 00 <p1 p2 p3>`, surface + params from a 12 06 read
    made right before in the same session; `51 35 ff 00 ff <0/1>` only when that read shows no surface (ff). Only
    surface ids from AC's preset list (squire.SURFACES, params squire.SURFACE_PARAMS); an unknown id is refused
    (could be a custom calibration). Read-back must show the new value and the other one unchanged.
  - DPI `51 31 <stage 0-based> 00 <lo> <hi> <r g b>` (value (DPI-50)/50, X = Y, 100..42000 step 50, 4 stages;
    colour kept from a 12 04 03 read unless chosen; refused for a stage with X != Y), active stage
    `51 31 09 00 <1..count>`, stage count `51 31 0a 00 <1..4>` (12 00 [11] / [18]; never active > count). Squire
    writes only the changed field, never the whole block like AC.
  - Not approved: debounce `51 31 05`, mouse `51 36`, `51 29` (OpenRGB per-LED direct).
- Approved + confirmed keyboard writes (AC captures, protocol.json `keyboard_writes`):
  - Sleep `51 38 00 00 <code>` (12 01 [6]); warning `51 3a 00 00 <%>` (10..50; never = 00; [9]). G-Helper's `51 37`
    is wrong for the Falchion.
  - Lighting `51 2c <effect> 00 <speed> <brightness %> 00 ff ff <r g b>` (read back: effect only, 12 00 [9]; the
    colour is not readable, so it is remembered per profile in state_dir()/keyboard-lighting.json when saved).
    Single-colour layout for static, breathing, cycle, reactive, starry night 06, current 08, raindrop 09 with [6]
    colour mode 00 single / 10 double / 01 random, [12..14] colour 2, [15..17] background. Rainbow 04 / ripple 05:
    three chunks `51 2c <id> 02 <speed> <brightness> 00 <dir> <thickness> <n> <stops>`, `... 01 <stops>`,
    `... 00 <stops>` (stop = pos % + RGB, 2..7 stops ascending; dir 00..08, ripple ff; thickness 00/01/02).
    Quicksand 07: `51 2c 07 01 <speed> <brightness> <mode 00/01> <dir 02/06> ff <3 RGB>` + `51 2c 07 00 <3 RGB>`.
    Off = `51 2c 00 00 ff 04 00 ff ff 00 00 00`. Only AC's speed values (table below). Each chunk echoed before the next.
    Via the Omni the keyboard refuses the last chunk (`ff aa`, no echo) whenever the first lands in the radio link's
    slow slot (~260 ms echo): a multi-chunk write whose chunk gets `ff aa` alone is repeated once in full after 300 ms
    (approved 2026-11-29; measured in protocol.json `keyboard_writes.omni_chunk_timing`: pause, longer wait or
    resending the chunk alone did not help). Never for single packets or per-key colours.
  - Per-key `c0 81 <n> 00` + n x `<key id> <r g b>` (n 1..14, the Omni's 64 bytes), key id = column * 8 + row
    (columns 0..14, rows 1..5; ids in squire.KEYBOARD_KEY_IDS, ISO 69 / ANSI 68 keys). Reply `c0 82 <n> 00`, each
    acked before the next. Stops the effect animation, blocks profile switching, 12 00 [9] keeps the saved effect;
    an effect write ends it. RAM only: `50 55` stores nothing, so Squire refuses --save with it.
- **Bluetooth**: devices paired directly expose HID-over-GATT input collections only (no vendor page, no 12 xx).
  Squire reads only GATT Battery Level (180F / 2A19) of devices the OS already holds connected: never scans, pairs
  or subscribes; no charging flag or warning level. macOS: CBCentralManager (permission prompt) is created only when
  IOKit lists a Bluetooth PID. Linux: BlueZ's `org.bluez.Battery1` via `busctl --json=short call org.bluez /
  org.freedesktop.DBus.ObjectManager GetManagedObjects`, only when a device has no HID value, mapped by Modalias
  `usb:v0B05p1B08` / `p1C0F`. HID values win over Bluetooth. The vendor service FFF0 (FFF1 write, FFF2 / FFF4
  read+notify) is probably the command channel: never send anything there until captured from AC.
- Only open vendor-defined HID collections (usage page >= 0xFF00), never keyboard/mouse input collections. Linux: a
  hidraw node is a whole interface, opened only if *every* top-level collection is vendor-defined (Omni iface 3
  mixes them: skipped; the Bluetooth node is skipped the same way).
- Linux: do not use Ubuntu's `python3-hid` (libusb backend: no usage pages, detaches kernel drivers); use HidrawBackend.
- Linux GUI: the VS Code snap injects GSETTINGS_SCHEMA_DIR etc., which makes GTK 3 abort; keep `unsnap_environment()`.
- hidapi: `read(n, 0)` blocks forever. Always pass a timeout > 0 (tests assert this).
- IOKit: never reuse an IOHIDDevice for more than one query (report callbacks cannot be removed: use-after-free).
  Fresh device from the service per query, never open the manager, free buffers only after the device is released.
  Regression check: `swift run squire-probe --repeat 60` must not crash.
- **Network**: the only request is the firmware check (squirelib/firmware.py, SquireCore Firmware.swift; same
  vectors in protocol.json `firmware`). Only on `--check-firmware`, "Check now", or daily when the user turned
  "Check daily" on (off by default; owner 2026-12-04). Both live on the settings window's "Firmware updates" page
  (sidebar entry below the devices; not in the menu, owner's choice); the window's top bar button is "Read devices
  again" on device pages and "Check for new firmware" there. The daily check runs in the tray / menu bar
  app: a day after the last success, an hour after a failure or an asleep device. Linux keeps the switch in
  state_dir()/firmware.json (window writes, tray reads every tick), the Mac in UserDefaults. Notifies once per
  device and published version. It sends the cable pid and nothing else: no serial, no versions, no user data;
  User-Agent "Squire". Never downloads or applies firmware.
- `ff aa` is provisional (the receiver sometimes sends it before the real reply): "asleep" only if no valid reply
  arrives within the timeout. 0 % and not charging = asleep.
- "Asleep" holds for one physical interface only. The Keris ships with its own Omni (same pid 1ace), so two receivers
  can be plugged in; the unused one answers `ff aa`. Python tries every hidraw node; Swift groups IOKit's entries
  (one per collection, listed in random order) by `LocationID` (SquireCore `CandidateSearch`): asleep ends that
  receiver, not the search.
- G-Helper (GPL-3.0) and OpenRGB (GPL-2.0): protocol facts only, never code. Cite sources in the README.
- Every new real capture goes into `protocol.json` with `expect` values and notes; tests read it.
  `.pcapng` captures stay out of the repo (may contain keystrokes).
- English everywhere: README, code, commits, issues, menu text, installer output.
- `__version__` in squire.py and `MARKETING_VERSION` in macos/project.yml stay equal (release.yml refuses a mismatch).
- Commit, push, tag and release only when the owner asks.

## Protocol
Omni interface 2 = three vendor collections (ff00, ff01, ff02; on Linux one hidraw node, report IDs 1-3). Write 64
bytes: report ID + command, zero-padded; replies carry the report ID at [0]. Wired: write `00 <command>` as 65 bytes;
reply without report ID. Keyboard wired = pid 1b04 iface 1 (ff00), mouse wired = pid 1c0c iface 0 (ff01). IOKit:
unnumbered report = report ID 0 with the leading 00 dropped. Indices below are relative to the echoed command.
Error reply `ff aa` = asleep / unsupported (also on the Omni path while the device is on the cable).

| Device | Query | Reply |
|---|---|---|
| Keyboard (02) | `12 01` | [5] battery %, [6] sleep code, [8] charging (01), [9] warning % (00 = never), [11..12] LE mV (00 00 while charging via Omni) |
| Mouse (03) | `12 07` | [4] battery %, [5] power-off code, [6] warning %, [7..8] LE mV, [9] charging (01) |

Sleep / power-off code 00..04 = 1/2/3/5/10 min, ff never (both devices).
Mouse settings (Keris II Origin; libratbag SETTINGS_V2/LED_V2 + G-Helper, captures in `mouse_settings`):
- `12 00` [10] profile (0-based), [11] active DPI stage (1-based), [18] stage count; firmware build/minor/major at
  [4..6] (cable: mouse; Omni: receiver, mouse at [14..16]).
- `12 04 00` [4..11] DPI (ff ff on this separate-X/Y mouse), [12] polling (low 3 bits; AC shows 1000 Hz for 0x63),
  [14] debounce (n*4+4 ms), [16] angle snapping, [18..19] angle tuning. `12 04 02` X/Y per stage from [4] (LE16,
  DPI = v*50+50). `12 04 03` RGB per stage from [4].
- `12 03 NN` zone (0 logo, 1 wheel, 2 side): [4] mode (0 static, 1 breathing, 2 cycle, 3 rainbow, 4 react, 5 comet,
  6 battery, f0 off), [5] brightness %, [6..8] RGB.
- `12 06` [6] surface id (ff = none), [7] lift-off (0 low, 1 high), [8..10] surface params. AC's 21 presets are in
  protocol.json (01 ROG Sheath, 0b Balteus Qi, most share 1c 34 16). AC resets lift-off to low on a surface change.
Keyboard settings (Falchion RX LP; G-Helper AsusKeyboard.cs, captures in `keyboard_settings`):
- `12 00` [4..6] receiver firmware (cable: keyboard firmware), [9] effect (0 static, 1 breathing, 2 cycle,
  3 reactive, 4 rainbow, 5 ripple, 6 starry night, 7 quicksand, 8 current, 9 raindrop, f1 host-driven; all checked
  against AC), [10] active profile 1-based (G-Helper's "reported == count -> 0" does not apply), [11..13] keyboard
  firmware via the Omni.
- `12 12` [5] factory layout id (25 = CH-DE, ISO).
- No read for the keyboard's LED colour/brightness (`12 03 00` was probed: echoed, no colour).
Keyboard effect speeds (fast/normal/slow, larger = slower; ff for static): breathing 0f/1e/2a, raindrop 0e/14/1b,
reactive 08/0f/16, starry night 0a/0f/19, current 07/0a/0c, colour cycle 12/1f/3e, rainbow 23/3e/55, ripple
50/64/78, quicksand 0c/0f/14. Gradient direction = compass in 45° steps (00 right, 01 down-right, 02 down,
03 down-left, 04 left, 05 up-left, 06 up, 07 up-right, 08 centre outwards). AC: 7 gradient presets (Squire names:
red, blue-red, sunset, lime-cyan, yellow-magenta, pink-purple, spectrum) + custom; `keyboard_writes.capture_4`.
AC's "lighting off" also sends `03 51 36 00 00 01` to the mouse (unknown; Squire does not send it). AC has no
per-key mode. Sources: G-Helper `app/Peripherals/{Keyboard/AsusKeyboard.cs, Mouse/AsusMouse.cs}`,
`Models/Falchion.cs`, `Models/KerisIIOrigin.cs`, `AuraKeyboardLayouts.cs`.
Firmware updates (2026-12-04): ASUS Gear Link (gearlink.asus.com, browser tool) asks
`/api/v1/firmware-update-tools/manifests?pids%5B%5D=<cable pid, decimal>&os=Windows` (literal `[]` = 400; `os` only
`Windows` / `Mac OS`, the latter `[]`) -> deviceFWVersion, dongleFWVersion (the receiver the device ships with),
toolVersion, filename (a Windows .exe in a zip), lastModified. Keris 7180 = 1c0c: device 1.00.10, dongle 7.00.07.
`[]` for the Falchion (6916 = 1b04, not a Gear Link device) and the Omni alone (6862). Gear Link compares
dot-separated parts as numbers. `/view/<pid>/manifest.json` = its device page bundle (not firmware). The Keris box
holds its own Omni (same pid 1ace); a receiver's firmware is also its USB bcdDevice (0x0708 = 07.00.08). Armoury
Crate's own update channel (covers the keyboard) is not known: capture its Update Center on Windows (Armoury Crate
Gear for Mac does not check, see Related projects).
Windows capture setup (owner's PC): USBPcap, Omni = \\.\USBPcap2 device 8, USBPcapCMD via Start-Process (hidden).

## Roadmap (open)
Done so far: 0.1–0.5.0 (batteries, wired, notifications, macOS app, Linux tray, About + icon-only mode, mouse and
keyboard configuration incl. per-key colours and presets on both platforms, Bluetooth battery); details in git
history and PRs.
- [ ] Refactoring stage 5: a second model (see Architecture; cleanup steps 1–5 done)
- [ ] Hide "Show bytes" in the apply bar for most users (Mac: only while Option is held, like the popover's debug
      section; Linux: an equivalent, e.g. a hidden toggle); it is a developer aid
- [ ] Animate keyboard effects in the drawing (raindrop, rainbow, ripple, starry night, ...) with the chosen
      speed / direction / colours; static effects stay a glow
- [ ] Widget (WidgetKit) sharing values with the app via an App Group (needs a development team); no USB in the widget
- [ ] Battery history log (CSV: time, percent, charging, mV per poll) to check whether % steps down while mV drifts
      (keyboard stayed at 78 % a day while mV went ~4088 -> ~4080); later "time remaining"
- [ ] Firmware update notice: done for the Keris + its Omni (Gear Link; CLI, settings window page on both, daily
      opt-in, notice once per version). Next: the keyboard via Armoury Crate's channel (capture its Update Center). Applying
      firmware stays out (Windows tools only; a flasher of our own could brick a device)
- [ ] Maybe "check for updates" against GitHub releases
- [ ] Linux: KDE Plasma, Waybar/Polybar module using `--json`; rpm not tested on Fedora
- [ ] Future: Launchpad PPA (apt updates for Ubuntu; needs a `debian/` source package next to nfpm.yaml, kept
      in sync, GPG-signed uploads, built per Ubuntu release; Fedora's equivalent is COPR). Worth it once Ubuntu
      users ask for updates. Snap: no (hidraw needs Store approval for a `hidraw` / `custom-device` slot).
      Flatpak: possible (`--device=all`, udev rule by hand), not in Ubuntu's App Center
- [ ] More devices: collect `--list` / `--debug` / `squire-probe` output from users
- [ ] Bluetooth settings over FFF0 once captured
- [ ] Gradient thickness not judged by eye yet
- [ ] OpenRGB upstream: it knows the older Keris and the original Falchion, not 1c0c / 1b04 / 1ace; packets match
      ours. Check GitLab for an open MR first, then (1) wired Keris II Origin, (2) wired Falchion RX LP, (3) the Omni
      last (talk to the maintainers first)
- [ ] Coexist with OpenRGB: device_lock does not cover it; hint when it runs or port 6742 is open
- [ ] Local API: (1) MQTT with HA discovery (battery % + charging, read-only, can start on top of `--json`),
      (2) OpenRGB-SDK-compatible server (writes from a client need a new rule from the owner; decide with Rust),
      (3) maybe a D-Bus service on Linux
- [ ] The design proposal artifact still shows the DPI button on top (the app is the reference)

## Related projects
- falchion-light (Linux lighting, wired): https://github.com/ChipGillespie/falchion-light
- G-Helper (GPL-3.0, Windows): https://github.com/seerge/g-helper
- rogdriver (Zig, Linux): https://github.com/rahulrajaram/rogdriver
- SwiftBar: https://github.com/swiftbar/SwiftBar
- OpenRGB (GPL-2.0): https://gitlab.com/CalcProgrammer1/OpenRGB; ASUS packets in
  `Controllers/AsusAuraUSBController/`, SDK in `Documentation/OpenRGBSDK.md` (TCP 6742, lighting only)
- Armoury Crate Gear for Mac (ASUS, com.asus.acgearmac; 1.4.11 looked at 2026-12-04, bundle only, never run against
  the devices): a Go binary (local gin web server on 127.0.0.1) + an Electron helper "ASUS NodeJS Web Framework.app".
  Device SDKs in `Contents/Helper/ASUS NodeJS Web Framework.app/Contents/ExternalFiles/dll/{mouse,keyboard}/
  asus_*_sdk.dylib` (config.ini), per-device React pages in `ExternalFiles/view/<decimal pid>/` (6916 = 1b04 and
  6920 = 1b08 Falchion; 6787..6978 others; no Keris 7180): same front end as Gear Link (`isWebApp` switch). Each page
  has a caps object (lighting, power, performance, `firmwareUpdate.versions` = fields shown, e.g. fwVersion) and
  language XMLs in `AC_Frontend_Common/src/_ref/language/`. Firmware: it shows the installed version only; the update
  flag (`hasFWUpdate`) counts only as web app, `checkFWUpdate` posts to the Windows host, and on a Mac the update
  button is hidden. No ASUS update server in the bundle. A possible source of protocol facts and UI ideas
  (device caps, option lists, strings): facts only, no code.
- OpenLogi (MIT/Apache-2.0, Rust + GPUI): https://github.com/AprilNEA/OpenLogi; same idea for Logitech, a source of
  UX ideas: quick settings in the menu bar, "Device support" issue template asking for diag output, fixture workflow
  for user captures (no serials), low-battery notice once per discharge, per-route write ordering

## Release
Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml` (tests + builds on macOS and Linux) and creates a
**draft** release with six files (Mac zip, .deb, .rpm, each + .sha256). The owner writes "What's new" and publishes;
never publish the draft unless asked.
```sh
# bump __version__ in squire.py and MARKETING_VERSION in macos/project.yml, add a <release version date> on top
# of linux/packaging/io.github.phifogg.Squire.metainfo.xml (App Center data; a test checks it), merge, then:
git tag -a vX.Y.Z -m "Squire X.Y.Z" && git push origin vX.Y.Z
```
- Release notes template: `.github/release-notes.md` (`{{VERSION}}` replaced). Re-running replaces the files.
- `ci.yml`: Python tests (Linux + macOS) and `swift test` on every push and PR. PRs touching build files also build
  (Artifacts, 7 days, names with `+pr<N>.<YYYYMMDD>.<sha7>`).
- GitHub deletes a PR's head branch on merge; locally `git branch -d` and `git fetch --prune`.
- nfpm is pinned in release.yml (version + sha256 of the .deb); update both together.
- Local builds: `macos/scripts/build-release.sh` -> `macos/dist/`, `linux/build-packages.sh` -> `linux/dist/`.
- The app is ad-hoc signed, not notarized. Unverified: launch at login from a downloaded copy after logout/restart.
