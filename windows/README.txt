Squire for Windows
==================

Battery level of ASUS ROG keyboards and mice in the Windows tray, and a window for their lights and settings,
via the ROG Omni receiver or the cable (over Bluetooth the battery level only). Tested with the ROG Falchion RX
Low Profile and the ROG Keris II Origin; Keris, Harpe, Gladius and Strix Impact mice and Azoth and Strix Scope
keyboards are untested (see Devices on the web page).
https://github.com/phifogg/squire-gear

Files
-----
squire-tray.exe      the tray: battery levels in the tooltip and the menu, a notification when a battery is low
squire-settings.exe  the settings window (Settings... in the tray's menu)
squire.exe           the command line tool (battery levels, settings reads, --list, --debug; squire --help)

Start
-----
Installed with the setup program: start Squire from the Start menu and go on with step 2. From the zip:
1. Unzip the folder somewhere it can stay, for example %LOCALAPPDATA%\Programs\Squire.
2. Start squire-tray.exe. Windows 11 first puts new tray icons in the hidden area (the ^ next to the
   clock); drag the shield onto the taskbar to keep it visible.
3. In its menu, "Launch at login" starts it with Windows. Move the folder later and Squire updates that entry
   the next time it runs.

Settings window
---------------
It needs Windows 11 and Microsoft's Windows App Runtime 2 (2.6.4 or newer, x64). Many PCs have it already. If it is
missing, the setup program and the window say so and offer Microsoft's download page. Or install it in a terminal:
  winget install -e --id Microsoft.WindowsAppRuntime.2
The tray and squire.exe do not need it and also run on Windows 10.

These files are not signed. On the first start Windows SmartScreen may say "Windows protected your PC":
click "More info", then "Run anyway".

Armoury Crate can stay installed and running next to Squire.

Bluetooth: pair the keyboard or mouse with Windows as usual. Squire shows the level Windows already holds for a
connected device (no charging state over Bluetooth) and never sends anything to it.

Remove
------
Installed: close the settings window, then Windows Settings > Apps > Squire > Uninstall.
From the zip: turn off "Launch at login" in the menu, choose Quit, delete the folder.
Squire's own files stay in
%LOCALAPPDATA%\squire-gear and %APPDATA%\squire-gear; its notification name in
HKEY_CURRENT_USER\Software\Classes\AppUserModelId\io.github.phifogg.Squire.

Not affiliated with ASUS. MIT licence (LICENSE).
