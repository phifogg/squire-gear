# More devices (plan for 0.12)

Status: decided 2026-12-23 (see Owner decisions); steps 2-5 in 0.12.0, step 6 on branch `tier-b-mice`. Source: G-Helper `app/Peripherals` at commit `ddece35` (2026-12-08), read for
device facts only (names, PIDs, interface, report ID, ranges, feature flags), never code. G-Helper is GPL-3.0; the
question to Serge / IceStormNG (https://github.com/seerge/g-helper/discussions/6432, 2026-12-16) has no reply yet.

## What G-Helper has

40 mouse classes, 7 keyboard files (about 40 keyboard variants), headsets (out of scope). Each model is a class with
a constructor (PID, interface, report ID, wireless) and flags (`HasXYDPI`, `MaxDPI`, zones, polling rates, ...).
What decides whether a model is *data only* for Squire: does its class override packet builders or parsers? If
not, it speaks the same dialect as the Keris II Origin (`12 07`, `12 00`, `12 04 xx`, `12 03 zz`, `12 06`,
`51 28`, `51 31`, `51 35`, `51 37`, `50 03`).

Two facts Squire does not have yet:

- **Which device is on an Omni.** Seven mouse models and five keyboards reach the Omni (`1ace`) on the same report
  IDs (03 mouse, 02 keyboard), so the PID alone does not say which model it is. G-Helper sends `01 a0 00 00` on
  the receiver's own collection (report ID 01) and reads 4-byte slots from reply [4] on (our offsets): LE16
  logical PID + 2 bytes, until 00 00. Our devices should show `0e 1c` (Keris II Origin) and `06 1b` (Falchion RX
  LP, the PID Armoury Crate uses too). Approved and captured 2026-12-23 (protocol.json `receiver.pair_list`):
  `a0 00 | 02 00 | 06 1b 02 04 | 0e 1c 03 05 | 00 ..`: [2] number of devices, each slot = LE16 PID, the report ID
  the device is reached on (02 / 03), one unknown byte. So the slot gives the route directly.
- **"Booster" (8 kHz polling via the Omni)**: `03 7d 20 02`, reply [4] == 01. Also new; not needed for 0.12.

G-Helper quirks to keep in mind:

- It reads a zone at its position in the model's zone list (`12 03 <i>`) but writes the enum value (`51 28
  <zone>`: 00 logo, 01 wheel, 02 underglow). Same for Logo/Wheel/Side in that order; different for a mouse with
  only a wheel zone (read `12 03 00`, write `51 28 01`). devices.json can express this (read command and write
  index per zone). The Harpe II Ace (#99, 2026-12-24): `51 28 01` flashed the wheel red only briefly and `12 03 00`
  read back unchanged, so Squire writes its wheel as zone 00 (to be confirmed); the other wheel-only mice keep
  G-Helper's 01 until someone with one checks.
- Its keyboard lighting packet differs from Armoury Crate's for our Falchion (`[7]` colour mode, `[9]` 02 vs our
  `00 ff ff`), and its keyboard warning write `51 37` is wrong for the Falchion RX LP. Keyboard writes from
  G-Helper are not trustworthy without a capture.
- DPI encoding is `(dpi - step) / step` with the model's step (100 on TUF M4, 1 on Harpe II Extreme). Squire's
  core assumes 50.

## Tiers

### A: same dialect, XY DPI + stage colours (data only, plus Omni identification)

| Model | Wired | Own dongle | Omni slot PID | Max DPI | Polling | Zones | Notes |
|---|---|---|---|---|---|---|---|
| Keris II Origin KJP | 1d4c i0 | - | 1d4e | 42000 | 125-1000 | logo, wheel, side | identical to ours |
| Keris II Ace | 1b16 i0 | - | 1b1a / 1b18 | 42000 | 125-1000 (8k booster) | logo | |
| Harpe Ace Mini | 1b63 i0 | - | 1b65 | 42000 | 125-1000 (booster) | wheel | zone quirk |
| Harpe Ace Aim Lab | 1a92 i0 | 1a94 i0 | 1a94 | 36000, min 50 | 125-1000 (booster) | wheel | angle -30..30 step 1; accel/decel (new) |
| Harpe Ace Extreme | 1b67 i0 | - | 1b68 / 1b69 | 42000 | as Aim Lab | wheel | |
| Harpe II Ace | 1c69 i0 | 1ad0 i2 col03, rid 03 | - | 42000 | 125-8000 | wheel | own receiver 1ad0 (new receiver entry); motion sync (new) |
| Gladius III Aimpoint | 1a70 i0 | 1a72 i0 | 1a72 | 36000 | 125-1000 (booster) | logo, wheel, side | |
| Gladius III Aimpoint EVA-02 | 1b0a i0 | 1b0c i0 | - | 36000 | 125-1000 | logo | |
| Keris Wireless Aimpoint | 1a66 i0 | 1a68 i0 | 1a68 / 1a6a | 36000 | 125-1000 (booster) | logo | |
| Strix Impact III Wireless | - | - | 1ad7 | 36000 | 125-1000 | wheel | Omni only |
| Chakram X | 1a18 i0 | 1a1a i0 | - | 36000 | 250-1000, wired to 8000 | logo, wheel, side | joystick not covered |

Wired report length 64 for the Omni-era models (G-Helper `USBPacketSize` 64), 65 otherwise. Each needs a devices.json
entry, maybe its rates and the receivers; no capability code except the Omni lookup.

### B: same dialect, small core changes

Non-XY DPI (`12 04 00`, 2 bytes per stage) and/or no stage colours (DPI write without RGB), DPI step != 50, brightness
0..4: Gladius III (wireless 197f / wired 197d / plain 197b), Spatha X (1979 / 1977), Strix Impact III (1a88),
TUF M4 Air (1a03), TUF M4 Wireless (19f4, CN 1a8d), TX Gaming Mini (1af5 / 1af3), TUF Mini Miku (1c57 / 1c56), Harpe
Mini Core (1c8f), ProArt MD200 (1a24 i2) / MD301 (1cd3 i3 / 1cd5), Strix Evolve (185b). Core: DPI params `xy`,
`colors`, `step`; LED `max_brightness`.

### C: own dialect (overridden packets, code per variant; not for 0.12)

Chakram (18e5 / 18e3), Chakram Core (1958), Gladius II family (1877, 1845, 18cd, 18b1, 18a0, 18dd), Keris (1960,
195c, 195e, 1a59, 1a57), Pugio (1846), Pugio II (1908 / 1906), Strix Carry (18b4), Strix Impact (1847), Strix Impact
II (18e1, 1956, 19d2, wireless 1949 / 1947), TUF M3 (1910, Gen II 1a9b), TUF M5 (1898), Balteus (1891 / Qi),
Bulwark Dock (1c7f), Strix Arion. Battery-only might be possible for some (battery parser variants), later.

### Keyboards: battery first, settings later

Same `12 01` / `12 00` reads; battery at our [5] (original Falchion: [10], already in our `percent` list).

| Model | Wired | Own dongle | Omni slot PID | Battery |
|---|---|---|---|---|
| Azoth | 1a83 i1 | 1a85 i1 | 1a85 | yes |
| Azoth Extreme / SE | 1b3f / 1cef i1 | - | 1b42 / 1cf1 | yes |
| Azoth X | 1c24 i1 | 1c25 | - | yes |
| Strix Scope II 96 (RX) | 1aae (1b78) i1 | - | 1ab0 (1b7a) | yes |
| Strix Scope RX TKL Wireless | 1a05 | 1a07 | - | yes |
| Falchion (original) | 193c i1 | 193e i1 | - | yes, [10] |
| Falchion Ace / Ace HFX / Ace 75 HE | 1a64 / 1b7e / 1c7d | - | - | no |
| Strix Flare (II), Strix Scope (II, RX), Claymore II, TUF K1/K3, TX 98 | various | - | - | no (wired lighting only) |

For 0.12: battery (tray + low-battery warning) and the profile read. Sleep / warning / lighting writes stay
unconfirmed until a user captures Armoury Crate or confirms them; the keyboard drawing and per-key layout are the
Falchion's (other keyboards get the plain stage).

### Gamepads: Raikiri II (issue #101)

Owner, 2026-12-24: gamepads fit Squire (ROG gaming peripherals); battery level first. First model: ROG Raikiri II
Xbox Wireless (ASUS GX501). Not in G-Helper (no controllers there).

The reporter's answers (#101, macOS):

| Switch | Connection | pid | Interface | Collections |
|---|---|---|---|---|
| PC | dongle | 1c92 | 4 | ff13, ff03, ffc3 |
| PC | cable | 1c91 | 4 | ff13, ff03, ffc3 |
| Xbox | cable | 1c92 | 0 | consumer (0c, report 0c: media keys) + ff13, ff03, ffc3 |
| Xbox | dongle | - | - | not seen by macOS (Xbox protocol) |
| any | Bluetooth | - | - | does not pair with macOS |

Report descriptor (the same in every mode): ff13 = output report 06 / input report 07, 61 bytes each; ff03 =
report b0, 63 bytes out and in; ffc3 = input report b3, 63 bytes (events). Gear Link shows battery, lights and
buttons on his Mac in Chrome, over the dongle and the cable.

Gear Link (gearlink.asus.com, bundle `view/7314` 1.00.34, read 2026-12-24; facts only, nothing sent to a device):

- `view/7314/manifest.json`: deviceType 19 (gamepad), productNumber GX501, `hidPattern` "1", `hasPowerInfo`,
  `connectionType` RF_MODE. Firmware manifest (`firmware-update-tools/manifests?pids[]=7314&os=Windows`): device
  3.32.03.27, dongle 3.00.14.00. Its device table: GX501_USB 7313 = 1c91, GX501_WIRELESS 7314 = 1c92 (connection
  "LegacyWireless"), control usage page 65283 = ff03, event usage page 65475 = ffc3. Raikiri II Pro PC (GC701):
  1c64 cable, 1c65 wireless, 1c66 Bluetooth.
- Two paths: on Windows the page talks JSON over a WebSocket to the local service "Gear Link GP Companion"
  (`class_id` 10020000 = power info, ...; Windows only); on macOS it uses WebHID (chunk `D_3kKyXJ`). The WebHID
  path is the same ASUS framing as our mice: `makeCommand(cmd, sub, arg LE16, 16 data bytes)`, padded to the
  control collection's output report length, sent with the control collection's output report ID (b0 here), the
  reply matched on its first 4 bytes (default) and read from [4] on.
- Battery (GET_POWER_INFO 0x12, GAMEPAD_POWER_INFO 4): `b0 12 04 00 00 …` (64 bytes). Reply: [4] battery %, [5]
  sleep mode, [6] low-power warning %, [7..8] LE mV (GC701 only per the bundle, but the Raikiri II sends it too: #101), [9] charging (01), [11] full-charge light. The
  same field layout as our mice' `12 07` (shifted sub-command).
- Is the pad on its dongle (GET_DEVICE_INFO 0x12, DEVICE_INFO 0, GAMEPAD_EXIST 2): `b0 12 00 02 00 …`, reply [4]
  == 01.
- Device info (`12 00 00 00`): [4..7] LE32 version (wireless: the dongle's), [8] profiles, [9] effects, [10]
  profile 0-based, [11..14] LE32 the pad's version over the dongle; shown as `a.bb.cc.dd` in hex (3.32.03.27).
  In Squire since 2026-12-31 (approved that day, untested; #106): the `profile` capability with `profile_count` 8
  and `firmware_bytes` 4 shows "profile 2 of 5" and both versions (two-digit parts, 03.32.03.27) in
  `--keyboard-settings` and the controller page's Device card. An untested read alone does not mark the model
  untested (`Device::untested_by`).
- Power write (SET_POWER 0x51, SET_GAMEPAD_POWER_CONFIG 5): `51 05 00 00 <sleep> <low %> <full-charge light>`
  (the GC701 has a 5-byte layout: `<sleep> 00 <low %> 00 <light>`), then the page saves the profile 500 ms after
  the last change with `makeCommand(82, 1, 0)` = `52 01 00 00` (the gamepad's save, not the mouse's 50 03).
  Options: sleep 1/2/3/5/10 min / never (codes 00..04, ff: the mice' table), low battery never (0) / 10..50 %;
  defaults 20 %, 3 min; the light is sent as read. In Squire since 2026-12-24 (the power capability with
  devices.json `layout`, `keep` and `save`); confirmed by #101 the same day (5 min + 30 %, back to 3 min + 20 %,
  saved; Gear Link showed each change; protocol.json `user_reports.raikiri-ii.writes`). The settings windows edit
  it on the controller's Power card. Gear Link's Power page for the Raikiri II offers only sleep and warning: it
  never changes the full-charge light (always sent as read).
- Gear Link's Raikiri II page (bundle 1.00.34, read again 2026-12-28; facts only, nothing sent) has five sections:
  device info, settings (tabs: trigger, stick, button settings, vibration), lighting, power, calibration. Every
  change is saved by the page ~500 ms later with `52 01 00 00` (its auto-save). Not on the page: polling rate (the
  shared code has `12 07 00 00` [4] / `51 0d 00 00 <index>`, index 0..6 = 125..8000 Hz, but the Raikiri page never
  calls it).
- Lighting (`va` class): zones left 1, right 2, logo 3, all 0 (the GC701 numbers them 0 all, 1 logo, 2 left, 3
  right). Read `12 03 <zone> 00` -> [4] effect, [5] brightness 0..100, [6..8] RGB, [9] direction (0 clockwise, 1
  counter-clockwise), [10] random colour (01), [11] speed (slow 5a, normal 2d, fast 14); `12 03 00 00` [4] = zone
  mode (00 one setting for all zones, else per zone). Write `51 04 <zone> 00 <effect> <brightness> <r g b> <direction>
  <random> <speed>`; in "all" mode the page writes zone 0 once, per zone each of 1..3. Effects: static 00, breathing
  01, colour cycle 02, rainbow 03, reactive 04, comet 05, battery 06, off f0; per zone only static, breathing, colour
  cycle, reactive (rainbow / comet need all zones). Defaults per profile: rainbow, static, breathing, colour cycle,
  reactive at 50 %. The page sends lighting writes without waiting for an echo (`sendCommand`) and checks by reading
  `12 03` back. Aura Sync ("SW mode", read `12 00 03 00`, write `51 08 00 00 <0/1>`) is a host-driven mode: not for Squire.
  The page shows a colour for static, breathing, reactive and comet (comet also random colours), a speed for
  rainbow only, a direction for rainbow and comet, brightness 0..100 as a slider.
  In Squire since 2026-12-28 (`squire --device raikiri-ii --set-led <all|left|right|logo> --mode ... [--brightness]
  [--color] [--speed] [--direction]`, `--keyboard-settings` shows the zones; the settings windows' Lights card):
  Squire waits for the echo and reads each zone back. #101 confirmed the zone reads and the write the same day (logo
  static red, all zones breathing blue fast, all zones rainbow counter-clockwise; each echoed and read back as
  sent). Squire does not read `12 03 00 00`: the zones' own reads show whether they are alike.
- Vibration (`ma` class; the page's motors: top and bottom): read `12 02 00 00` -> [4] bottom left, [5] bottom
  right, [6] top left, [7] top right, 0..100 %. Write `51 03 <motor> 00 <level %>` (motor 00 bottom left, 01 bottom
  right, 02 top left, 03 top right), sent without waiting for an echo (as `51 04`, which the controller echoes all
  the same), then saved with `52 01` at once. The slider runs 0..100 in steps of 1; "Reset" sets every motor to
  80 %. `51 09 <motor> 00 <level>` = a test buzz while a slider moves, stopped by `51 09 <motor> 00 00` 2 s later
  (Gear Link's `doVibration`). In Squire since 2026-12-29 (approved that day; confirmed by #101 on 2026-12-30: one
  motor unsaved, all motors 50 % saved and back to 80 %, each echoed and read back as sent): `squire --set-vibration
  bottom-left=50[,top-right=0 ...]` or `all=80`, one write per motor, read back with `12 02 00 00`, the other
  motors unchanged, `--save` with `52 01`; `--keyboard-settings` shows the motors. The settings windows have a
  Vibration card with a slider per motor. No test buzz (it runs until a second packet stops it).
- Buttons, triggers, sticks: reads `12 01 <part> 00` (00 all, 01 trigger zones, 0e front, 0f F keys, 10 d-pad, 11
  ABXY, 12 LB/RB/triggers, 13 menu/view, 14 rapid fire), rapid fire written with `51 0f 00 00 ...`; the mapping
  and calibration writes not looked at in detail. Larger than lighting.
- Not to send: `52 00 <profile 0..4>` (switch profile, like the mice' 50 02), `52 02` (reset all profiles).

Squire side: `kind: "gamepad"` (icons on all three platforms, wording), battery + low-battery warning, a status
page like the battery-only keyboards, the firmware check (Gear Link 7314). Routes: the dongle (1c92 interface 4)
and the cable (1c91 interface 4), both numbered with report ID b0, 64 bytes: a dongle route through a receiver of
its own (like the SpeedNova) and a numbered cable route (new: a wired route with a report ID). Xbox mode on the
cable shares pid 1c92 with the PC-mode dongle (interface 0 instead of 4): later. The reads are new commands from a
new source: shown to the owner before they are sent.

## Safety net: tested status per feature

Today a command is `confirmed` (sent) or `unconfirmed` (dry-run only). Proposal: a third status.

- `confirmed`: checked on the device (by the owner or by a user's report). Sent.
- `untested` (new): same bytes as a confirmed command of another model, from a source (G-Helper). **Reads** are sent
  (battery in the tray, settings shown). **Writes** are sent only after the user accepted the untested-device
  notice for that model.
- `unconfirmed`: dry-run only, as today.

A command keeps `"source": "g-helper"` and, once confirmed by a user, `"confirmed_by": "#<issue>"`. The status is per
command, so a device can be tested for battery and DPI and untested for lighting; each capability shows the status
of its commands.

What the user sees:

- Device page: a banner "Untested device. Squire knows this model from G-Helper's data, but nobody has checked it
  with Squire yet. Reading is safe; changing settings is at your own risk." plus a "Report…" button. Features that are
  tested on this model are marked as such.
- First Apply that contains an untested write: a dialog ("This setting was never tested on <model>. Squire checks
  every write by reading it back, but an untested write could leave the device in a wrong state until you reset
  it.") with "Write anyway" / "Cancel" and "Don't ask again for this device", stored per model id in
  state_dir()/untested.json (every platform, the Mac too).
- CLI: a write with an untested command is refused unless `--untested` is given; `--list` / `--debug` print the
  status per feature.
- Saves (`50 03`, `50 55`) of an untested model need the same acceptance.

## Report back

Squire already verifies each write by reading it back, so it can collect evidence without the user doing anything:

1. **Local log** (no network): per model id and capability, the last read (ok / asleep / failed) and per write
   "read back matched" / "did not match", with Squire version and firmware. state_dir()/device-report.json.
2. **"Report this device…"** (window: device page and sidebar context; CLI `squire --report [model]`): builds a
   report from that log plus `--debug`-style facts (model id, route, PID, firmware, OS, Squire version; no serials, no
   key presses), shows it, and opens a prefilled GitHub issue form in the browser. Squire itself sends nothing; the
   user reviews and submits on github.com.
3. **Issue form** `.github/ISSUE_TEMPLATE/device-report.yml`: model, connection, OS, the generated report, and a
   checkbox row per feature: works / does not work / not tried (battery, charging, DPI, polling, lighting per zone,
   lift-off, power, angle snapping, ...). The window prefills what the log proved; the user adds what they saw (did
   the logo really turn red?).
4. **Promotion**: the owner reads the report, sets the confirmed commands to `confirmed` with `confirmed_by`, adds
   captures from the report to protocol.json (`user_reports`). A generated table in the README (from devices.json):
   model, connections, and per feature tested / untested.

## Steps

1. Owner decisions (below).
2. Omni lookup (branch `omni-pair-list`, 2026-12-23): `01 a0` captured, protocol.json vector; devices.json
   `pair_list` + `paired_pid`, the receiver gate, sessions skip a receiver path whose list lacks the model. Tested
   on Linux with both devices; Windows (COL01 sibling lookup) and macOS still to run.
3. Status `untested` (branch `untested-status`, 2026-12-23): registry + checker (`source` required,
   `confirmed_by`), sendable = confirmed or untested, the acceptance check in `Sessions::exchange`, API
   (`devices` lists `untested` capabilities, `needs_acceptance`, `accept_untested`), state_dir()/untested.json on
   every platform (simpler than UserDefaults on the Mac), CLI `--untested` and an "Untested:" line in `--settings`,
   banner + question in the Linux and Windows windows. Asked once per model ("Squire will not ask again"), no
   checkbox. Mac window (branch `mac-untested-devices`, 2026-12-24): the same banner and question
   (SquireCore DeviceNotes, `Core.needsAcceptance` / `acceptUntested`).
4. Tier A mice + battery-only keyboards (branch `easy-devices`, 2026-12-23): 8 mice and 5 keyboards in
   devices.json, every command `untested` with `"source": "g-helper"`, Omni routes (`paired_pids`, a list: the
   Keris II Ace and others show one of two pids) and cable routes. Core: the DPI stage count write is optional
   (only Keris II Origin / KJP and Harpe Ace Mini change it; the windows hide the row), the battery warning offset
   is optional (G-Helper: the keyboards' reply has none), an unreadable pair list tries only the first model per
   report ID, Bluetooth only for a model that has a Bluetooth route. CLI `--models`, `--device ID` (else the
   connected model of the kind). Trays list the models found (`tray::shown`); a battery-only keyboard gets a
   status page; `--demo` stays with the tested models. Lift-off / surface stays AC-only (Keris II Origin); the
   firmware version is not shown for the new mice (no offsets known). Left for later: own dongles (Aim Lab 1a94,
   Gladius III 1a72, Keris Aimpoint 1a68, Harpe II Ace receiver 1ad0, EVA-02 1b0c, Chakram X 1a1a), Azoth X,
   Strix Scope RX TKL, the original Falchion, Booster polling rates (2000-8000 Hz on the Omni), keyboard sleep
   (G-Helper writes it without a save). Mac (2026-12-24): a mouse without surface or stage count gets its page
   (MouseCapabilities `surface` optional, `dpi.stageCount`), a battery-only model a status page. The firmware page
   lists only the devices found, on every platform (owner, 2026-12-24; squire-ui `firmware::found_rows`).
5. Report back (branch `device-report`, 2026-12-23): `Sessions::with_write_note` tells squire-io each write sent
   to an untested model (with the capability that owns it, `WriteResult::feature`); squire-core report.rs keeps the
   counters per model and feature (`device-report.json`) and builds the report (Markdown: model, version, OS, a
   fresh read with every raw reply, firmware, the write table) and the issue link (`template=device-report.yml`,
   fields prefilled by id, < 8000 characters). CLI `squire --report [ID]` (else the untested model connected);
   Linux: "Report…" on the AdwBanner, a dialog with the text, Copy and "Open on GitHub"; Windows: a "Report…"
   button beside the InfoBar (this windows-reactor's InfoBar has no action button), a ContentDialog with
   selectable text and "Open on GitHub" (ShellExecuteW). The README's Devices tables are checked against
   devices.json (squire-cli tests/packaging.rs). Mac (2026-12-24): "Report…" on the banner, a sheet with the
   text, Copy and "Open on GitHub" (the FFI's `Core.report`, api `report_with`; `devices` also gives `source`).
6. Tier B core changes (branch `tier-b-mice`, 2026-12-24): the DPI capability follows the model's reads: without
   `dpi_xy` it has one value per stage (from `12 04 00` [4..], X = Y in the settings), without `dpi_colors` a stage
   is written without its colour (`51 31 <stage> 00 <lo> <hi>`, 6 bytes); the value is (DPI - step) / step;
   angle tuning is optional (no command, offset or range). The options tell the windows `dpi.colors`; the
   windows show no colour well then (Linux, Windows, Mac) and no angle tuning row. Three mice (cable, since step 7
   also their dongles):
   Gladius III Wireless (197d; one value, no colours, max 26000), Spatha X (1977; one value, colours, max 19000,
   250-1000 Hz), TUF Gaming Mini Miku Edition (1c56; X/Y, no colours, logo light). Each has angle snapping, no
   tuning, power + warning; lift-off and debounce stay out (as in step 4).
   Left for later, each a step of its own:
   - Own dongles: step 7.
   - **Mice without a light**: TX Gaming Mini (1af3), MD301 (1cd5 i3; 3 stages, no warning level, no angle
     snapping). The windows' mouse page assumes LED zones (squire-ui `MouseCaps.led_zones`, Swift
     `MouseCapabilities`).
   - **Mice without a battery** (Gladius III 197b, Strix Impact III 1a88, TUF M4 Air 1a03 step 100, Strix Evolve
     185b brightness 0..4, Harpe Mini Core 1c8f): the battery read is every session's "awake" check and the
     checker requires it; they need another check (`12 00`?) and the LED brightness range (`max_brightness`).
7. Own dongles (branch `own-dongles`, 2026-12-24): connection `dongle` = the model's own USB receiver, a route
   with its own pid, interface and report lengths, unnumbered like the cable (G-Helper: report ID 00, `mi_00`).
   Tried after the Omni and before the cable (a mouse on the cable is expected to answer `ff aa` on its dongle, as
   on the Omni; asleep there does not end the search). Only an omni route names a `receiver`. Labels "USB receiver"
   (tray, windows, Mac `Battery.Connection.dongle`); Show bytes frames it like the cable. udev rule + modalias per
   dongle pid (packaging test covers dongle routes). Six dongles of models Squire has: Harpe Ace Aim Lab 1a94,
   Gladius III Aimpoint 1a72, Keris Wireless Aimpoint 1a68, Gladius III Wireless 197f, Spatha X 1979, TUF Gaming
   Mini Miku 1c57. Untested assumptions: interface 0 of a dongle holds vendor collections only (Linux opens a
   hidraw node only then; `squire --list` on a user's machine shows it), and its 64/65-byte report length.
   No dongle yet for models Squire does not have (TX Gaming Mini 1af5, TUF M4 Wireless 19f4 / 1a8d, MD200 1a24 i2,
   MD301 1cd3 i3, EVA-02 1b0c, Chakram X 1a1a) and the Harpe II Ace receiver 1ad0 (report ID 03 on `mi_02&col03`,
   a receiver of its own with a report ID: an omni-like route, later).

8. Harpe II Ace (branch `harpe-ii-ace`, 2026-12-24; issue #99): G-Helper's `HarpeIIAce.cs` (cable 1c69 i0, wireless
   on 1ad0 `mi_02&col03` report ID 03, X/Y DPI with stage colours 100..42000 step 50, 4 stages and their count,
   wheel light, 125..8000 Hz = polling values 00..06 in the same `51 31 04`, angle snapping, tuning -20..20 step 1,
   power + warning). Its receiver, the ROG SpeedNova 8K (1ad0, "ROG SPEEDNOVA 8K RECEIVER"), has the Omni's layout
   (interface 2: ff02 report 01, ff00 report 02, ff01 report 03; the reporter's `--list`), but ships with the
   mouse: devices.json `receivers` entry `rog-speednova-8k` without a pair list, and the model's route is a
   `dongle` that names it (a dongle may now name a receiver: numbered like the Omni, labelled "USB receiver").
   G-Helper tells the Ace from the Harpe II Extreme Edition 20 (also on 1ad0, max 65000, step 1) by the product
   string ("EXTREME"); Squire has only the Ace, so without a pair list it is the one model tried there. BatteryTray
   (MIT, `src/providers/devices/asus.rs`, from HaloBattery and rogctl) shows real `12 07` replies of this mouse on
   the SpeedNova in our layout: `03 12 07 00 00 35 02 14 fd 0e 00 00` = 53 %, power-off 02, warning 20 %, 3837 mV.
   Left out: motion sync, zone mode, lift-off, the Extreme, the pair list on the SpeedNova (not known to answer
   `a0 00 00`; a new read, shown to the owner first).
   The reporter's answer (#99, macOS, the branch's Release build): every read works over the SpeedNova and the
   cable and matches Gear Link, also after changing settings there; replies in protocol.json `user_reports` (test
   `user_reports_parse_as_reported`). So the six reads are `confirmed` (`confirmed_by` #99), the writes stay
   untested. The profile reply over the SpeedNova has the Keris-on-Omni layout: receiver 09.00.10 at [4..6], mouse
   08.00.17 at [14..16], both Gear Link's published versions for 7273: `firmware.dongle` 14, the receiver's version
   is now read on a dongle route too, and the firmware check covers the model (`gearlink`, pid 1c69, receiver
   `rog-speednova-8k`; Gear Link's 7273 entry added to protocol.json). Cable offset still unknown (no raw profile
   reply over the cable yet). Bluetooth: pid 1c6c, input collections only, a Bluetooth route (`HARPE II ACE`); with
   a third Bluetooth model, Bluetooth is asked whenever one of them has no HID value (Linux: a `busctl` call per
   tick while the Harpe is absent).

## Owner decisions (2026-12-23)

- G-Helper's facts are used without waiting for Serge's answer (facts only, credited per device and in the README).
- The `untested` status is approved: reads of an untested model are sent without the owner seeing each command
  first ("we have enough proof that reads do not break a device"); writes only after the user's acceptance.
- `a0 00 00` to the Omni (report ID 01) approved and captured.
- 0.12 scope: tier A mice + keyboard battery first.
