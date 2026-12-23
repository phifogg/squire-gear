# Windows app

Status (2026-12-23): **released in 0.11.0.** Spikes W-A, W-B and W-C and steps 1-6 done (tray, Bluetooth battery,
CLI, settings window, zip, installer); the release job built, installed and tested the zip and the installer.
Still open:
- The installer on a PC without the Windows App Runtime (its "missing" path is only checked against a build that
  asks for 99.0.0).
- Windows 10: tray and CLI should run, the settings window needs Windows 11; not tested.
- W-C recheck: does Windows' Bluetooth level (`DEVPKEY_Bluetooth_Battery`) follow the device when the level drops?
- [Later](#later): arm64, winget, code signing.

The rest of this file is the plan as it was carried out, kept for its decisions and measurements. Each step needed
the owner's go, like the phases of [rust-core.md](rust-core.md).

## Goal
A Windows tray app for ROG peripherals on desktops and non-ASUS machines (CLAUDE.md, Direction): battery level and
charging state of each device, the low-battery warning, Bluetooth battery included. Shipped as a ZIP with the
executables; then the settings window (step 5) and an installer. Not in scope: writes from the tray, laptop
controls (G-Helper covers ASUS laptops).

## Ground rules
- Everything in CLAUDE.md "Rules" holds on Windows too: read-only by default, only vendor-defined HID collections,
  never `50 02`, no writes in the background (the tray only reads), Bluetooth never scans, pairs or subscribes.
- The Rust core does the work: squire-core unchanged where possible, the Windows OS code in squire-io (like hidraw
  on Linux, hidapi on macOS), the tray in a new crate `squire-win` (like squire-gtk on Linux).
- Each step = its own branch + PR, merged with CI green on Linux, macOS and Windows.
- Development on Linux: code, `cargo check` / `clippy` for the Windows target (cross), tests on fake devices.
  Hardware tests by the owner on Windows with the build from a Release run by hand (Artifacts).

## Open decisions
1. **Tray library**: decided (owner, 2026-12-22): `tray-icon` (tauri-apps, MIT / Apache-2.0, menus via `muda`),
   not our own Win32 code on `windows`. The comparison below.
2. **Bluetooth battery source**: (a) the device property `DEVPKEY_Bluetooth_Battery` that Windows keeps for a
   connected device (SetupAPI / CfgMgr, no GATT connection of our own), or (b) WinRT GATT: `BluetoothLEDevice`,
   service 180F, characteristic 2A19, one `ReadValueAsync`. Decided (owner, 2026-12-22, after spike W-C): (a).
   Windows fills it for both devices; (b) stays a fallback only if (a) turns out not to follow the device.
3. **Executables**: one binary cannot be both a console program (the CLI prints to the terminal) and a GUI program
   (no console window flashing up at login). Proposal: two in the ZIP, `squire.exe` (CLI, console subsystem) and
   `squire-tray.exe` (`windows_subsystem = "windows"`). Not `Squire.exe` next to `squire.exe`: Windows file names
   ignore case.
4. **Toolchain**: release and CI on `windows-latest` with MSVC (native, no cross tools). Locally on Linux
   `x86_64-pc-windows-gnu` with mingw-w64 for check / clippy / a test build (`ring` needs a C compiler for the
   target). arm64 Windows (`aarch64-pc-windows-msvc`) later, when someone asks.
5. **Coexistence with Armoury Crate**: AC's services hold the same HID collections and poll the devices. Every
   opener gets every reply (the ratbagd problem on Linux). Spike W-B measures it; possible answers: the echo
   search already ignores foreign replies, a hint in `--debug` when AC runs, or "close AC" in the README.
   Answered by W-B (2026-12-22): no foreign replies and no failed read with AC's services running, its app open and
   in use, or its services stopped. Nothing needed beyond the echo search.

### Tray: tray-icon vs. own Win32 code
| | `tray-icon` (+ `muda`) | own code on `windows` |
|---|---|---|
| Code of our own | small: icon, tooltip, menu items, events | ~500 lines: hidden window, window procedure, `Shell_NotifyIconW`, `CreatePopupMenu` / `TrackPopupMenu`, message loop, mostly `unsafe` |
| Maintained by | Tauri (large user base, Windows / macOS / Linux) | us |
| Menu | check items, separators, submenus, disabled lines (device lines) | all of it by hand |
| Event loop | needs a Win32 message loop on the tray's thread; a small one of our own is enough (no winit / tao needed) | ours anyway |
| Explorer restart | handled (re-adds the icon on `TaskbarCreated`) | by hand |
| Icon per DPI, dark / light taskbar | icon from RGBA; dark / light by us (both) | same, by hand |
| Notifications | none built in: a separate crate or `windows` (both) | balloon (`NIF_INFO`) possible on the same icon: Windows 10/11 shows it as a toast, no AppUserModelID needed |
| Dependencies | more crates (muda, its deps), checked by cargo-deny | `windows` only (needed anyway for HID / Bluetooth / registry) |
| Later settings window | does not help (any UI toolkit can be added) | does not help |

Decided: `tray-icon`, matching "reuse existing crates" (rust-core.md, ground rules), with notifications as the
open question: a balloon through the tray icon needs the raw `NOTIFYICONDATAW`, which tray-icon does not expose.
Hence notifications via WinRT toasts (`windows` crate or `tauri-winrt-notification`, MIT / Apache-2.0), which for an
unpacked exe need an AppUserModelID (a Start menu shortcut carrying it; without one Windows shows the toast under
PowerShell's name). Decided in step 3.

### Settings window: which toolkit (step 5, decided 2026-12-22)
| | WinUI 3 (`windows-reactor`) | egui (`eframe`) | Slint |
|---|---|---|---|
| Version, licence | 0.101, MIT / Apache-2.0 | 0.38, MIT / Apache-2.0 | 1.19, GPL-3.0 or Slint's own licences (royalty-free with attribution): needs an exception in deny.toml |
| Look | real Windows 11 controls, theme, accent colour, Mica | its own | its own widgets with styles |
| Maintained by | Microsoft (windows-rs, same release as our `windows`) | community, large user base | a company |
| Stability | preview: "public APIs may change" | breaking releases, long record | 1.x |
| Controls we need (sidebar, combo, slider, switch, colour picker, dialogs) | all there | most; sidebar and rows by hand | most; no check done for a colour picker |
| Extra files | Windows App Runtime 2 (below) | none | none |

Only WinUI was built and measured; egui and Slint: crate data and licences looked up, the rest is general knowledge, untested.

Decided (owner, 2026-12-22): `windows-reactor`, as the native UI of this platform, like SwiftUI on the Mac and libadwaita on Linux.
Spike on the owner's PC (demo data from protocol.json, nothing sent; release build):
- The mouse page (sidebar, drawing with clickable zones, effect, brightness, colour, switch, Apply) in about 90
  lines. Window created about 0.2 s after start. Memory while open: 50-65 MB of RAM of its own (private working set),
  90-125 MB committed; an empty WinUI window needs the same, so it is the toolkit, not our page. squire-tray: 3 MB.
- `drawings/mouse.rs` works unchanged. WinUI's SVG renderer ignores the blur filters (no LED glow); `resvg` to a PNG
  draws it correctly in about 15 ms at 2x. resvg needs BSD-2-Clause (`arrayref`) in deny.toml.
- Texts built into controls follow the Windows language ("Ein" on the switch): set ours, the app is English.
- The application root has no public way to get a message from another thread (only windows do), and the crate treats
  panics as fatal.

Follow-ups of the choice:
- **Own process**: the tray stays as it is (1.9 MB, tray-icon; 3.9 MB since it runs the daily firmware check, for TLS) and "Settings…" starts a separate exe, so the window
  costs memory only while open and a crash in the preview toolkit cannot take the tray down. A second start must
  bring the open window to the front.
- **Runtime**: not bundled (owner, 2026-12-22). The window uses the installed Windows App Runtime 2 (windows-reactor
  0.101 targets 2.6.4), its exe is about 6 MB. The installer of the next phase checks for the runtime before it
  installs Squire. Until then the tray's "Settings…" checks and says what to install; tray and CLI never need it.
  Not tested yet on a PC without the runtime. (Bundled it would be 65 MB in about 120 files, 25 MB zipped.)
- **Pinned version** (`=0.101.x`), updated on purpose, because the API may change.

Order of work:
1. Shared window logic: `pages/*_logic.rs`, `pages/{board,firmware}.rs`, `drawings/` and `core.rs` moved from
   squire-gtk to the new crate `squire-ui`, used by both windows (branch windows-step5). The only additions: Windows'
   Bluetooth levels in `read_batteries`, and "squire:" instead of "squire-gtk:" in front of its error lines.
2. Window with sidebar, mouse and keyboard page, read-only, with `--demo` and `--screenshot`. Done 2026-12-22: crate
   `squire-winui`, program `squire-settings.exe` (not in the zip before part 4). It never calls `core::write`. The page
   state and wording (`Page`, `MousePage`, `KeyboardPage`, status texts) moved to squire-ui too. Checked on the owner's
   PC through UI Automation (buttons, hotspots, sidebar), one instance, and against the real devices. Lessons:
   `run_window` before the window exists is dropped although it returns true, so the window asks until it has the
   handle; windows-reactor itself says when the runtime is missing and links Microsoft's download page (not tested
   yet on a PC without it).
3. Editors, Show bytes, Apply / Revert. Done 2026-12-22, the writes tested by the owner on
   the devices. The editors are data (`editors.rs`: the rows of a zone and what each change does to
   the page, tested everywhere), `controls.rs` draws them. Apply's run and its result, the switch between effects and
   per-key colours, presets and the sample edits of `--screenshot` moved from squire-gtk to squire-ui
   (`pages/apply.rs`), so both windows write the same way. Differences from Linux: while Apply runs the editors are
   off, and closing the window waits for a running Apply; an LED effect Squire cannot write shows no brightness or
   colour until another one is picked. One fix for both: an Apply that ends without a result is no longer reported as
   saved.
4. "Settings…" in the tray, firmware page, zip and release job, README. Done 2026-12-22, tried by the owner.
   - "Settings…" starts `squire-settings.exe` from the tray's folder. No runtime check of its own: the window's program
     says what is missing and offers Microsoft's download page (winget: `Microsoft.WindowsAppRuntime.2`).
   - The window needs **Windows 11**: windows-reactor attaches the runtime with `TryCreatePackageDependency` (build
     22000 and later) and links it at load time, so on Windows 10 the program would not load. The tray checks the
     build and says so; tray and CLI are unaffected. Not tried on a Windows 10 PC.
   - Firmware page: sidebar entry below the devices as on Linux, "Check for new firmware" on the page itself. No toast
     for a version the page shows. "Check daily" (off by default) is run by the tray, as on Linux.
Then the next phase: an installer.

## Spikes (on the owner's Windows machine, read-only)
- **W-A, build** (done 2026-12-22, branch windows-wa): CI's Rust job runs on `windows-latest` too (fmt, clippy,
  test, doc; ~3 min); locally `cargo clippy --target x86_64-pc-windows-gnu --all-targets` with mingw-w64 is clean.
  The whole default workspace builds for Windows unchanged (squire-ffi and uniffi-bindgen included), and every
  golden vector and session test passes there. Two fixes: `.gitattributes` keeps LF in every checkout (the
  packaging checks compare file contents; Git for Windows checks out CRLF), and the lock test's "unusable path"
  is a path under a plain file (`/proc/...` is creatable on Windows). Found for step 1: `squire_io::system()`
  returns "no HID transport" on Windows; `state_dir()` uses `HOME`, which Windows does not set (it would be a
  relative `Library\Application Support\squire-gear`); hid-spike has no backend on Windows yet (W-B needs its hidapi
  backend enabled there first).
- **W-B, HID**: `hid-spike --backend hidapi` on Windows: list the collections of the Omni (one path per top-level
  collection on Windows, with its usage page) and both cables, read both batteries via the Omni and the cable,
  `--repeat 60`. Once with Armoury Crate's services running, once stopped. Questions: shared open works, write
  length per collection (Windows wants the report's full output length), unnumbered reports on the cable, foreign
  replies.
  hid-spike on Windows (2026-12-22): hidapi backend (bundled C hidapi, the default there), the device lock in
  `%LOCALAPPDATA%\squire-gear`, and since Windows gives every top-level collection its own path, a read opens only
  vendor collections of the protocol's interface (Omni 2, keyboard cable 1, mouse cable 0). Built on Linux with
  `cargo build --release --target x86_64-pc-windows-gnu -p hid-spike` (system DLLs only). On Windows, in this
  order:
  1. `hid-spike --list`: every entry of vendor 0b05 with interface, usage page and usage; nothing opened or sent.
  2. `hid-spike --debug`: one battery read of both devices (only the approved `12 01` / `12 07`), with each reply.
  3. `hid-spike --repeat 60`: stability and memory.
  Each with Armoury Crate's services running and stopped, via the Omni and on the cable.
  Results via the Omni (owner, 2026-12-22, firmware keyboard 05.00.13 / mouse 01.00.10 / receiver 07.00.08):
  - `--list`: the Omni's interface 2 = three paths (Col01 ff02, Col02 ff00, Col03 ff01), only these are used;
    interfaces 0, 3 (input collections and vendor pages ffc0..ffc2) and 4 are never opened. Also listed: `0b05:1939`
    "AURA LED Controller" (the motherboard's, page ff72), never opened.
  - Each collection takes only its own report ID: ff02 = 01, ff00 = 02 (keyboard), ff01 = 03 (mouse). A write with
    another report ID fails at once (hidapi gives an empty error text), so the spike's in-order search costs one
    failed write for the keyboard and two for the mouse per read. Step 1: pick the collection by usage page from
    the report ID (02 -> ff00, 03 -> ff01) instead of trying each one.
  - 64-byte writes (report ID + command) work; replies carry the report ID at [0] like hidapi on macOS. Keyboard
    `02 12 01 00 00 00 50 03 01 00 14 50 ec 0f`: 80 %, sleep 5 min, not charging, warning 20 %, 4076 mV ([7] = 01,
    not documented). Mouse `03 12 07 00 00 57 02 14 c2 0f 00`: 87 %, power-off 3 min, warning 20 %, 4034 mV.
  - Shared open works and no foreign replies or `ff aa` arrived, also with the Armoury Crate app open and in use
    (owner clicking through it during the run): results unchanged.
  - `--repeat 60`: 60/60 with both values, 236..314 ms per read, rss 5364 -> 5732 KB (no growth trend).
  Keyboard on the cable (owner, 2026-12-22, mouse still via the Omni):
  - `--list`: `1b04` has five interfaces; only iface 1 (one collection, ff00) is used. Iface 0 and 3 (keyboard
    input), iface 2 (000c, 0001 and vendor ffc0 in one interface) and iface 4 (0059) are never opened.
  - The 65-byte unnumbered write (`00 12 01`, padded) works; the reply has no report ID (echo at [0]), like hidapi on
    macOS: `12 01 00 00 00 50 03 01 01 14 50 3a 10`: 80 %, charging ([8] = 01), sleep 5 min, warning 20 %,
    [11..12] = 4154 mV while charging. [7] = 01 again, as via the Omni. The cable route is tried first and answers,
    so no write to the Omni goes out for the keyboard.
  Mouse on the cable (owner, 2026-12-22, keyboard back on the Omni):
  - `--list`: `1c0c` has two interfaces. Iface 0 = one collection, ff01: used. Iface 2 mixes 000c, 0001/0080,
    vendor ffc1 and a keyboard collection (0001/0006): never opened. On Windows iface 0 holds no input collection,
    a hint for the open Linux question whether the Keris' iface 0 hidraw node is vendor-only (not proof).
  - The unnumbered 65-byte write works; reply without report ID: `12 07 00 00 57 02 14 6b 10 01`: 87 %, power-off
    3 min, warning 20 %, [7..8] = 4203 mV, charging ([9] = 01). The cable is tried first, so the Omni gets no
    mouse write.
  `--repeat 60` per cable (the other device via the Omni): mouse on the cable 60/60, 257..327 ms, rss 5368 ->
  5684 KB; keyboard on the cable 60/60, 287..345 ms, rss 5368 -> 5672 KB. No missed read, no growth trend.
  Armoury Crate's services stopped (keyboard on the cable, mouse via the Omni): `--debug` and `--repeat 60` the
  same, 60/60, 301..351 ms after a first read of ~500 ms (also in the single `--debug` run; a cold first open, not
  seen with AC's services running), rss 5368 -> 5660 KB.
  **W-B conclusion** (done 2026-12-22): hidapi works on Windows for both routes, with or without Armoury Crate,
  no foreign replies, no leak. For step 1: open only the vendor collection of the protocol's interface, and on the
  Omni pick it by usage page from the report ID (02 -> ff00, 03 -> ff01) instead of trying each; write 64 bytes
  numbered / 65 unnumbered as on macOS; replies keep the report ID only when numbered. Decision 5 (coexistence with
  AC) needs no hint or workaround.
- **W-C, Bluetooth**: both devices paired directly with Windows: does `DEVPKEY_Bluetooth_Battery` carry the level,
  does it follow the device's value, and does a GATT read of 2A19 work while Windows' HID driver holds the device.
  Answers decision 2.
  Results (owner's PC, 2026-12-22, both paired as BLE with Windows, Armoury Crate installed):
  - Both connect as BLE (HID over GATT): `BTHLE\DEV_<address>` per device plus one `BTHLEDEVICE` node per GATT
    service, named `..._DEV_VID&020B05_PID&1B08` (Falchion) / `PID&1C0F` (Keris): 1800, 1801, 180A, 180F (battery),
    1812 (HID) and a vendor service FFF0. The PIDs match devices.json; no HID collection of ours appears (BLE HID
    goes through Windows' HOGP driver), so the vendor HID commands do not apply over Bluetooth.
  - (a) `DEVPKEY_Bluetooth_Battery` (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`) on the `BTHLE\DEV_...` node: Keris
    87, Falchion 80, the same as the HID reads earlier that day. Read with `Get-PnpDeviceProperty`, nothing sent.
  - (b) WinRT GATT: `BluetoothLEDevice.FromBluetoothAddressAsync`, service 180F, characteristic 2A19 (properties
    Read, Notify), `ReadValueAsync(Uncached)`: Success, 1 byte each, `57` = 87 %, `50` = 80 %. Works while Windows'
    HID driver holds the device.
  - Neither source has a charging state (2A19 is the level only).
  Decision 2: (a) (owner, 2026-12-22): no device traffic, no WinRT async. Still open: does (a) follow the device when the level changes (presumably Windows updates it from
  2A19's notifications, not verified; recheck after the level has dropped a step).

## Steps
1. **squire-io on Windows + the CLI** (after W-A, W-B): hidapi as the Windows transport (vendor collections only:
   usage page >= 0xFF00 per path), `state_dir()` = `%LOCALAPPDATA%\squire-gear`, the device lock in it (`File::lock`
   works on Windows), `send_notification` without a tool (no-op until step 3), `os_error_text` for Windows errors.
   `squire.exe --list / --debug / --settings / --keyboard-settings` on the devices (owner). CI: a Windows job with
   fmt, clippy, test.
   Done 2026-12-22 (branch windows-step1), built and tested on the owner's PC (MSVC, VS 2022 Build Tools):
   squire-io uses the macOS hidapi backend on Windows too (no run-loop thread there), state folder and device lock in
   `%LOCALAPPDATA%\squire-gear`, notifications a no-op. `os_error_text` needed no change (std's text works). No
   usage-page shortcut: the session tries the Omni's three vendor collections in order, and a wrong report ID fails
   at once (`-> -1` in `--debug`), a few ms per read. fmt, clippy -D warnings, test, doc pass on Windows. Via the
   Omni: battery (plain, `--json`, `--debug`) 80 % / 87 %, `--settings` (firmware 01.00.10 / receiver 07.00.08,
   DPI stages, polling, LEDs, lift-off, power) and `--keyboard-settings` (05.00.13, CH-DE, starry night, sleep 5
   min) all read and parse. With both devices on Bluetooth the Omni answers `ff aa` and the CLI shows an error
   (until step 2).
2. **Bluetooth battery** (after W-C): squire-io `windows_bt` reads `DEVPKEY_Bluetooth_Battery` of the
   `BTHLE\DEV_<address>` node (CfgMgr32, decision 2) whose service nodes carry `VID&020B05_PID&<pid>`, only when a
   device has no HID value, mapped by the Bluetooth PIDs from devices.json; no charging state over Bluetooth; the level rule from squire-core (`gatt_battery`,
   like BlueZ). Owner test: both devices via Bluetooth.
   Done 2026-12-22 (branch windows-step2): squire-io `windows_bt` lists the present `BTHLEDEVICE` service nodes
   (CfgMgr32 via windows-sys), takes vendor, pid and address from their ids, and reads the parent `BTHLE\DEV_...`
   node's status and battery. Windows keeps a paired device's node "present" and its last level after it has left
   Bluetooth (receiver or off): spike follow-up showed `DN_DEVICE_DISCONNECTED` (0x02000000 in the node status) is
   the bit that flips when the device connects, so only nodes without it count. `squire --debug` logs both cases.
   On the owner's PC: Keris on Bluetooth, Falchion on the Omni -> `Keris 87% (bluetooth, ok)`, `Falchion 80% (omni,
   ok)`, the Falchion's stale Bluetooth level ignored; `--list` shows the Bluetooth line; `--json` raw
   `BTHLE\DEV_<address> Battery=87`.
3. **The tray** (`squire-win`, binary `squire-tray.exe`): icon (the shield, light / dark taskbar), tooltip
   "Keyboard 78 %, Mouse 80 % (charging)" (the Windows tray has no label next to the icon), the menu with each
   device's lines (the same text as the Linux tray; shared code moves from squire-gtk into squire-core where it
   has no GTK in it), Refresh now, Notify when low, Launch at login (`HKCU\...\CurrentVersion\Run`), About, Quit.
   Polls like the Linux tray; low-battery notice via the core's rule + `notified.json`, once per discharge. One
   instance (named mutex). Settings in `%APPDATA%\squire-gear\settings.json`. Daily firmware check: a later step,
   if wanted.
   Done 2026-12-22 (branch windows-step3), tested on the owner's PC: crate `squire-win`, binary `squire-tray.exe`
   (`windows_subsystem = "windows"`), tray-icon 0.28 on a Win32 message loop of our own (no winit). The icon is
   drawn at runtime from linux/icons/squire-gear-symbolic.svg's path (no image files), at the system's small-icon
   size, white on a dark taskbar and black on a light one (`SystemUsesLightTheme`, checked every 5 s). The menu and
   tooltip text come from the new `squire_core::tray` (device lines moved out of squire-gtk, which now calls it).
   A worker thread reads every 60 s and on Refresh now, HID first then Windows' Bluetooth level. Toasts via WinRT
   under the AppUserModelID `io.github.phifogg.Squire`, registered in `HKCU\Software\Classes\AppUserModelId`
   (display name "Squire"): an unpackaged exe needs no Start menu shortcut with this; one toast per device (tag).
   Launch at login = `HKCU\...\Run` value "Squire" (re-pointed when the exe moved), one instance via a named mutex,
   settings.json in `%APPDATA%\squire-gear`. Menu: device lines, Notify when low, Launch at login, Debug
   (notifications, last update, test notification, reset), Refresh now, About Squire, Quit. Owner: tray in the
   overflow area, tooltip, menu and test toast work. No "Settings…" yet: the owner wants it with the settings
   window (step 5).
4. **ZIP + release**: `Squire-X.Y.Z-windows-x64.zip` (squire.exe, squire-tray.exe, LICENSE, README.txt) + `.sha256`
   from release.yml; version resource and icon in both exes (`winresource` or `embed-resource`), the build id for
   non-release builds (tools/build-id.sh), tools/check-version.sh unchanged (the exes inherit the crate version).
   README: install = unzip, start squire-tray.exe; SmartScreen warns about an unsigned exe ("More info", "Run
   anyway"). CLAUDE.md: layout, commands, rules for Windows.

   Done 2026-12-22 (branch windows-step4): `windows/build-zip.ps1` (PowerShell 5.1 and 7) builds both exes with
   the build id (BUILD_SUFFIX, else tools/build-id.sh via Git for Windows' sh), checks `squire --version`, and zips
   one folder `Squire/` (squire.exe, squire-tray.exe, LICENSE.txt, README.txt from `windows/`) with entries named
   `Squire/<file>` (Windows PowerShell 5.1's Compress-Archive writes backslashes, which unzip elsewhere reads as part
   of the name) plus a sha256sum-style `.sha256`. Version resource + icon via `winresource` in both build.rs
   (rust/build/windows_resource.rs; the .ico assembled from the Mac app's PNGs, ProductVersion with the build id).
   release.yml: job `windows` on windows-latest (zip, then the unzipped squire.exe runs `--version` and
   `--list-surfaces`), the draft expects 12 files. Release notes and README have a Windows section. Checked locally:
   Explorer shows the icon and Details, `sha256sum -c` passes, the unzipped CLI runs.

5. **Settings window** (owner, 2026-12-22, after the tray): the window of Linux and macOS (devices left, drawing
   with zones, editors, apply bar), opened from the tray's "Settings…". First decision: the UI toolkit, weighed
   like decision 1: WinUI 3 via `windows-reactor`, comparison and spike above. Everything behind it is
   the core's JSON calls (`api`), as for
   squire-gtk and the Mac app.

6. **Installer** (started 2026-12-22): `Squire-X.Y.Z-windows-x64-setup.exe` + `.sha256` next to the zip, made from the
   zip's files (`windows/build-installer.ps1` runs `build-zip.ps1`, then compiles `windows/setup.iss`).
   - Tool: Inno Setup 6.7 (one script, one exe, per-user installs, scriptable checks). WiX / MSI suits managed
     company installs, and its per-user support is weaker; MSIX must be signed, which Squire is not.
   - Per user, no admin rights, `%LOCALAPPDATA%\Programs\Squire`. Start menu: "Squire" (tray) and, on Windows 11,
     "Squire Settings". "Launch at login" is a box, off by default, shown only without an existing Run entry.
   - Runtime check before anything is installed: the window's own question to Windows
     (`TryCreatePackageDependency`, 2.6.4 or newer, x64). Missing: open Microsoft's page and wait, install without it,
     or cancel. Setup downloads nothing (CLAUDE.md, Network). Silent: installs without it. The version is
     windows-reactor's, so it changes with that crate.
   - A running tray is ended with the new `squire-tray --quit` (a named event, then waits for the process), by setup
     and uninstaller. An open settings window has to be closed by the user: it may be writing.
   - Uninstall removes the program, the shortcuts, the notification name and the Run entry if it starts this copy.
     Settings and presets stay.
   - release.yml: Inno Setup pinned with its checksum; `windows/test-installer.ps1` installs, updates over a running
     tray and uninstalls. The draft expected 14 files in 0.11.0; since then one `SHA256SUMS` replaces the
     `.sha256` files (8).
   - Checked 2026-12-22 on the owner's PC, silently: `test-installer.ps1` passes; the runtime check finds the installed
     2.x and says "missing" to a build asking for 99.0.0; setup and uninstaller refuse while the settings window is
     open. The wizard's pages and messages checked by the owner. The release job built and tested it for 0.11.0.
     Open: a PC without the runtime.

## Later
arm64, winget, code signing.
