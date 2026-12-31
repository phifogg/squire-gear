# Squire

**A lightweight companion for ASUS ROG peripherals on macOS, Linux and Windows.**

Squire shows the battery level of **ASUS ROG keyboards and mice** in the macOS menu bar, the Linux top bar or the
Windows tray, and lets you change their lighting and settings, without Armoury Crate.
Tested with the **ROG Falchion RX Low Profile** keyboard and the **ROG Keris II Origin** mouse; 13 more models work
too but are untested so far: Keris, Harpe, Gladius and Strix Impact mice, Azoth and Strix Scope keyboards (see
[Devices](#devices)).
ROG names its gear after blades, and like a squire looking after a knight's blades, Squire keeps an eye on yours.

```
⌨ 78%⚡︎  🖱 77%
```

| macOS | Linux (GTK 4 and libadwaita) | Windows 11 (WinUI 3) |
|---|---|---|
| ![Settings window on macOS: per-key colours on the Falchion RX Low Profile](docs/screenshots/keyboard-per-key.png) | ![Settings window on Linux: per-key colours on the Falchion RX Low Profile](docs/screenshots/linux/keyboard-per-key.png) | ![Settings window on Windows: per-key colours on the Falchion RX Low Profile](docs/screenshots/windows/keyboard-per-key.png) |
| ![Mouse settings on macOS: Keris II Origin with logo, scroll wheel and side light](docs/screenshots/mouse-settings.png) | ![Mouse settings on Linux: Keris II Origin with logo, scroll wheel and side light](docs/screenshots/linux/mouse-settings.png) | ![Mouse settings on Windows: Keris II Origin with logo, scroll wheel and side light](docs/screenshots/windows/mouse-settings.png) |
| ![Keyboard lighting on macOS: raindrop with two colours and a background colour](docs/screenshots/keyboard-lighting.png) | ![Keyboard lighting on Linux: raindrop with two colours and a background colour](docs/screenshots/linux/keyboard-lighting.png) | ![Keyboard lighting on Windows: raindrop with two colours and a background colour](docs/screenshots/windows/keyboard-lighting.png) |

Per-key colours, mouse lights / DPI / sensor / power, and keyboard lighting effects: the same window on all three.

## Features

- Battery percentage and charging state for keyboard and mouse
- Works through the **ROG Omni receiver**, so both devices can share one dongle, and over the
  **USB cable**; a device on the cable is picked up automatically
- Battery level also when a device is paired directly over **Bluetooth** (new in 0.5;
  the standard Bluetooth battery value; no charging state and no settings over Bluetooth)
- Menu bar item plus a popover with battery bars, connection and warning level; optionally only
  the shield icon without percentages. On Windows a shield in the tray, with the levels in its tooltip and menu
- **Low-battery notification:** one notification per device when it reaches the warning
  level configured on the device itself, reset after charging
- Optional launch at login
- **Mouse settings** (Keris II Origin, new in 0.3): changes the three lights (logo,
  scroll wheel, side: effect, brightness and colour, optionally the same on all three), the DPI
  stages (value, colour, active stage, number of stages), polling rate, surface (mouse pad
  preset), lift-off distance, angle snapping and tuning, the auto power-off time and the
  low-battery warning level
- **Keyboard settings** (Falchion RX Low Profile, new in 0.4): all ten
  lighting effects of Armoury Crate (static, breathing, colour cycle, reactive, rainbow, ripple,
  starry night, quicksand, current, raindrop) with brightness, speed and the effect's own options
  (one or two colours or random, background colour, gradient presets, direction, thickness), lighting
  off, the sleep time and the low-battery warning level (10-50 % or never). The keyboard cannot
  report its colour or brightness, so the window shows what Squire last saved to the active profile
- **Per-key colours** (Falchion RX Low Profile, new in 0.4.1): give every key its own colour
  by clicking or dragging over the keyboard drawing, fill all keys or turn them off, and keep your
  layouts as presets in Squire (six built-in presets included). **The keyboard cannot store
  per-key colours:** they stay until the keyboard is switched off or goes back to a lighting
  effect, and while they are on, the keyboard's own profile switching is blocked. Squire does not
  resend them in the background; load your preset and click **Apply** again after switching on
- **Careful with your devices:** the battery display only reads. Squire writes only when you
  click **Apply** in the settings window (or run a `--set-…` command), only commands on a fixed
  allowlist per device (lights, per-key colours, DPI, sensor, power, save), reads every change back
  where the device can report it and saves it only if it matched. It never touches firmware or
  switches profiles.
- The settings window lists only the devices it finds (also asleep or Bluetooth only), with a hint
  when none is connected (new in 0.5)
- Opens only vendor-defined HID collections, never the regular keyboard or mouse input
- No Python, Homebrew or SwiftBar needed: one app on macOS, one binary (`squire`) on Linux, which needs only
  GTK 4 and libadwaita (Ubuntu ships both by default), an installer without admin rights on Windows

## Devices

Tested with Squire (every feature confirmed on the device):

| Device | Kind | Connections |
|---|---|---|
| ROG Falchion RX Low Profile | keyboard | Omni receiver, USB cable, Bluetooth (battery only) |
| ROG Keris II Origin | mouse | Omni receiver, USB cable, Bluetooth (battery only) |
| ROG Harpe II Ace | mouse | its SpeedNova 8K receiver, USB cable, Bluetooth (battery only); no Omni. Wheel light, DPI, polling up to 8000 Hz, angle snapping / tuning, power: from G-Helper's device data, confirmed by a user ([#99](https://github.com/phifogg/squire-gear/issues/99)) |
| ROG Raikiri II Xbox Wireless | game controller | its own USB dongle and USB cable (PC mode). Battery level, sleep, low-battery warning, lights (left, right, logo) and vibration strength per motor: from ASUS Gear Link's web page, confirmed by a user ([#101](https://github.com/phifogg/squire-gear/issues/101)). Active profile and firmware shown read-only, not yet confirmed ([#106](https://github.com/phifogg/squire-gear/issues/106)) |

**Untested** (new in 0.12): taken from [G-Helper](https://github.com/seerge/g-helper)'s device data, through the
Omni receiver, the USB cable and, for some mice, their own USB receiver. Nobody has checked them with Squire yet. Squire reads them like the tested ones;
before it changes a setting it says so and asks once per model (the command line tool needs `--untested`). The
keyboards show their battery level only.

| Device | Kind | Settings |
|---|---|---|
| ROG Keris II Origin KJP | mouse | lights (logo, wheel, side), DPI, polling, angle snapping / tuning, power |
| ROG Keris II Ace | mouse | logo light, DPI, polling, angle snapping / tuning, power |
| ROG Harpe Ace Mini | mouse | wheel light, DPI, polling, angle snapping / tuning, power |
| ROG Harpe Ace Aim Lab Edition | mouse | wheel light, DPI, polling, angle snapping / tuning, power (also its own receiver) |
| ROG Harpe Ace Extreme | mouse | wheel light, DPI, polling, angle snapping / tuning, power |
| ROG Gladius III Aimpoint | mouse | lights (logo, wheel, side), DPI, polling, angle snapping / tuning, power (also its own receiver) |
| ROG Keris Wireless Aimpoint | mouse | logo light, DPI, polling, angle snapping / tuning, power (also its own receiver) |
| ROG Strix Impact III Wireless | mouse | wheel light, DPI, polling, angle snapping / tuning, power (Omni only) |
| ROG Gladius III Wireless | mouse | lights (logo, wheel, side), DPI, polling, angle snapping, power (own receiver and cable, no Omni) |
| ROG Spatha X | mouse | lights (logo, wheel, side), DPI, polling, angle snapping, power (own receiver and cable, no Omni) |
| TUF Gaming Mini Miku Edition | mouse | logo light, DPI, polling, angle snapping, power (own receiver and cable, no Omni) |
| ROG Azoth | keyboard | battery level |
| ROG Azoth Extreme | keyboard | battery level |
| ROG Azoth Extreme SE | keyboard | battery level |
| ROG Strix Scope II 96 Wireless | keyboard | battery level |
| ROG Strix Scope II 96 RX Wireless | keyboard | battery level |

`squire --models` lists them. If you own one, please tell us what works: **Report…** on the device's page in the
settings window or `squire --report` fills in a GitHub issue with what Squire read and how its
writes read back on your computer (kept in `device-report.json` in Squire's state folder). Squire sends nothing:
you check the report and submit it on github.com. A report moves the model, or the features that work, to the
tested list.

## Status

Version 0.11.0, tested on macOS, on Ubuntu 26.04 with GNOME and on Windows 11 with a Falchion RX Low Profile and a
Keris II Origin, through the Omni receiver and over the USB cable. Every setting the window offers is
confirmed on both devices: written, read back and saved. Over Bluetooth, the battery level of both
devices is confirmed on macOS, Linux and Windows.

The macOS app (since 0.7), the `squire` command line tool, the Linux top bar app and settings
window (since 0.8) and the Windows app share one core written in Rust. On Linux the top bar app and the window are
written in Rust too and built into the `squire` binary (since 0.10). The Linux packages (amd64 and
arm64) are installed and started on Debian 13, Ubuntu 24.04 and 26.04 and Fedora for every release;
arm64 and Fedora are not tested with the devices. Ubuntu 22.04 and Debian 12 are not supported since
0.10 (their libadwaita is too old for the window); 0.9 still runs there.

The warning level for the low-battery notification is read from the device, so it follows changes
made in Squire or Armoury Crate. If a reply carries no plausible level, 20 % is used; a level of
"never" turns the notification off.

**Windows is new in 0.11**: a tray app with the battery levels, the
low-battery notification and Bluetooth battery, the settings window (Windows 11), the `squire` command line
tool and an installer. Tested on Windows 11 with both devices through the Omni receiver, over the USB cable and
over Bluetooth, with Armoury Crate running next to it.

Not tested yet:

- Other ROG keyboards and mice than those under [Devices](#devices), and the untested ones' own 2.4 GHz
  receivers (only the Omni receiver and the cable for now).
- Windows 10 (tray and command line tool only), and Windows on Arm.
- Linux: desktops other than GNOME (KDE Plasma should work, it supports the same tray
  protocol).

## Installation

### macOS

Requires macOS 13 or newer (Apple silicon and Intel).

1. Download `Squire-<version>.zip` from the
   [latest release](https://github.com/phifogg/squire-gear/releases/latest) and unzip it.
2. Move `Squire.app` to `/Applications` and open it. If your account cannot write to
   `/Applications` (no admin rights), `~/Applications` works the same way.
3. Allow notifications when macOS asks.

**The app is not notarized yet.** It is signed ad hoc, not with an Apple Developer ID, so macOS
blocks the first start. Either open **System Settings → Privacy & Security** and click
**Open Anyway** next to the Squire message, or remove the quarantine flag once:

```sh
xattr -dr com.apple.quarantine /Applications/Squire.app
```

Squire has no Dock icon; look for it in the menu bar. Click it for the popover with
**Settings…**, **Notify when low**, **Show percentages in menu bar**, **Launch at login**,
**Refresh now**, **About** and **Quit**. It reads the devices every 60 seconds.

You can verify the download against `SHA256SUMS` on the release page (in the same folder):
`shasum -a 256 -c SHA256SUMS --ignore-missing`. Releases up to 0.11.0 have a `.sha256` file per download instead.

### Build from source

Needs Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`):

```sh
git clone https://github.com/phifogg/squire-gear.git
cd squire-gear/macos
./scripts/build-release.sh          # universal build, writes dist/Squire-<version>.zip
```

Linux packages (.deb and .rpm from one [nfpm](https://nfpm.goreleaser.com) config,
`linux/packaging/nfpm.yaml`, for this machine's architecture; `squire` and the tray and window's
core are built from `rust/`, so it needs [rustup](https://rustup.rs)):

```sh
linux/build-packages.sh             # writes linux/dist/*.deb and *.rpm with .sha256 files
```

For a quick local build and run on macOS:

```sh
cd macos
xcodegen generate
xcodebuild -project Squire.xcodeproj -scheme Squire -configuration Debug \
  -derivedDataPath .build/xcode build
open .build/xcode/Build/Products/Debug/Squire.app
```

`cargo run -q -p squire-cli -- --list` in `rust/` (or `--debug`, `--settings`,
`--keyboard-settings`) prints what the core sees without starting the app (it only reads).
`swift test` runs the tests of the window's logic, `cargo test` in `rust/` those of the core.

### Linux

Tested on Ubuntu 26.04 (GNOME); needs Ubuntu 24.04, Debian 13, Fedora or newer (GTK 4 and
libadwaita 1.4). Download the package for your distribution from the
[latest release](https://github.com/phifogg/squire-gear/releases/latest) and install it:

```sh
sudo apt install ./squire-gear_<version>-1_amd64.deb       # Ubuntu, Debian (arm64: _arm64.deb)
sudo dnf install ./squire-gear-<version>-1.x86_64.rpm      # Fedora (arm64: .aarch64.rpm; not tested on hardware)
```

Then start **Squire** from the app grid. The package installs the dependencies, one command,
`squire` (the command line tool; `squire --app` starts the top bar app and the settings window,
`squire --tray` the top bar app alone, `squire --window` the window alone), and a udev rule
(`/usr/lib/udev/rules.d/70-squire-gear.rules`) that lets the logged-in user read the vendor
interfaces of the Omni receiver and the wired devices without root. The keyboard and mouse input
interfaces stay untouched. On Fedora, GNOME also needs the
[AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) for
the top bar icon; Ubuntu enables it by default.

#### From source

Needs [rustup](https://rustup.rs) and the GTK 4 and libadwaita development packages
(`sudo apt install pkg-config libgtk-4-dev libadwaita-1-dev`; Fedora: `gtk4-devel libadwaita-devel`):
the `squire` binary is built from `rust/`. The installer tells you if something is missing; without a
Rust toolchain, use the packages above.

```sh
git clone https://github.com/phifogg/squire-gear.git
cd squire-gear
./linux/install.sh
```

The installer builds `~/.local/bin/squire` (the command line tool with the top bar app and the
settings window, as in the packages), adds a **Squire** launcher to the app grid and the top bar
icon to `~/.local/share/squire-gear/`, and starts the top bar app. It asks before it uses `sudo`
for one thing: the udev rule `/etc/udev/rules.d/70-squire-gear.rules`, which lets the logged-in
user read the vendor interfaces of the Omni receiver and the wired devices without root. The
keyboard and mouse input interfaces stay untouched.

Squire shows one entry in the top bar, a small shield followed by both devices
(`⌨ 78%  🖱 80%`), like the macOS menu bar. Its menu has battery bars, connection, warning
level, **Settings…** (opens the settings window), **Notify when low**, **Launch at login**,
**Show percentages in top bar**, a **Debug** submenu (notification service, last update, test
notification), **Refresh now**, **About Squire** and **Quit**. It reads the devices every 60
seconds.

On Linux Squire talks to `/dev/hidraw*` directly and needs no `hidapi`. It only opens a hidraw
node if every collection in its report descriptor is vendor-defined.

Use either the package or `install.sh`, not both.

To uninstall the package: `sudo apt remove squire-gear` (or `sudo dnf remove squire-gear`).
To uninstall the `install.sh` version: turn off **Launch at login**, quit Squire, then

```sh
rm -r ~/.local/share/squire-gear ~/.local/bin/squire \
  ~/.local/share/applications/io.github.phifogg.Squire.desktop
rm ~/.local/share/icons/hicolor/*/apps/squire-gear.png
sudo rm /etc/udev/rules.d/70-squire-gear.rules
```

### Windows

Windows 11, x64: battery levels in the tray and the settings window. On Windows 10 the tray and the command
line tool only (not tested). Windows files come with every release since 0.11.0.

1. Download `Squire-<version>-windows-x64-setup.exe` from the
   [latest release](https://github.com/phifogg/squire-gear/releases/latest) and run it. It installs for your
   user only and needs no admin rights.
2. Start **Squire** from the Start menu. Windows 11 first puts new tray icons in the hidden area (the **^** next to
   the clock); drag the shield onto the taskbar to keep it visible.
3. **Launch at login** in its menu starts it with Windows; **Settings…** opens the settings window.

The menu also has both devices with battery level, connection and warning level, **Notify when low**, a **Debug**
submenu (notification state, last update, test notification), **Refresh now**, **About Squire** and **Quit**.
Squire reads the devices every 60 seconds.

**The settings window needs Microsoft's Windows App Runtime 2** (2.6.4 or newer). Many PCs have it already.
If it is missing, the installer and the window say so and offer Microsoft's
[download page](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads); or run
`winget install -e --id Microsoft.WindowsAppRuntime.2`. The tray does not need it.

**The files are not signed**, so SmartScreen may say "Windows protected your PC" on the first start:
click **More info**, then **Run anyway**. No driver or admin rights are needed, and Armoury Crate can
keep running. You can compare `Get-FileHash <file>` (PowerShell) with its line in `SHA256SUMS` on the release page.

`squire.exe` in the installed folder is the command line tool. The installer does not add it to `PATH`:

```powershell
& "$env:LOCALAPPDATA\Programs\Squire\squire.exe" --help
```

Without installing: unzip `Squire-<version>-windows-x64.zip` somewhere it can stay and start `squire-tray.exe`.

To uninstall: close Squire's settings window, then **Settings → Apps** in Windows (a running tray is
ended for you). Squire's settings stay in `%LOCALAPPDATA%\squire-gear` and `%APPDATA%\squire-gear`; delete these folders to remove them too.

Build from source: the Rust toolchain (MSVC) and the Visual Studio Build Tools (C++), then
`powershell -File windows/build-zip.ps1`, or `windows/build-installer.ps1` for zip and installer (needs
[Inno Setup](https://jrsoftware.org/isinfo.php) 6.7). Both write to `windows/dist/`.

## Alternative: command line and SwiftBar

Instead of the app's menu bar icon, the `squire` command line tool can feed a
[SwiftBar](https://github.com/swiftbar/SwiftBar) plugin.

Requirements: SwiftBar (`brew install --cask swiftbar`) and either Squire.app in `~/Applications` or
`/Applications` (it carries the tool) or [rustup](https://rustup.rs) to build the tool from the checkout.

```sh
git clone https://github.com/phifogg/squire-gear.git
cd squire-gear
./install.sh ~/SwiftBar            # uses Squire.app's squire
./install.sh --build ~/SwiftBar    # builds squire from this checkout instead
```

`install.sh` adds the plugin `squire-gear.5m.sh` (refresh every 5 minutes) to the given folder. It
creates the folder if it does not exist yet. Then set SwiftBar's plugin folder to the same path. The
plugin runs `Squire.app/Contents/Helpers/squire --swiftbar --notify` (so it follows app updates), or
with `--build` (or without the app) the tool built into
`~/Library/Application Support/squire-gear/bin/squire`. Allow notifications for SwiftBar when macOS
asks. The menu bar text is orange below 30 %, red below 15 %, and a dash when a device is asleep or
off. Up to 0.8.0 the plugin ran a Python copy with its own environment; `install.sh` names its
leftover files and how to remove them.

Command line (on Linux: `squire` from the packages, `~/.local/bin/squire` after `linux/install.sh`; on Windows
`squire.exe`, see [Windows](#windows)):

```sh
SQUIRE="$HOME/Applications/Squire.app/Contents/Helpers/squire"   # or .../squire-gear/bin/squire
"$SQUIRE"            # text output
"$SQUIRE" --json     # JSON
"$SQUIRE" --list     # list ASUS HID collections, sends nothing
"$SQUIRE" --debug    # show raw replies
"$SQUIRE" --notify   # also send the low-battery notification
```

Settings from the command line (shown for Linux; `squire --help` lists every option). Reads
send only get requests; every `--set-…` command accepts `--dry-run`, which prints the bytes and
sends nothing, and `--save` keeps a change on the device:

```sh
squire --models                         # the models Squire knows, tested or untested
squire --settings                       # mouse: DPI, lights, sensor, power (reads only)
squire --keyboard-settings              # keyboard: profile, layout, effect, sleep, warning (reads only)
squire --set-led logo --mode static --color '#00ff00' --dry-run   # also --set-dpi, --set-power, ...
squire --set-kb-light breathing --color '#3d8bff' --save
squire --kb-presets                     # per-key presets, sends nothing
squire --set-kb-keys @Gaming            # per-key colours from a preset (cannot be saved)
squire --set-kb-keys all=000000         # all keys off
```

With two mice (or keyboards) connected, `--device ID` (from `squire --models`) picks one.

## Troubleshooting

| Problem | Fix |
|---|---|
| macOS says the app is from an unidentified developer or "damaged" | Not notarized yet: see [Installation](#installation) |
| No devices found | Check that the receiver (`pid=1ace`) or the cable-connected device appears (`squire --list`; on macOS `Squire.app/Contents/Helpers/squire --list`, on Windows `squire.exe --list` in the installed folder); plug the receiver directly into the computer |
| A device always shows a dash | Move it and refresh; keyboard and mouse do not answer while asleep |
| No low-battery notification | System Settings → Notifications: allow Squire (or SwiftBar for the plugin). Windows: Settings → System → Notifications, and **Debug → Send test notification** in the tray menu |
| macOS: `open … failed` in `--debug` | System Settings → Privacy & Security → **Input Monitoring**: allow Terminal or SwiftBar |
| Linux: "No access: install the udev rule" | Run `./linux/install.sh` again and allow the udev rule, then re-plug the receiver |
| Linux: no icons in the top bar | GNOME needs the AppIndicator extension (`gnome-extensions list --enabled` should show `ubuntu-appindicators@ubuntu.com`) |
| Linux: app does not start from the VS Code snap terminal | Squire cleans the snap environment itself; if it still fails, start it from the app grid |
| Windows: no icon in the tray | It is behind the **^** next to the clock; drag it onto the taskbar |
| Windows: the settings window does not open | It needs Windows 11 and the Windows App Runtime 2: see [Windows](#windows) |
| Windows: setup or uninstall says Squire is running | Close the settings window; the tray is ended by itself |

## Protocol

| Device | Query | Reply (positions after the echoed command) | Report ID via Omni |
|---|---|---|---|
| Keyboard | `12 01` | `[10]` battery %, `[5]` battery % (copy), `[8]` charging, `[9]` low-battery warning %, `[11..12]` probably mV | `0x02` |
| Mouse | `12 07` | `[4]` battery %, `[9]` charging, `[6]` low-battery warning %, `[7..8]` probably mV | `0x03` |

A reply of `ff aa` means the device is asleep or does not support the command. Over the
Omni receiver a device that is plugged in by cable answers `ff aa` there.

Over USB the same queries work without a report ID: the write is `00 12 01` / `00 12 07`
(65 bytes) and the reply starts directly with the echoed command. The wired keyboard is
`pid 1b04`, the wired mouse `pid 1c0c`.

Over Bluetooth (keyboard `pid 1b08`, mouse `pid 1c0f`) the devices expose no vendor
HID collection, so these queries cannot be sent. Squire reads the standard GATT Battery
Level (service `180F`, characteristic `2A19`) instead and never writes anything over Bluetooth:
on macOS through CoreBluetooth, on Linux from BlueZ (`org.bluez.Battery1`, which BlueZ fills from
`2A19` itself; Squire asks `bluetoothd` over D-Bus with `busctl` and sends nothing to the device),
on Windows from the level Windows keeps for a connected device (`DEVPKEY_Bluetooth_Battery`).

[`protocol.json`](protocol.json) contains real replies captured from the hardware, including
both charging states and both connection types. The Rust and Swift tests run against them.

The byte positions were first taken from [G-Helper](https://github.com/seerge/g-helper)
(`app/Peripherals/Keyboard` and `app/Peripherals/Mouse`) and then confirmed with the
captures above. G-Helper is GPL-3.0; this project uses only those protocol facts, no code.

## Tests

No hardware needed:

```sh
cd rust && cargo test         # Rust core: devices.json, protocol.json captures, golden vectors, packaging;
                              # also the logic of the Windows tray and window, on every system
cd rust && cargo test -p squire-gtk   # Linux tray and window logic (needs libgtk-4-dev, libadwaita-1-dev)
tools/check-version.sh        # one version everywhere
cd macos && swift test        # the Mac window's logic, on what the core gives (tests/golden/ui.json)
```

## Roadmap

- A gradient editor for custom rainbow / ripple colours (CLI only so far)
- Desktop widget (WidgetKit)
- Battery history log
- Notarized builds, depending on interest
- Windows: winget package, signed files, Arm build
- Linux: Waybar/Polybar module using `--json`, a PPA for automatic updates
- Other ROG devices: see [CONTRIBUTING.md](CONTRIBUTING.md#reporting-a-new-device) for how to report one

## Disclaimer

Not affiliated with or endorsed by ASUS. ROG, Falchion and Keris are trademarks of ASUSTeK
Computer Inc.

## License

[MIT](LICENSE)
