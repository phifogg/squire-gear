# Windows app: plan

Status (2026-12-22): plan accepted by the owner, tray library decided, spike W-A done; next: spike W-B. Each step
needs the owner's go, like the phases of [rust-core.md](rust-core.md).

## Goal
A Windows tray app for ROG peripherals on desktops and non-ASUS machines (CLAUDE.md, Direction): battery level and
charging state of each device, the low-battery warning, Bluetooth battery included. Shipped as a ZIP with the
executables. Not in scope for now: the settings window, writes from the tray, an installer (MSI / MSIX), laptop
controls (G-Helper covers ASUS laptops).

## Ground rules
- Everything in CLAUDE.md "Rules" holds on Windows too: read-only by default, only vendor-defined HID collections,
  never `50 02`, no writes in the background (the tray only reads), Bluetooth never scans, pairs or subscribes.
- The Rust core does the work: squire-core unchanged where possible, the Windows OS code in squire-io (like hidraw
  on Linux, hidapi on macOS), the tray in a new crate `squire-win` (like squire-gtk on Linux).
- Each step = its own branch + PR, merged with CI green on Linux, macOS and Windows.
- Development on Linux: code, `cargo check` / `clippy` for the Windows target (cross), tests on fake devices.
  Hardware tests by the owner on Windows with the build from CI's artifacts.

## Open decisions
1. **Tray library**: decided (owner, 2026-12-22): `tray-icon` (tauri-apps, MIT / Apache-2.0, menus via `muda`),
   not our own Win32 code on `windows`. The comparison below.
2. **Bluetooth battery source**: (a) the device property `DEVPKEY_Bluetooth_Battery` that Windows keeps for a
   connected device (SetupAPI / CfgMgr, no GATT connection of our own), or (b) WinRT GATT: `BluetoothLEDevice`,
   service 180F, characteristic 2A19, one `ReadValueAsync`. Decided by spike W-C on the hardware; proposal: (a)
   if Windows fills it for both devices, (b) as the fallback.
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
- **W-C, Bluetooth**: both devices paired directly with Windows: does `DEVPKEY_Bluetooth_Battery` carry the level,
  does it follow the device's value, and does a GATT read of 2A19 work while Windows' HID driver holds the device.
  Answers decision 2.

## Steps
1. **squire-io on Windows + the CLI** (after W-A, W-B): hidapi as the Windows transport (vendor collections only:
   usage page >= 0xFF00 per path), `state_dir()` = `%LOCALAPPDATA%\squire-gear`, the device lock in it (`File::lock`
   works on Windows), `send_notification` without a tool (no-op until step 3), `os_error_text` for Windows errors.
   `squire.exe --list / --debug / --settings / --keyboard-settings` on the devices (owner). CI: a Windows job with
   fmt, clippy, test.
2. **Bluetooth battery** (after W-C): squire-io `windows_bt` with the source from decision 2, only when a device
   has no HID value, mapped by the Bluetooth PIDs from devices.json; the level rule from squire-core (`gatt_battery`,
   like BlueZ). Owner test: both devices via Bluetooth.
3. **The tray** (`squire-win`, binary `squire-tray.exe`): icon (the shield, light / dark taskbar), tooltip
   "Keyboard 78 %, Mouse 80 % (charging)" (the Windows tray has no label next to the icon), the menu with each
   device's lines (the same text as the Linux tray; shared code moves from squire-gtk into squire-core where it
   has no GTK in it), Refresh now, Notify when low, Launch at login (`HKCU\...\CurrentVersion\Run`), About, Quit.
   Polls like the Linux tray; low-battery notice via the core's rule + `notified.json`, once per discharge. One
   instance (named mutex). Settings in `%APPDATA%\squire-gear\settings.json`. Daily firmware check: a later step,
   if wanted.
4. **ZIP + release**: `Squire-X.Y.Z-windows-x64.zip` (squire.exe, squire-tray.exe, LICENSE, README.txt) + `.sha256`
   from release.yml; version resource and icon in both exes (`winresource` or `embed-resource`), the build id for
   non-release builds (tools/build-id.sh), tools/check-version.sh unchanged (the exes inherit the crate version).
   README: install = unzip, start squire-tray.exe; SmartScreen warns about an unsigned exe ("More info", "Run
   anyway"). CLAUDE.md: layout, commands, rules for Windows.

## Later
Settings window (UI toolkit to decide then), daily firmware check in the tray, arm64, installer / winget, code
signing.
