# Squire (squire-gear) – notes for Claude Code

Squire is a lightweight companion for ASUS ROG peripherals: battery level + charging state in the macOS menu bar
(Swift app), the Linux top bar (Rust, StatusNotifierItem; primary target Ubuntu 26.04 / GNOME) and the Windows tray, plus a settings
window on all three that configures the devices (since 0.3). One Rust core underneath; on Linux one binary `squire` is
the CLI, the tray and the window. A SwiftBar plugin on the Rust CLI stays the alternative on macOS. Public repo: https://github.com/phifogg/squire-gear (MIT, author Daniel Draes).
Private working notes (log, contacts, plans) live in `CLAUDE.local.md` (git-ignored, may be missing).

## Supported hardware
- Keyboard: ASUS ROG Falchion RX Low Profile (wired `0b05:1b04`, Bluetooth `0b05:1b08`)
- Mouse: ASUS ROG Keris II Origin (wired `0b05:1c0c`, Bluetooth `0b05:1c0f`)
- Both via the ROG Omni receiver `0b05:1ace`
- Confirmed on macOS, Linux and Windows 11: Omni, wired and Bluetooth (battery level only), both devices.
- Untested (0.12, G-Helper facts, docs/more-devices.md; `squire --models`): 8 mice (Keris II Origin KJP / Ace, Harpe
  Ace Mini / Aim Lab / Extreme, Gladius III Aimpoint, Keris Wireless Aimpoint, Strix Impact III Wireless) and 5
  keyboards (Azoth, Azoth Extreme / SE, Strix Scope II 96 / 96 RX; battery only), via the Omni and the cable; since
  tier B 3 more mice, no Omni (Gladius III Wireless, Spatha X, TUF Gaming Mini Miku Edition: one DPI value per stage
  and / or no stage colours, no angle tuning). Six mice also via their own USB dongle (connection `dongle`: Aim Lab
  1a94, Gladius III Aimpoint 1a72, Keris Aimpoint 1a68, Gladius III Wireless 197f, Spatha X 1979, Miku 1c57).
  Harpe II Ace (issue #99): cable 1c69, its own SpeedNova 8K receiver 1ad0 (Omni-like, report ID 03; no Omni),
  Bluetooth 1c6c; every read and write confirmed by the reporter (protocol.json `user_reports`; the wheel is zone
  00 for writes too, not G-Helper's 01).
- Game controller (kind `gamepad`, #101; facts from ASUS Gear Link's web page, source `gear-link`; confirmed by
  the reporter, protocol.json `user_reports`): ROG Raikiri II Xbox Wireless, battery, sleep, low-battery warning
  lights (left, right, logo) and vibration per motor (active profile and firmware read-only, untested: #106), in PC mode via its dongle 1c92 and the cable 1c91 (interface 4,
  report ID b0 on both: a cable / dongle route may name its `report_id`). A gamepad reuses the keyboard's settings;
  its page is the keyboard's with three cards, Lights, Power and Vibration (squire-ui: pages/pad_logic.rs = the light
  zones, one `Edit::PadLight` per zone edited, all zones at once replacing single zones' edits; sleep + warning
  pending together, one `Edit::Power`; pages/vib_logic.rs = the motors, one `Edit::PadVibration` with the motors
  changed; Mac: its own ControllerPage, SquireCore's ControllerLights / ControllerVibration), and it is called
  "controller" in texts.

## Layout
```
devices.json       device models: ids, routes, commands + confirmation status, capability parameters + reply offsets
protocol.json      real replies / writes captured from hardware = shared test vectors (Rust tests)
install.sh         macOS: SwiftBar plugin squire-gear.5m.sh running the Rust CLI (Squire.app's Helpers/squire, or
                   --build: cargo into ~/Library/Application Support/squire-gear/bin); on Linux hands over to
                   linux/install.sh
linux/             install.sh (per-user install: builds the one binary), 70-squire-gear.rules, icons/ (the top bar
                   icon), build-packages.sh + packaging/nfpm.yaml (one config for .deb + .rpm, per arch: the one
                   binary /usr/bin/squire, one desktop entry io.github.phifogg.Squire.desktop, metainfo; squire-tray =
                   0.9's autostart path, a wrapper for 0.10 only)
windows/           build-zip.ps1 (squire.exe + squire-tray.exe + squire-settings.exe -> windows/dist/Squire-<version>[+<build id>]-windows-x64.zip
                   + .sha256; local and in release.yml), build-installer.ps1 + setup.iss (Inno Setup 6.7: the zip's files as
                   ...-windows-x64-setup.exe, per user; checks for the Windows App Runtime, ends the tray with
                   squire-tray --quit), test-installer.ps1 (silent install, update, uninstall), README.txt (shipped in the zip); the exes' version resource
                   and icon come from rust/build/windows_resource.rs (both build.rs include it; the .ico is made from
                   the Mac app's PNGs at build time)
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
                       settings window like squire-gtk's: SettingsWindow
                       (controller, sidebar, status pages, apply bar), SettingsStore (pages, batteries and the
                       device shown keyed by model id), Pages/ (Mouse, Keyboard, Controller: view + page state per model id,
                       built from that model's capabilities),
                       Editors/ (one per capability), Drawings/ (per model id; Drawings.swift = registry, --plain),
                       Widgets.swift. LED zones are still a fixed Swift enum (logo / wheel / side): another zone
                       name needs a case
  scripts/             build-release.sh (universal, ad-hoc signed zip), make-icon.swift
tools/             version.sh (prints the product version from rust/Cargo.toml), check-version.sh (the same version
                   everywhere, crates inherit it, toolchain = MSRV), bump-version.sh (sets it everywhere, then
                   checks), build-id.sh (the build id of a non-release build, see Rules), linux-ui-screenshots.sh
                   (every --demo view of the Linux window; BEFORE=DIR puts each next to an earlier shot)
tests/golden/      fixed vectors the Rust core must answer (exported once from the retired Python core; cli.json =
                   the CLI's output): a deliberate behaviour change edits them by hand in the same PR
rust/              Cargo workspace (docs/rust-core.md), crates/squire-core (phases 1-3, no I/O: registry +
                   checker, protocol, routes, allowlist gate, capabilities with builders / parsers / Change, settings,
                   battery + low-battery rule, bluez, firmware, presets, lighting_memory, transport (traits + Clock),
                   session (Sessions: query, read_*, write_verified, best_reading), api (the JSON calls the
                   windows make: settings, Apply, planned, packet, demo, presets, ...), options (the choices a window
                   offers per capability, JSON: also raw codes, gradient stops, key rows), testing (FakeOmni, feature `testing`, for the other crates' tests);
                   tests/ read tests/golden, tests/session.rs = fake devices);
                   squire-ffi + uniffi-bindgen (the Mac app's binding: settings, devices and options as JSON, the
                   rest typed; scripts/build-macos-lib.sh, run by Xcode,
                   writes macos/Generated/),
                   hid-spike (spike B: battery reads via own IOKit or the hidapi crate, `--backend --repeat N`; spike
                   W-B: hidapi on Windows, `--list`),
                   squire-io (phase 4, the OS: hidraw, hidapi on macOS and Windows, device lock, busctl, DMI, state_dir +
                   state files (their names: state::NOTIFIED, FIRMWARE, KEYBOARD_LIGHTING, KEY_PRESETS, UNTESTED, DEVICE_REPORT), notify
                   (low_battery = rule + notified.json; notify_low_battery also shows them), net = the firmware request via ureq + rustls/ring,
                   firmware = one check recorded in firmware.json; CLI and squire-gtk share these);
                   squire-win (Windows tray, binary squire-tray.exe: tray-icon + own Win32 message loop, icon drawn
                   from the Linux SVG's path, WinRT toasts under AUMID io.github.phifogg.Squire, HKCU Run entry; its
                   portable parts (icon, settings) build and test everywhere), squire-core tray.rs = the trays' text
                   (device lines, tooltip) shared with squire-gtk;
                   squire-winui (Windows settings window, squire-settings.exe, its own process: WinUI 3 via
                   windows-reactor, version pinned, needs the installed Windows App Runtime 2; window.rs =
                   state, stage, apply bar, dialogs; editors.rs = the editors as data (rows, changes; no WinUI, tested
                   everywhere), controls.rs draws them; picture.rs = SVG to PNG with resvg, win.rs, options.rs),
                   squire-ui (the settings window without its toolkit, for squire-gtk and the Windows window: core.rs =
                   reads, Apply, Show bytes, --demo; pages/ = page state (Page, MousePage, KeyboardPage), apply.rs (run
                   and result of Apply), logic, wording; drawings/ = SVG + stage layout;
                   built and tested everywhere),
                   squire-gtk (phase 9: library, the Linux tray (ksni) + window (gtk4-rs + libadwaita 1.4) in one
                   process, app id io.github.phifogg.Squire; `run(args)`: `--app` = tray + window, `--tray` = tray
                   only, `--window` = window only; window/ (generic), pages/ (one per kind), editors/ (one per
                   capability), widgets.rs, tray.rs, notifier.rs; not in
                   default-members, needs libgtk-4-dev + libadwaita-1-dev), squire-cli (binary `squire`, the only CLI
                   since phase 8: reads, writes (--untested for an untested model), presets, --list, --models, --report, --debug, --swiftbar,
                   --check-firmware, --repeat N;
                   its output against tests/golden/cli.json; feature `gui` (Linux) builds squire-gtk in and hands
                   --app / --tray / --window to it: the one binary /usr/bin/squire of the per-architecture Linux
                   packages; without it Squire.app/Contents/Helpers/squire, built by scripts/build-macos-cli.sh;
                   tests/packaging.rs = the repository's packaging checks); [profile.release] strips binaries;
                   rust-toolchain.toml = the pinned release and MSRV (tools/check-version.sh keeps rust-version equal),
                   deny.toml = allowed licences
docs/              rust-core.md (the one Rust core, done: phases + decisions), windows.md (the
                   Windows app, released in 0.11.0: spikes, steps, decisions, what is still open), screenshots/ (macOS; linux/, windows/: --demo shots for the README)
```

## Commands
```sh
tools/check-version.sh                         # one version everywhere
cd macos && swift test                         # the Mac window's logic (macOS only)
cd rust && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test   # Rust core + packaging
                                               # checks (CI: also cargo doc with -D warnings, cargo-deny)
cd rust && cargo clippy -p squire-gtk -p squire-cli --features squire-cli/gui --all-targets -- -D warnings && cargo test -p squire-gtk   # Linux window
SQUIRE_WRITE_UI=1 cargo test -p squire-core --test golden   # in rust/: rewrites tests/golden/ui.json (swift test's)
Squire.app/Contents/MacOS/Squire --demo --settings          # window with protocol.json captures, sends nothing
Squire.app/Contents/MacOS/Squire --demo --screenshot PATH [ZONE] [edit] [linked]  # PNG and quit (no sidebar in it)
Squire.app/Contents/MacOS/Squire --demo --settings --plain   # plain stage (no drawing) for every model
Squire.app/Contents/Helpers/squire --list | --debug | --settings | --repeat 60   # the app's CLI (release build)
./install.sh [--build] ~/SwiftBar              # SwiftBar plugin on the app's CLI (--build: from this checkout; macOS)
# Linux (one binary: CLI, tray and window):
cd rust && cargo run -q -p squire-cli -- --list | --debug | --settings [--json] | --keyboard-settings [--json]   # read-only
cd rust && cargo run -q -p squire-cli -- --check-firmware [--json]    # reads + one request to gearlink.asus.com
cd rust && cargo run -q -p squire-cli --features gui -- --app | --tray | --window [--demo] [--plain] [--debug] [--screenshot PATH [ZONE|firmware|board] [edit [perkey|rainbow|raindrop]] [nobytes]]
[BEFORE=DIR] tools/linux-ui-screenshots.sh [OUT] [VIEW ...]   # every --demo view of the window (default linux/dist/)
./linux/install.sh [--no-udev] [--no-start]        # needs cargo + libgtk-4-dev, libadwaita-1-dev (builds `squire`)
linux/build-packages.sh deb                    # local .deb -> linux/dist/
# Windows (MSVC toolchain + VS Build Tools C++; docs/windows.md): CLI, tray, settings window
cd rust && cargo run -q -p squire-cli -- --list | --debug | --settings [--json] | --keyboard-settings [--json]   # read-only
cd rust && cargo run -q -p squire-win            # the tray (one instance; Quit in its menu)
cd rust && cargo run -q -p squire-winui -- [--demo] [--plain] [--debug] [--screenshot PATH [keyboard|ZONE [edit [perkey|rainbow|raindrop]] [nobytes]]]   # settings window
powershell -File windows/build-zip.ps1         # the release zip -> windows/dist/ (BUILD_SUFFIX or tools/build-id.sh)
powershell -File windows/build-installer.ps1   # zip + installer (Inno Setup 6.7, or ISCC=path); then test-installer.ps1
```
On Linux the Rust parts apply (squire-gtk needs the GTK 4 + libadwaita dev packages); `macos/` needs macOS + Xcode
(release.yml runs `swift test` for a tag or by hand, not per PR).

## Architecture
Goal: a new device = an entry in devices.json + captures in protocol.json (+ maybe a drawing); code only for a new
capability. The layers live in Rust (squire-core + squire-io); squire-gtk and SquireCore are the UIs' side only:
1. **Transport**: moves bytes, lists devices, knows nothing about ASUS (hidraw, hidapi, GATT, device_lock).
   The "vendor collections only" and timeout rules live here.
2. **Route**: how one device is reached (transport, PID, interface, report ID). Tried in the order Omni, dongle
   (the model's own receiver: own pid, unnumbered like the cable), cable, Bluetooth; the Omni is a receiver several
   routes go through (an omni route names its `receiver`; a dongle route may, when the model's own receiver has
   report IDs like the Omni: the SpeedNova 8K). Report IDs and packet lengths come only from the `Target`.
   Several models can share a report ID on one receiver: a receiver path is used for a model only if the
   receiver's pair list (devices.json `receivers[].pair_list`, read once per call, squire-core receiver.rs) holds
   one of its `paired_pids`; an unreadable list = only the first model per report ID (a tested one) is tried. On
   Windows the list goes to the receiver's own collection (COL01), found by the path's instance.
3. **Protocol**: ASUS v2 framing once: echo search, provisional `ff aa`, exchange, write_verified, save only on a
   match. Multi-chunk writes (each chunk echoed before the next), non-echo acks (`c0 81` -> `c0 82`), reads a write
   depends on made in the same session right before it (`12 06`, `12 04 03`). Echo match length per command:
   devices.json `"echo"` (default: the whole read incl. sub-command, 2 bytes of a write; lighting 4).
4. **Model = data**: devices.json (built into the Rust core, which checks it). "confirmed" commands are sent;
   "untested" ones (from a source, `"source": "g-helper"`) too, writes only once the user accepted untested writes
   for that model (`Sessions::accept_untested`, checked in `Sessions::exchange`); the rest only run as --dry-run.
   The model id (`keris-ii-origin`) keys all state and UI (targets, batteries, sessions, capability maps, readers,
   SettingsStore); `kind` (keyboard / mouse / gamepad) is only for icons and wording.
5. **Capabilities = code**: one module per capability (battery, profile, led_zones, dpi, polling, sensor, surface,
   power, kb_profile, kb_layout, kb_lighting, kb_sleep, kb_warning, per_key, pad_lighting, pad_vibration) with reads, parser, builders, byte
   check, read-back Change. A device's write allowlist = confirmed prefix + the owning capability's `allows()`
   (longest prefix wins: `51 31 04` polling, `51 31 06/0b` sensor, `51 31 00..03/09/0a` dpi).
UI: a page per model holds its capabilities (Linux: the core's `DeviceCapabilities` and options, `MouseCaps` /
`KbCaps`; Swift: `RustCore.mice[id]` / `RustCore.keyboards[id]`); each pending edit maps to one `Edit`: Show bytes
lists the core's `planned` packets for it on the settings as they will be, Apply runs `core::write(device, edit,
save)` (Swift: `RustCore.writeMouse` / `writeKeyboard`). No `set_*` in the windows. One
editor per capability plus a drawing per model id; without a drawing the plain stage (one card per zone). The
sidebar lists only devices found (incl. asleep, no access, Bluetooth only), "No devices found" + hint otherwise; a
model with no settings (battery-only keyboards) gets a status page. The trays (and the Mac menu bar) list only the
models found, asleep included; with none the label is empty and the menu says "No ASUS devices found" (owner
2026-12-24; squire-core `tray::shown`); `--demo` shows the owner's models only (no command
from a source; a model a user's report confirmed stays out).
The CLI picks a model per call: `--device ID`, else the only one of its kind, else the one connected.
Still bound to the bundled keyboard: the remembered lighting (per profile, not per model) and the keyboard drawing.
Window logic is tested without a toolkit, in squire-ui: pages/mouse_logic.rs and keyboard_logic.rs (pending edits,
changes, bytes).
Testing on the .deb: it carries every new file, squire --version / --list / --debug / --settings /
--keyboard-settings, Squire from the app grid (tray + window) and Settings… with both devices; on the Mac swift test, Helpers/squire, the app. A refactoring
keeps behaviour snapshots (tests/golden/, checked by the Rust tests) and --demo screenshots identical.
Checklist for a new installed file: linux/install.sh, linux/packaging/nfpm.yaml (one entry per file;
squire-cli/tests/packaging.rs checks the sources); then a Release run by hand on the branch. A change to devices.json or the options may change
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
- Linux tray + window (phase 9, 0.10): one process of the `squire` binary (ksni speaks D-Bus itself, so no GTK 3;
  the Python apps before needed two processes). The device lock (flock in XDG_RUNTIME_DIR, squire-io) serialises tray, window and CLI.
  One desktop entry io.github.phifogg.Squire (= app id) runs `squire --app`; launch at login `squire --tray`.
  Started from a VS Code terminal GNOME shows the VS Code icon, test from the app grid.
- Rust (since 2026-12-08, docs/rust-core.md): one Rust core + CLI replaced the Python and Swift cores, tested
  against devices.json, protocol.json and golden snapshots (exported once from Python); UIs native (uniffi into the
  Swift app; gtk4-rs + ksni on Linux). Phase 8 (0.9.0) removed both old cores, phase 9 (0.10.0) Python altogether:
  the repository has no Python left. Each phase needed the owner's go.
- Windows (owner, 2026-12-16; replaces "no app" of 2026-11-13): the Windows app, since 0.11.0 (docs/windows.md).
  Focus: system tray with peripheral battery levels and the low-battery warning, for ROG peripherals on desktops /
  non-ASUS machines (G-Helper covers ASUS laptops). No laptop controls.
- Licence: MIT stays (owner, 2026-12-16). GPL-3.0 would only add literal reuse of G-Helper code, which the Rust
  core does not need. Dependencies today: MIT / Apache-2.0 / Unicode-3.0 / Zlib / ISC / BSD-2-Clause / BSD-3-Clause, MPL-2.0 for
  uniffi only, CDLA-Permissive-2.0 for webpki-root-certs only, Unlicense for ksni only (rust/deny.toml)
- Icon: shield with a blade (`swift scripts/make-icon.swift` in `macos/`). No ASUS/ROG marks, fonts or artwork.

## Rules
- **Read-only by default, allowlist per device.** Only commands from devices.json marked confirmed (or untested,
  see below) are sent;
  the sessions' `packet(..., device)` (Rust) check the device's own reads and writes, and the report ID
  must be the device's (02 keyboard, 03 mouse, none wired unless the route names one: b0 on the Raikiri II). A mouse command never reaches the keyboard and vice versa.
  Writes need `write=True` and `is_allowed_write(command, device)`; tests assert exact bytes; `--dry-run` prints them.
- **Untested models** (devices.json status "untested", facts from G-Helper, docs/more-devices.md; owner
  2026-12-23): their reads are sent without the owner seeing each one; their writes only after the user accepted
  them for the model: the windows show a banner and ask once before Apply ("Write anyway", kept in
  state_dir()/untested.json on every platform), the CLI needs `--untested` per call. Every write sent to an
  untested model is logged per feature (read back matched / not / failed / saved) in state_dir()/device-report.json
  (squire-core report.rs, the sessions' write note); "Report…" on the banner (Linux, Windows, macOS) and `squire --report`
  show a report (fresh read with raw replies, firmware, that log, feature lines) and open a prefilled GitHub issue
  (.github/ISSUE_TEMPLATE/device-report.yml) in the browser: Squire sends nothing itself. A user's report promotes
  commands to confirmed (`confirmed_by`). A model counts as untested (banner, README table, `--models`) for an
  untested write, or for untested reads only when none of its commands is confirmed (`Device::untested_by`).
- **Any new command, read or write, is shown to the owner before it is sent**, and only once its bytes are known from
  a source or a capture. Writes only on an explicit click / CLI call, never in the background. Never send `50 02`
  (switch profile). Saves (`50 03` mouse, `50 55` keyboard) only with --save / Apply, and count only when echoed.
  `50 55` stores everything the keyboard holds in RAM, unsaved lighting included (found 2026-12-09).
  Unsaved changes live in RAM and are lost at off/on.
- Approved reads: keyboard `12 01`, `12 00`, `12 12`; mouse `12 07`, `12 00`, `12 04 00`, `12 04 02`, `12 04 03`,
  `12 03 00..02`, `12 06`.
  Omni receiver (report ID 01, its own collection): `a0 00 00` = paired devices (approved 2026-12-23,
  protocol.json `receiver.pair_list`). Untested models: see the rule above.
- Approved + confirmed mouse writes (sources: G-Helper facts, Armoury Crate captures in protocol.json `mouse_writes`):
  - LED zone `51 28 <zone> 00 <mode> <brightness %> <r g b> 00 00 00` (modes 00 static, 01 breathing, 02 cycle,
    04 react, 06 battery, f0 off). No LED speed (byte [11] is ignored by the Keris; AC has none either).
  - Power `51 37 00 00 <power-off> 00 <warning %>` (power-off 00..04 = 1/2/3/5/10 min, ff never; warning 10..50
    step 10; always both; read back 12 07 [5],[6]).
  - Angle snapping `51 31 06 00 <0/1>` (12 04 00 [16]); angle tuning `51 31 0b 00 <lo> <hi>` (signed LE16,
    -20..20 step 5; [18..19]); polling `51 31 04 00 <0..3>` (125/250/500/1000 Hz; [12] low 3 bits).
  - Lift-off / surface `51 35 00 00 <surface id> <lift-off 0/1> 00 <p1 p2 p3>`, surface + params from a 12 06 read
    made right before in the same session; `51 35 ff 00 ff <0/1>` only when that read shows no surface (ff). Only
    surface ids from AC's preset list (devices.json, `squire --list-surfaces`); an unknown id is refused
    (could be a custom calibration). Read-back must show the new value and the other one unchanged.
  - DPI `51 31 <stage 0-based> 00 <lo> <hi> <r g b>` (value (DPI-50)/50, X = Y, 100..42000 step 50, 4 stages;
    colour kept from a 12 04 03 read unless chosen; refused for a stage with X != Y), active stage
    `51 31 09 00 <1..count>`, stage count `51 31 0a 00 <1..4>` (12 00 [11] / [18]; never active > count). Squire
    writes only the changed field, never the whole block like AC.
  - Not approved: debounce `51 31 05`, mouse `51 36`, `51 29` (OpenRGB per-LED direct).
- Approved + confirmed controller writes (Raikiri II, approved 2026-12-24, ASUS Gear Link's `setPowerConfig`,
  confirmed by #101 with Gear Link showing the values): power `51 05 00 00 <sleep code> <warning %> <full-charge
  light>` (sleep codes as the mice', ff never; warning 0 = never or 10..50 step 10; the light 00/01 sent as the
  battery read right before shows it, [11], named `full_charge_light`; read back `12 04 00 00` [5], [6]), save
  `52 01` (Gear Link's `makeCommand(82, 1)`, not 50 03). The power capability's devices.json `layout` / `keep` /
  `save` describe it.
  Lights (approved 2026-12-28, Gear Link's `setLighting`, confirmed by #101: logo static, all zones breathing,
  all zones rainbow; the windows edit them since): reads `12 03 <01 left / 02 right / 03 logo> 00` ([4] effect,
  [5] brightness, [6..8] RGB, [9] direction, [10] random, [11] speed; Gear Link's `12 03 00 00`, whether the zones
  share one setting, is not used: the zones' own reads show it); write `51 04 <zone, 00 = all> 00 <effect> <brightness %> <r g b> <direction> 00 <speed>` (effects
  static 00, breathing 01, colour cycle 02, reactive 04, off f0 = brightness and colour 0; rainbow 03 / comet 05
  only to zone 00, with direction 00 / 01, else 00; speed slow 5a / normal 2d / fast 14; random never), read back
  per zone (zone 00: every zone), saved with `52 01`. As Gear Link's page: a colour for static, breathing,
  reactive, comet; a speed for rainbow; a direction for rainbow, comet (devices.json effect flags `color`, `speed`,
  `direction`).
  Vibration (approved 2026-12-29, Gear Link's `getVibrationLevels` / `setVibrationLevel`; confirmed by #101, the
  windows edit it since, `--set-vibration` on the command line): read `12 02 00 00` ([4] bottom left, [5] bottom right, [6] top left, [7] top right, 0..100 %); write
  `51 03 <motor 00..03, same order> 00 <level %>`, one per motor changed, read back (the other motors unchanged),
  saved with `52 01`. Device info (approved 2026-12-31, Gear Link's `getGamepadDeviceInfo`, untested, #106): read
  `12 00 00 00` ([4..7] LE32 version: the dongle's over the dongle, the controller's on the cable; [8] profile
  count; [10] active profile 0-based; [11..14] the controller's version over the dongle), shown read-only (profile
  "2 of 5", firmware). Not approved: `51 08` (Aura Sync), `51 09` (test buzz: runs until a second packet stops it),
  `52 00` (switch profile), `52 02` (reset profiles).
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
    (columns 0..14, rows 1..5; ids from the core's per_key layout, ISO 69 / ANSI 68 keys). Reply `c0 82 <n> 00`, each
    acked before the next. Stops the effect animation, blocks profile switching, 12 00 [9] keeps the saved effect;
    an effect write ends it. RAM only: `50 55` stores nothing, so Squire refuses --save with it.
- **Bluetooth**: devices paired directly expose HID-over-GATT input collections only (no vendor page, no 12 xx).
  Squire reads only GATT Battery Level (180F / 2A19) of devices the OS already holds connected: never scans, pairs
  or subscribes; no charging flag or warning level. macOS: CBCentralManager (permission prompt) is created only when
  IOKit lists a Bluetooth PID. Linux: BlueZ's `org.bluez.Battery1` via `busctl --json=short call org.bluez /
  org.freedesktop.DBus.ObjectManager GetManagedObjects`, only when a device has no HID value, mapped by Modalias
  `usb:v0B05p1B08` / `p1C0F`. Windows: `DEVPKEY_Bluetooth_Battery` of the `BTHLE\DEV_<address>` node (squire-io
  windows_bt, CfgMgr32), pid from its `BTHLEDEVICE` service nodes, only without `DN_DEVICE_DISCONNECTED` (Windows
  keeps a stale level after the device leaves). HID values win over Bluetooth. The vendor service FFF0 (FFF1 write, FFF2 / FFF4
  read+notify) is probably the command channel: never send anything there until captured from AC.
- Only open vendor-defined HID collections (usage page >= 0xFF00), never keyboard/mouse input collections. Linux: a
  hidraw node is a whole interface, opened only if *every* top-level collection is vendor-defined (Omni iface 3
  mixes them: skipped; the Bluetooth node is skipped the same way).
- Linux: never hidapi's libusb backend (no usage pages, detaches kernel drivers); squire-io reads hidraw directly.
- Linux GUI: the VS Code snap injects GSETTINGS_SCHEMA_DIR etc., which makes GTK abort; keep `unsnap_environment()`
  (squire-gtk, before GTK starts).
- hidapi: `read(n, 0)` blocks forever. Always pass a timeout > 0 (tests assert this).
- IOKit: never reuse an IOHIDDevice for more than one query (report callbacks cannot be removed: use-after-free).
  Fresh device from the service per query, never open the manager, free buffers only after the device is released.
  (Any IOKit code of our own; the core reads through hidapi.) Regression check: `squire --repeat 60` must not crash.
- **Network**: the only request is the firmware check (squire-core / squire-io firmware; vectors
  in protocol.json `firmware`): on `--check-firmware`, the top bar button of the settings window's "Firmware
  updates" page (sidebar entry below the devices; not in the menu, owner's choice), or daily if "Check daily" is on
  (off by default; owner 2026-12-04). The daily check runs in the tray / menu bar app: a day after a success, an
  hour after a failure or an asleep device; the switch lives in state_dir()/firmware.json (Linux, Windows: window writes,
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
- One product version: `[workspace.package]` in rust/Cargo.toml (stated there first, tools/version.sh; every crate
  inherits it, Cargo.lock follows), `MARKETING_VERSION` in macos/project.yml and the metainfo's newest `<release>`.
  tools/check-version.sh checks them on every push, release.yml before it builds; change them with
  tools/bump-version.sh.
  Pre-releases are semver (`0.7.0-alpha`): a `type="development"` metainfo release, replaced by the next bump.
- **Every build that is not a release says which build it is** (owner, 2026-12-16): semver build metadata
  `0.7.0+<branch>.<YYYYMMDD>.<sha7>[.dirty]` (tools/build-id.sh, also in CI runs by hand), in the
  package version, `squire --version` and the Linux About window (SQUIRE_BUILD, the build.rs of squire-cli and
  squire-gtk). Only a clean checkout at tag v<version> builds without it.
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
| Omni itself (01) | `a0 00 00` | [2] paired devices, slots from [4]: LE16 pid (1b06 Falchion RX LP, 1c0e Keris II Origin), report ID, ? (04/05); 00 00 ends |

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
check for the Keris + its Omni); 0.7–0.10 one Rust core (docs/rust-core.md; no Python left, Ubuntu 22.04 and Debian
12 dropped with 0.10); 0.11.0 the Windows app (docs/windows.md: tray, Bluetooth battery, CLI, settings window on
Windows 11, zip and installer). Details in git history and PRs.
- [ ] Stage 5: a second model as proof, ideally another ASUS mouse on the same protocol (a Reddit user may test;
      the owner asks then)
- [ ] Windows, still open (docs/windows.md): the installer on a PC without the Windows App Runtime, Windows 10,
      whether Windows' Bluetooth level follows the device (W-C). Later: winget, code signing, arm64
- [ ] Configure the buttons of mouse and keyboard (media keys, ...): a new capability in devices.json, the core and all
      three windows. No command known yet: bytes from a source or an Armoury Crate capture first, then the owner's
      approval (Rules)
- [ ] Animate keyboard effects in the drawing (raindrop, rainbow, ripple, starry night, ...) with the chosen
      speed / direction / colours; static effects stay a glow
- [ ] Widget (WidgetKit) sharing values with the app via an App Group (needs a development team); no USB in the widget
- [ ] Battery history log (CSV: time, percent, charging, mV per poll) to check whether % steps down while mV drifts
      (keyboard stayed at 78 % a day while mV went ~4088 -> ~4080); later "time remaining"
- [ ] Firmware check for the keyboard: AC's channel needs a per-request token (see Protocol, Firmware updates), so
      no source for now. Applying firmware stays out (Windows tools only; a flasher of our own could brick a device)
- [ ] Motherboard: shown read-only on Linux (squire-io board.rs, squire-ui pages/board.rs; 2026-12-07); its lighting / sensors need SMBus and a
      kernel driver (OpenRGB's domain), not planned. No tray entry, not on macOS
- [ ] Updates of Squire itself: at least a check of the newest GitHub release with a notice, maybe automatic updates (per
      platform: the Mac app is not notarized, the Windows setup not signed, Linux has packages / a PPA). A second network
      request: the Network rule needs the owner's decision first (when it asks, on or off by default)
- [ ] More devices from G-Helper's `app/Peripherals/*/Models`: device facts only (names, PIDs, interface, report
      ID, DPI range, polling, zones, feature flags) into devices.json with a per-device source note, never code.
      Asked Serge / IceStormNG first: https://github.com/seerge/g-helper/discussions/6432 (2026-12-16). Imported
      commands stay unconfirmed until a user with the device confirms them
- [ ] Linux: KDE Plasma, Waybar/Polybar module using `--json`; rpm not tested on Fedora. App Center's "Manage"
      lists snaps and .debs opened in it, not apt-installed packages; its own AppStream reader ignores
      /usr/share/metainfo (checked 2026-12-05), so icon, licence and publisher need a repository (PPA)
- [ ] Next: Launchpad PPA (owner, 2026-12-24: soon; apt updates for Ubuntu, and App Center / GNOME Software then
      show licence, screenshots and publisher, which they do not for a local .deb; needs a `debian/` source package
      next to nfpm.yaml, kept in sync, GPG-signed uploads, built per Ubuntu release; Fedora's equivalent is COPR).
      Snap: no (hidraw needs Store approval for a `hidraw` / `custom-device` slot). Flatpak: not now (owner,
      2026-12-24: preferred in principle, but `--device=all` plus a udev rule set up by hand is not a good install;
      the plain packages stay)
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
Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml` (tests + builds on macOS, Linux and Windows) and creates a
**draft** release with eight files (Mac zip, .deb and .rpm for amd64 and arm64, the Windows zip and installer, and one SHA256SUMS
made from the build scripts' .sha256 files; GitHub lists 10 files before "Show all"), after every Linux
package was installed and run on Debian 13, Ubuntu 24.04 / 26.04 and Fedora, the window included (job `install`). The owner writes "What's new" and publishes;
never publish the draft unless asked.
```sh
tools/bump-version.sh X.Y.Z [YYYY-MM-DD]   # rust/Cargo.toml + .lock, project.yml, metainfo <release>
# review, merge, then:
git tag -a vX.Y.Z -m "Squire X.Y.Z" && git push origin vX.Y.Z
```
- Release notes template: `.github/release-notes.md` (`{{VERSION}}` replaced). Re-running replaces the files.
- `ci.yml` = what a PR needs (code quality, it builds, tests): the Rust job (fmt, clippy, test incl. packaging
  checks, doc; Linux + Windows, which builds the Windows tray and window; Linux also tools/check-version.sh,
  squire-gtk and the gui build) and cargo-deny, once per PR (pull_request; a newer push cancels the running one) and
  on pushes to main. Required check: `rust (ubuntu-latest)`. No macOS and no release.yml in PRs (owner, 2026-12-23:
  Mac runners are scarce; packaging and install tests are release work): `swift test`, the Rust checks on macOS, the
  app, the packages and their install tests run for a tag or Actions > Release > Run workflow (any branch:
  everything, no release, Artifacts 7 days, `+<branch>.<date>.<sha7>`); run it before merging a change to
  packaging, windows/ or macos/. A Rust update = new channel in rust/rust-toolchain.toml + rust-version.
- GitHub deletes a PR's head branch on merge; locally `git branch -d` and `git fetch --prune`.
- nfpm and Inno Setup are pinned in release.yml (version + sha256); update both values together.
- Local builds: `macos/scripts/build-release.sh` -> `macos/dist/`, `linux/build-packages.sh` -> `linux/dist/`,
  `windows/build-zip.ps1` -> `windows/dist/` (MSVC + VS Build Tools; the zip is not signed: SmartScreen warns once).
- The app is ad-hoc signed, not notarized. Launch at login from a downloaded copy works (owner, 2026-12-16).
