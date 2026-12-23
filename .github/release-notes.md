## What's new
- TODO: fill in before publishing.

The battery display only reads. The settings window (mouse and keyboard) writes only when you click **Apply**, only commands on a fixed allowlist, reads every change back and saves it only if it matched. Squire never touches firmware or switches profiles.

## Install on macOS
1. Download `Squire-{{VERSION}}.zip`, unzip it and move `Squire.app` to `/Applications` (or `~/Applications` if you have no admin rights).
2. Open it. Squire appears in the menu bar, with no Dock icon.
3. Allow notifications when asked.

**This build is not notarized** (it is signed ad hoc, not with an Apple Developer ID), so macOS blocks the first start. Either click **Open Anyway** in **System Settings → Privacy & Security**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Squire.app
```

Verify the download (with `SHA256SUMS` in the same folder): `shasum -a 256 -c SHA256SUMS --ignore-missing`

## Install on Linux
Tested on Ubuntu 26.04 with GNOME.

```sh
sudo apt install ./squire-gear_{{VERSION}}-1_amd64.deb       # Ubuntu, Debian (arm64: _arm64.deb)
sudo dnf install ./squire-gear-{{VERSION}}-1.x86_64.rpm      # Fedora (arm64: .aarch64.rpm)
```

Then start **Squire** from the app grid. On Fedora, GNOME needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) for the top bar icon. Ubuntu enables it by default.

Verify the download (with `SHA256SUMS` in the same folder): `sha256sum -c SHA256SUMS --ignore-missing`

## Install on Windows
1. Download `Squire-{{VERSION}}-windows-x64-setup.exe` and run it (for your user only, no admin rights). Or without installing: unzip `Squire-{{VERSION}}-windows-x64.zip` somewhere it can stay and start `squire-tray.exe`.
2. Start **Squire** from the Start menu. Windows 11 first puts it in the hidden tray icons (the **^** next to the clock): drag the shield onto the taskbar to keep it visible. **Launch at login** and **Settings…** are in its menu.

**These files are not signed**, so SmartScreen may say "Windows protected your PC" on the first start: click **More info**, then **Run anyway**. Armoury Crate can keep running next to Squire.

The settings window needs Windows 11 and Microsoft's **Windows App Runtime 2**. Many PCs have it already; if not, the installer and the window offer the download page, or run `winget install -e --id Microsoft.WindowsAppRuntime.2`.

Verify the download (PowerShell): `Get-FileHash Squire-{{VERSION}}-windows-x64-setup.exe` and compare it with its line in `SHA256SUMS`.

## Command line
`squire` (battery levels, `--settings`, `--keyboard-settings`, `--set-...`, `--check-firmware`; `squire --help`) is the same tool everywhere: `/usr/bin/squire` on Linux, `Squire.app/Contents/Helpers/squire` on macOS, `squire.exe` in the installed folder or the zip on Windows.

## Feedback wanted
Output from `squire --list` / `squire --debug` (on macOS `Squire.app/Contents/Helpers/squire`, on Windows `squire.exe` in Squire's folder) helps add other ROG devices.
