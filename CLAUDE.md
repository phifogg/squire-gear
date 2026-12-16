# Squire (squire-gear) – notes for Claude Code

Squire is a lightweight companion for ASUS ROG peripherals: battery level + charging state in the macOS menu bar
(Swift app) and the Linux top bar (Python, AppIndicator; primary target Ubuntu 26.04 / GNOME), plus a settings
window on both that configures the devices (since 0.3). A SwiftBar plugin on the Rust CLI stays the alternative on
macOS; the Python script stays the testbed. Public repo: https://github.com/phifogg/squire-gear (MIT, author Daniel Draes).
Private working notes (log, contacts, plans) live in `CLAUDE.local.md` (git-ignored, may be missing).

## Supported hardware
- Keyboard: ASUS ROG Falchion RX Low Profile (wired `0b05:1b04`, Bluetooth `0b05:1b08`)
- Mouse: ASUS ROG Keris II Origin (wired `0b05:1c0c`, Bluetooth `0b05:1c0f`)
- Both via the ROG Omni receiver `0b05:1ace`
- Confirmed on macOS and Linux: Omni, wired and Bluetooth (battery level only), both devices.

## Layout
```
squire.py          __version__ only (release.yml, install.sh, build-packages.sh read it with sed; tray and window
                   import it); the CLI is the Rust binary `squire` since phase 8 (rust/crates/squire-cli)
devices.json       device models: ids, routes, commands + confirmation status, capability parameters + reply offsets
protocol.json      real replies / writes captured from hardware = shared test vectors (Rust tests)
squirelib/         the Linux tray and window's shim over the Rust core (since phase 8 step 3): rust.py (the module
                   squire_rust; only the one built from this version, else ImportError), core.py (Model / DEVICES
                   from the module, CAPABILITIES, read_all, read_settings, apply_change, parse_settings = --demo,
                   frame = Show bytes), capabilities.py (each capability's choices from the core's options; change()
                   builds a Change = model id + edit, its packets via rust.planned), kb_lighting.py (effect groups the
                   window draws by), settings.py + results.py (dataclasses the core's JSON fills: Mouse/Keyboard-
                   Settings, Battery, WriteResult, connection_label), presets.py, lighting_memory.py, notify.py (rule
                   in Rust, the tray's notifier shows), firmware.py (wording: page rows, status line; check, schedule
                   and state in Rust), build.py (full_version(): __version__ + the build id from BUILD next to
                   squire.py or a checkout), board.py (ASUS motherboard name + BIOS from Linux DMI
                   /sys/class/dmi/id: display only; None off Linux or for another vendor), state.py (state_dir(),
                   SQUIRE_STATE_DIR overrides it: every test module sets it to a temp folder)
test_*.py          unit tests, no hardware, on the built module (rust/scripts/build-linux-py.sh): the window and
                   tray logic, test_rust_core.py = the shim (module check, routing, options, approved bytes per edit),
                   test_devices.py = packaging; the core's own tests are Rust's
install.sh         macOS: SwiftBar plugin squire-gear.5m.sh running the Rust CLI (Squire.app's Helpers/squire, or
                   --build: cargo into ~/Library/Application Support/squire-gear/bin); on Linux hands over to
                   linux/install.sh
linux/             squire_tray.py (AppIndicator + GTK 3: one indicator = one menu, never split per device; label
                   "⌨︎ 78%  🖱︎ 80%" with U+FE0E), squire_settings.py (entry point of the GTK 4 + libadwaita window, own
                   process), settings/ (window.py = sidebar, status pages, apply bar, one Apply flow; pages/ = a page
                   class per kind, board.py = the read-only motherboard page; editors/ = one per capability;
                   drawings/ = SVG per model id; widgets.py; only widgets.py and window.py import GTK at import time,
                   a test checks it), install.sh,
                   70-squire-gear.rules, build-packages.sh + packaging/nfpm.yaml (one config for .deb + .rpm, per arch:
                   the Rust CLI and squire_rust.abi3.so)
macos/             SwiftPM package (SquireCore + its tests) + XcodeGen app project (project.yml); the app links the
                   Rust core (squire-ffi, built by Xcode's pre-build script into Generated/), SquireCore does not
  Sources/SquireCore   the window's logic, no device access and no bytes: Models (device models + each capability's
                       options, decoded from the core's JSON), Mouse/KeyboardSettings (Codable, the core's field
                       names), SettingsEditing, KeyboardEditing, KeyboardWrites, PageZones, SettingsSidebar,
                       Firmware (state, rows; the core's rules passed in as `Rules`); the lighting check and gradient
                       stops come in as closures. Tests (Swift Testing) read tests/golden/ui.json
  App/                 SwiftUI MenuBarExtra app; RustCore.swift = the one wrapper over the Rust core (reads, Apply,
                       Show bytes, demo, presets, remembered lighting, low battery, firmware), BluetoothReader
                       (CoreBluetooth, GATT 2A19 only; models and the level rule from the core); Settings/ = the
                       settings window like linux/settings/: SettingsWindow
                       (controller, sidebar, status pages, apply bar), SettingsStore (pages, batteries and the
                       device shown keyed by model id), Pages/ (Mouse, Keyboard: view + page state per model id,
                       built from that model's capabilities),
                       Editors/ (one per capability), Drawings/ (per model id; Drawings.swift = registry, --plain),
                       Widgets.swift. LED zones are still a fixed Swift enum (logo / wheel / side): another zone
                       name needs a case
  scripts/             build-release.sh (universal, ad-hoc signed zip), make-icon.swift
tools/             bump-version.sh (sets the version in every place test_version.py checks), build-id.sh (the
                   build id of a non-release build, see Rules), linux-ui-screenshots.sh (every --demo view of the
                   Python and the Rust window side by side, phase 9)
tests/golden/      fixed vectors the Rust core must answer (exported once from the retired Python core; cli.json =
                   the CLI's output): a deliberate behaviour change edits them by hand in the same PR
rust/              Cargo workspace (docs/rust-core.md), crates/squire-core (phases 1-3, no I/O: registry +
                   checker, protocol, routes, allowlist gate, capabilities with builders / parsers / Change, settings,
                   battery + low-battery rule, bluez, firmware, presets, lighting_memory, transport (traits + Clock),
                   session (Sessions: query, read_*, write_verified, best_reading), api (the JSON calls both
                   bindings make: settings, Apply, planned, packet, demo, presets, ...), options (the choices a window
                   offers per capability, JSON: also raw codes, gradient stops, key rows), testing (FakeOmni, feature `testing`, for the other crates' tests);
                   tests/ read tests/golden, tests/session.rs = fake devices);
                   squire-ffi + uniffi-bindgen (the Mac app's binding: settings, devices and options as JSON like
                   squire-py, the rest typed; scripts/build-macos-lib.sh, run by Xcode,
                   writes macos/Generated/),
                   hid-spike (spike B: battery reads via own IOKit or the hidapi crate, `--backend --repeat N`),
                   squire-io (phase 4, the OS: hidraw, hidapi on macOS, device lock, busctl, DMI, state_dir +
                   state files (their names: state::NOTIFIED, FIRMWARE, KEYBOARD_LIGHTING, KEY_PRESETS), notify
                   (low_battery = rule + notified.json; notify_low_battery also shows them), net = the firmware request via ureq + rustls/ring,
                   firmware = one check recorded in firmware.json; CLI and squire-py share these);
                   squire-py (phase 7: Python module squire_rust for the Linux tray + window, PyO3 abi3, binding
                   behind feature `python`; scripts/build-linux-py.sh; JSON with squirelib's dataclass fields;
                   squire-core `edit` = the serde Edit both bindings use; since phase 8 also options, demo parsing,
                   Show-bytes packets, lighting values, presets, remembered lighting, notices, firmware run + state;
                   step 3: devices, planned (an edit's packets on given settings), gradient_stops, builtin presets);
                   squire-gtk (phase 9: library, the Linux tray (ksni) + window (gtk4-rs + libadwaita 1.4) in one
                   process, app id io.github.phifogg.Squire; `run(args)`: `--app` = tray + window, `--tray` = tray
                   only, `--window` = window only; window/ (generic), pages/ (one per kind, plus firmware.rs and
                   board.rs), editors/ (one per capability), drawings/, widgets.rs, tray.rs, notifier.rs; not in
                   default-members, needs libgtk-4-dev + libadwaita-1-dev), squire-cli (binary `squire`, the only CLI
                   since phase 8: reads, writes, presets, --list, --debug, --swiftbar, --check-firmware, --repeat N;
                   its output against tests/golden/cli.json; feature `gui` (Linux) builds squire-gtk in and hands
                   --app / --tray / --window to it: the one binary /usr/bin/squire of the per-architecture Linux
                   packages; without it Squire.app/Contents/Helpers/squire, built by scripts/build-macos-cli.sh); [profile.release] strips binaries;
                   rust-toolchain.toml = the pinned release and MSRV (test_version.py keeps rust-version equal),
                   deny.toml = allowed licences
docs/              rust-core.md (plan for one Rust core, phases + open decisions), screenshots/
```

## Commands
```sh
rust/scripts/build-linux-py.sh                 # Linux: squire_rust.abi3.so next to squirelib (tray, window, tests)
python3 -m unittest -v                         # Python tests (tray + window logic on the module), no hardware
cd macos && swift test                         # the Mac window's logic (macOS only)
cd rust && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test   # Rust core (CI: also
                                               # cargo doc with -D warnings, cargo-deny)
SQUIRE_WRITE_UI=1 cargo test -p squire-core --test golden   # in rust/: rewrites tests/golden/ui.json (swift test's)
Squire.app/Contents/MacOS/Squire --demo --settings          # window with protocol.json captures, sends nothing
Squire.app/Contents/MacOS/Squire --demo --screenshot PATH [ZONE] [edit] [linked]  # PNG and quit (no sidebar in it)
Squire.app/Contents/MacOS/Squire --demo --settings --plain   # plain stage (no drawing) for every model
Squire.app/Contents/Helpers/squire --list | --debug | --settings | --repeat 60   # the app's CLI (release build)
./install.sh [--build] ~/SwiftBar              # SwiftBar plugin on the app's CLI (--build: from this checkout; macOS)
# Linux (system python3 for tray + window; the CLI from rust/):
cd rust && cargo run -q -p squire-cli -- --list | --debug | --settings [--json] | --keyboard-settings [--json]   # read-only
cd rust && cargo run -q -p squire-cli -- --check-firmware [--json]    # reads + one request to gearlink.asus.com
python3 linux/squire_tray.py --debug
python3 linux/squire_settings.py [--demo] [--plain] [--screenshot PATH [ZONE|firmware|board]]   # close the installed one first (same app id)
cd rust && cargo run -q -p squire-cli --features gui -- --app | --tray | --window [--demo] [--screenshot PATH [ZONE|firmware|board] [edit] [nobytes]]
tools/linux-ui-screenshots.sh [OUT] [VIEW ...]   # Python vs Rust window, side by side (default linux/dist/)
./linux/install.sh [--no-udev] [--no-start]        # needs cargo (builds the CLI and squire_rust)
linux/build-packages.sh deb                    # local .deb -> linux/dist/
```
On Linux the Python and Rust parts apply; `macos/` needs macOS + Xcode (CI runs `swift test`).

## Architecture
Goal: a new device = an entry in devices.json + captures in protocol.json (+ maybe a drawing); code only for a new
capability. The layers live in Rust (squire-core + squire-io); squirelib and SquireCore are the UIs' side only:
1. **Transport**: moves bytes, lists devices, knows nothing about ASUS (hidraw, hidapi, GATT, device_lock).
   The "vendor collections only" and timeout rules live here.
2. **Route**: how one device is reached (transport, PID, interface, report ID). Priority cable, Omni, Bluetooth;
   the Omni is a receiver several routes go through. Report IDs and packet lengths come only from the `Target`.
3. **Protocol**: ASUS v2 framing once: echo search, provisional `ff aa`, exchange, write_verified, save only on a
   match. Multi-chunk writes (each chunk echoed before the next), non-echo acks (`c0 81` -> `c0 82`), reads a write
   depends on made in the same session right before it (`12 06`, `12 04 03`). Echo match length per command:
   devices.json `"echo"` (default: the whole read incl. sub-command, 2 bytes of a write; lighting 4).
4. **Model = data**: devices.json (built into the Rust core, which checks it). Commands without "confirmed"
   only run as --dry-run. The model id (`keris-ii-origin`) keys all state and UI (targets, batteries, sessions,
   capability maps, readers, SettingsStore); `kind` is only for icons and wording.
5. **Capabilities = code**: one module per capability (battery, profile, led_zones, dpi, polling, sensor, surface,
   power, kb_profile, kb_layout, kb_lighting, kb_sleep, kb_warning, per_key) with reads, parser, builders, byte
   check, read-back Change. A device's write allowlist = confirmed prefix + the owning capability's `allows()`
   (longest prefix wins: `51 31 04` polling, `51 31 06/0b` sensor, `51 31 00..03/09/0a` dpi).
UI: a page per model holds `caps = core.capabilities_of(model)` (Swift: `RustCore.mice[id]` /
`RustCore.keyboards[id]`, from the core's options); each pending edit maps to one `Change` (Swift: one `Edit`): Show
bytes lists the core's `planned` packets for it on the settings as they will be, Apply runs
`core.apply_change(change, model.id)` (Swift: `RustCore.writeMouse` / `writeKeyboard`). Window helpers take `caps` first; no `set_*` in the windows. One
editor per capability plus a drawing per model id; without a drawing the plain stage (one card per zone). The
sidebar lists only devices found (incl. asleep, no access, Bluetooth only), "No devices found" + hint otherwise.
Still bound to the bundled keyboard: the remembered lighting (per profile, not per model) and the keyboard drawing.
Tests: `MC` / `KC` = the mouse's / keyboard's capabilities; patch a function where it lives (Apply: `rust.write`).
Testing on the .deb: it carries every new file, squire --version / --list / --debug / --settings /
--keyboard-settings, Squire from the app grid (tray + window) and Settings… with both devices; on the Mac swift test, Helpers/squire, the app. A refactoring
keeps behaviour snapshots (tests/golden/, checked by the Rust tests) and --demo screenshots identical.
Checklist for every new file / folder: linux/install.sh, linux/packaging/nfpm.yaml (one entry per file, a test
checks it), `.github/workflows/release.yml` `paths:`. A change to devices.json or the options may change
tests/golden/ui.json: rewrite it (Commands) and run `swift test`.

## Direction
- Helping falchion-light with PRs stays welcome.
- Settings window, same layout and behaviour on both: devices on the left, the device drawn in the middle (own
  neutral artwork) with clickable zones, settings for the zone on the right, apply bar with Revert / Apply (and
  "Show bytes", a developer aid shown once Option (Mac) / Alt (Linux) is pressed while the window is open, until
  it closes). Apply writes each changed zone, reads it back, saves once with the last and only if all matched. Keris LED
  zones: logo, wheel, side (G-Helper's "Underglow"). The DPI button is on the underside: DPI is a chip, no hotspot.
- macOS window: SwiftUI in an AppKit-managed NSWindow (never opens at launch); while open the app is a regular app
  (Dock, Cmd-Tab), on close back to accessory. Colour row = NSColorWell wrapper (LEDColorWell), not ColorPicker
  (that one wrote edits back as clamped sRGB and made the wheel jump).
- Linux tray + window (since phase 9 step 5): one process of the `squire` binary (ksni speaks D-Bus itself, so no
  GTK 3); the Python apps (separate processes: GTK 3 tray and GTK 4 cannot share one) stay in the repository until
  step 6, not in the packages. The device lock (flock in XDG_RUNTIME_DIR, squire-io) serialises tray, window and CLI.
  One desktop entry io.github.phifogg.Squire (= app id) runs `squire --app`; launch at login `squire --tray`.
  Started from a VS Code terminal GNOME shows the VS Code icon, test from the app grid.
- Rust (planning since 2026-12-08, docs/rust-core.md): one Rust core + CLI replacing squirelib and SquireCore /
  SquireHID, tested against devices.json, protocol.json and golden snapshots (exported once from Python); UIs stay native
  (uniffi into the Swift app; Linux via PyO3 now, gtk4-rs + ksni later: owner, 2026-12-15). Each phase needs the
  owner's go. The Mac app runs on Rust by default (phase 6); Linux tray + window on squire_rust (phase 7); the
  SwiftBar plugin on the Rust CLI. Phase 8 (done, 0.9.0): the Python core is gone (squirelib = the
  shim, step 3), so is the Swift core (step 4: SquireHID, squire-probe, CoreSwitch); v0.8.x keeps both fallbacks.
- Windows (owner, 2026-12-16; replaces "no app" of 2026-11-13): a Windows app will come, after the Rust migration
  is finished. Focus: system tray with peripheral battery levels and the low-battery warning, for ROG peripherals on
  desktops / non-ASUS machines (G-Helper covers ASUS laptops). No laptop controls.
- Licence: MIT stays (owner, 2026-12-16). GPL-3.0 would only add literal reuse of G-Helper code, which the Rust
  core does not need. Dependencies today: MIT / Apache-2.0 / Unicode-3.0 / Zlib / ISC / BSD-3-Clause, MPL-2.0 for
  uniffi only, CDLA-Permissive-2.0 for webpki-root-certs only, Unlicense for ksni only (rust/deny.toml)
- Icon: shield with a blade (`swift scripts/make-icon.swift` in `macos/`). No ASUS/ROG marks, fonts or artwork.

## Rules
- **Read-only by default, allowlist per device.** Only commands from devices.json marked confirmed are sent;
  the sessions' `packet(..., device)` (Rust) check the device's own reads and writes, and the report ID
  must be the device's (02 keyboard, 03 mouse, none wired). A mouse command never reaches the keyboard and vice versa.
  Writes need `write=True` and `is_allowed_write(command, device)`; tests assert exact bytes; `--dry-run` prints them.
- **Any new command, read or write, is shown to the owner before it is sent**, and only once its bytes are known from
  a source or a capture. Writes only on an explicit click / CLI call, never in the background. Never send `50 02`
  (switch profile). Saves (`50 03` mouse, `50 55` keyboard) only with --save / Apply, and count only when echoed.
  `50 55` stores everything the keyboard holds in RAM, unsaved lighting included (found 2026-12-09).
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
  (Any IOKit code of our own; the core reads through hidapi.) Regression check: `squire --repeat 60` must not crash.
- **Network**: the only request is the firmware check (squire-core / squire-io firmware; vectors
  in protocol.json `firmware`): on `--check-firmware`, the top bar button of the settings window's "Firmware
  updates" page (sidebar entry below the devices; not in the menu, owner's choice), or daily if "Check daily" is on
  (off by default; owner 2026-12-04). The daily check runs in the tray / menu bar app: a day after a success, an
  hour after a failure or an asleep device; the switch lives in state_dir()/firmware.json (Linux: window writes,
  tray reads every tick) or UserDefaults (Mac). Notifies once per device and published version. Sends the cable
  pid only (no serial, versions or user data), User-Agent "Squire". Never downloads or applies firmware. Versions
  are shown with two-digit parts (Gear Link's 1.00.10 = 01.00.10).
- `ff aa` is provisional (the receiver sometimes sends it before the real reply): "asleep" only if no valid reply
  arrives within the timeout. 0 % and not charging = asleep.
- "Asleep" holds for one physical interface only. The Keris ships with its own Omni (same pid 1ace), so two receivers
  can be plugged in; the unused one answers `ff aa`. The core tries every path of a route (hidraw node,
  hidapi path) in turn: asleep ends that
  receiver, not the search.
- G-Helper (GPL-3.0) and OpenRGB (GPL-2.0): protocol facts only, never code. Cite sources in the README.
- Every new real capture goes into `protocol.json` with `expect` values and notes; tests read it.
  `.pcapng` captures stay out of the repo (may contain keystrokes).
- English everywhere: README, code, commits, issues, menu text, installer output.
- One product version: `__version__` in squire.py, `MARKETING_VERSION` in macos/project.yml, `[workspace.package]`
  in rust/Cargo.toml (every crate inherits it; Cargo.lock follows) and the metainfo's newest `<release>`.
  test_version.py checks them on every push, release.yml before it builds; change them with tools/bump-version.sh.
  Pre-releases are semver (`0.7.0-alpha`): a `type="development"` metainfo release, replaced by the next bump.
- **Every build that is not a release says which build it is** (owner, 2026-12-16): semver build metadata
  `0.7.0+<branch>.<YYYYMMDD>.<sha7>[.dirty]` (tools/build-id.sh; CI pull requests `pr<N>.<date>.<sha7>`), in the
  package version, `squire --version` (SQUIRE_BUILD, squire-cli build.rs), and the tray / window's --version and
  About (BUILD next to squire.py, squirelib/build.py). Only a clean checkout at tag v<version> builds without it.
  linux/build-packages.sh refuses a CLI whose version differs from the package's. Not yet on macOS (app, zip).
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
holds its own Omni (same pid 1ace); a receiver's firmware is also its USB bcdDevice (0x0708 = 07.00.08).
Armoury Crate's update channel (investigated on Windows 2026-12-07; covers the keyboard): the ROG Live Service
(`ROGLiveService.exe`, LocalSystem) asks `rog-live-service.asus.com` over HTTPS: `POST /developer/api-token-auth/`
-> JWT (the request's `Token` is computed per request in `CheckPlugin.dll`, a captured one is refused with 400; not
reversed and not to be), then `/developer/aura/v2/profiles/` (`{"flags":{detail,latest,gaming},"requests":
[{"parameters":"<PID>"}]}`) -> package ids, `/developer/aura/v2/profiles/details/` (`{"softwares":[ids]}`) -> version,
date, download URL, md5, sha256; firmware = `category` 34 (zip with an ASUS flasher exe). AC's logical PIDs: Falchion
`0B051B06` via the Omni (1b04 wired, 1b08 a third profile), Keris 1c0e via the Omni (1c0f BLE, 1c0c wired). Packages
seen: Falchion 21066 (5.00.13), Omni 40703 (7.00.08), Keris 41383 (1.00.10). Cache: `C:\ProgramData\ASUS\ROG Live
Service\deviceinfo.ini` (Firmware_LocalVersion / Firmware_ServerVersion). Armoury Crate Gear for Mac does not check.
Windows capture setup (owner's PC): USBPcap, Omni = \\.\USBPcap2 device 8, USBPcapCMD via Start-Process (hidden).

## Roadmap (open)
Done so far: 0.1–0.6.0 (batteries, wired, notifications, macOS app, Linux tray, About + icon-only mode, mouse and
keyboard configuration incl. per-key colours and presets on both platforms, Bluetooth battery, firmware update
check for the Keris + its Omni); details in git history and PRs.
- [ ] Stage 5: a second model as proof, ideally another ASUS mouse on the same protocol (a Reddit user may test;
      the owner asks then)
- [ ] Rust core phase 9 (docs/rust-core.md): the Linux tray + window in Rust (gtk4-rs + ksni, one process), Python
      gone from Linux; spike D done, go 2026-12-16 (libadwaita 1.4, one name io.github.phifogg.Squire, no Python checks)
- [ ] Windows app (after the Rust migration): tray with battery levels + low-battery warning on the Rust core
      (hidapi already covers Windows); settings window later. Device data from G-Helper (see below)
- [ ] Animate keyboard effects in the drawing (raindrop, rainbow, ripple, starry night, ...) with the chosen
      speed / direction / colours; static effects stay a glow
- [ ] Widget (WidgetKit) sharing values with the app via an App Group (needs a development team); no USB in the widget
- [ ] Battery history log (CSV: time, percent, charging, mV per poll) to check whether % steps down while mV drifts
      (keyboard stayed at 78 % a day while mV went ~4088 -> ~4080); later "time remaining"
- [ ] Firmware check for the keyboard: AC's channel needs a per-request token (see Protocol, Firmware updates), so
      no source for now. Applying firmware stays out (Windows tools only; a flasher of our own could brick a device)
- [ ] Motherboard: shown read-only on Linux (squirelib/board.py, 2026-12-07); its lighting / sensors need SMBus and a
      kernel driver (OpenRGB's domain), not planned. No tray entry, not on macOS
- [x] Ubuntu 22.04 and Debian 12 dropped with phase 9 step 5 (owner, 2026-12-16; planned for spring 2027): the
      window needs libadwaita 1.4, so the one binary is built on ubuntu-24.04 / -arm (glibc 2.39); the install job
      runs Debian 13, Ubuntu 24.04 / 26.04, Fedora
- [ ] Maybe "check for updates" against GitHub releases
- [ ] More devices from G-Helper's `app/Peripherals/*/Models`: device facts only (names, PIDs, interface, report
      ID, DPI range, polling, zones, feature flags) into devices.json with a per-device source note, never code.
      Asked Serge / IceStormNG first: https://github.com/seerge/g-helper/discussions/6432 (2026-12-16). Imported
      commands stay unconfirmed until a user with the device confirms them
- [ ] Linux: KDE Plasma, Waybar/Polybar module using `--json`; rpm not tested on Fedora. App Center's "Manage"
      lists snaps and .debs opened in it, not apt-installed packages; its own AppStream reader ignores
      /usr/share/metainfo (checked 2026-12-05), so icon, licence and publisher need a repository (PPA)
- [ ] Future: Launchpad PPA (apt updates for Ubuntu; needs a `debian/` source package next to nfpm.yaml, kept
      in sync, GPG-signed uploads, built per Ubuntu release; Fedora's equivalent is COPR). Worth it once Ubuntu
      users ask for updates. Snap: no (hidraw needs Store approval for a `hidraw` / `custom-device` slot).
      Flatpak: possible (`--device=all`, udev rule by hand), not in Ubuntu's App Center
- [ ] More devices: collect `--list` / `--debug` output from users
- [ ] Bluetooth settings over FFF0 once captured
- [ ] Gradient thickness not judged by eye yet
- [ ] OpenRGB upstream: it knows the older Keris and the original Falchion, not 1c0c / 1b04 / 1ace; packets match
      ours. Check GitLab for an open MR first, then (1) wired Keris II Origin, (2) wired Falchion RX LP, (3) the Omni
      last (talk to the maintainers first)
- [ ] Coexist with OpenRGB and ratbagd (libratbag / Piper): device_lock covers neither; hint when one runs (OpenRGB:
      process or port 6742; ratbagd: D-Bus name `org.freedesktop.ratbag1`). ratbagd opens the Omni's hidraw nodes
      too and does not check reply report IDs, so a Squire reply can land in its query; its asus driver sends
      `50 02` five times on every probe (libratbag #1776 test 2026-12-15, protocol.json `mouse_settings.probes`)
- [ ] Local API: (1) MQTT with HA discovery (battery % + charging, read-only, can start on top of `--json`),
      (2) OpenRGB-SDK-compatible server (writes from a client need a new rule from the owner; decide with Rust),
      (3) maybe a D-Bus service on Linux

## Related projects
- falchion-light (Linux lighting, wired): https://github.com/ChipGillespie/falchion-light
- G-Helper (GPL-3.0, Windows): https://github.com/seerge/g-helper
- rogdriver (Zig, Linux): https://github.com/rahulrajaram/rogdriver
- SwiftBar: https://github.com/swiftbar/SwiftBar
- OpenRGB (GPL-2.0): https://gitlab.com/CalcProgrammer1/OpenRGB; ASUS packets in
  `Controllers/AsusAuraUSBController/`, SDK in `Documentation/OpenRGBSDK.md` (TCP 6742, lighting only)
- Armoury Crate Gear for Mac (ASUS, com.asus.acgearmac 1.4.11, bundle only, never run against the devices): per-device
  React pages in `.../ASUS NodeJS Web Framework.app/Contents/ExternalFiles/view/<decimal pid>/` (Falchion 6916 /
  6920, no Keris) with a caps object (lighting, power, performance, firmware fields) and language XMLs in
  `AC_Frontend_Common/src/_ref/language/`; same front end as Gear Link. No firmware update check on a Mac. A source
  of facts and UI ideas (option lists, strings), no code.
- OpenLogi (MIT/Apache-2.0, Rust + GPUI): https://github.com/AprilNEA/OpenLogi; same idea for Logitech, a source of
  UX ideas: quick settings in the menu bar, "Device support" issue template asking for diag output, fixture workflow
  for user captures (no serials), low-battery notice once per discharge, per-route write ordering

## Release
Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml` (tests + builds on macOS and Linux) and creates a
**draft** release with ten files (Mac zip, .deb and .rpm for amd64 and arm64, each + .sha256), after every Linux
package was installed and run on Debian 13, Ubuntu 24.04 / 26.04 and Fedora, the window included (job `install`). The owner writes "What's new" and publishes;
never publish the draft unless asked.
```sh
tools/bump-version.sh X.Y.Z [YYYY-MM-DD]   # squire.py, project.yml, rust/Cargo.toml + .lock, metainfo <release>
# review, merge, then:
git tag -a vX.Y.Z -m "Squire X.Y.Z" && git push origin vX.Y.Z
```
- Release notes template: `.github/release-notes.md` (`{{VERSION}}` replaced). Re-running replaces the files.
- `ci.yml`: Python tests (Linux + macOS), `swift test`, the Rust job (fmt, clippy, test, doc; Linux + macOS) and
  cargo-deny on every push and PR. A Rust update = new channel in rust/rust-toolchain.toml + rust-version. PRs touching build files also build
  (Artifacts, 7 days, names with `+pr<N>.<YYYYMMDD>.<sha7>`).
- GitHub deletes a PR's head branch on merge; locally `git branch -d` and `git fetch --prune`.
- nfpm is pinned in release.yml (version + sha256 of the .deb); update both together.
- Local builds: `macos/scripts/build-release.sh` -> `macos/dist/`, `linux/build-packages.sh` -> `linux/dist/`.
- The app is ad-hoc signed, not notarized. Launch at login from a downloaded copy works (owner, 2026-12-16).
