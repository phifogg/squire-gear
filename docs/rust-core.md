# Rust core

Status (2026-12-23): **done** (phases 0-9). The Rust core is the only core (since 0.9.0): the CLI `squire`, the Mac app
(uniffi), since 0.10.0 the Linux tray + window (gtk4-rs + ksni, built into `squire`) and since 0.11.0 the Windows
app ([windows.md](windows.md)) run on it; the repository has no Python left. The rest of this file is the plan as it
was carried out, kept for its decisions. Each phase needed the owner's go.

## Why
One implementation of the protocol rules (allowlist, echo search, `ff aa`, write_verified, chunk repeat), one CLI
on every platform, and one base for later work (Windows, local API) instead of a copy per language. The UIs stay
native: SwiftUI on the Mac, GTK on Linux.

## Ground rules
- Every rule in CLAUDE.md "Rules" is a Rust test next to the code it guards.
- No new command, read or write, enters through a port or a refactoring; behaviour changes are their own PR.
- Each phase = its own branch + PR, merged only with CI green on Linux and macOS.
- Comments: the code is read by people who do not know the protocol by heart.
  - Document the Rust code only. Device protocol facts (bytes, offsets, codes) live in devices.json and
    protocol.json (with notes); sources and approvals in README.md / CLAUDE.md.
  - Each module starts with `//!` docs: what it does and, for a capability, the packet layout in general terms.
  - Every public item has a `///` comment; squire-core sets `#![warn(missing_docs)]`, CI's `cargo doc` fails on
    warnings. No comment that repeats a name; inside functions, comments say why.
  - Each test has a one-line `///` saying what it guards. Example: crates/squire-core/src/capabilities/power.rs.
- Dependencies: reuse existing crates rather than writing our own (owner 2026-12-08); permissive licences only,
  checked by cargo-deny (rust/deny.toml). Exceptions by crate name: uniffi (MPL-2.0, spike A), webpki-root-certs
  (CDLA-Permissive-2.0), target-lexicon (Apache-2.0 WITH LLVM-exception), ksni (Unlicense, spike D). No GPL crates,
  no code from G-Helper / OpenRGB.

## Golden vectors
`tests/golden/*.json` were exported once from the retired Python core and are now fixed vectors the Rust core must
answer (`rust/crates/squire-core/tests/golden.rs`): allowlist (~1,550 commands), framing, builders, parses, changes,
state (presets, remembered lighting, low battery), cli.json (the CLI against a fake Omni) and ui.json (devices,
options, demo; `swift test` reads it, `SQUIRE_WRITE_UI=1` rewrites it). A deliberate behaviour change edits them by
hand in the same PR.

## Decisions that still hold
- **Spike A, Mac binding** (2026-12-08): uniffi (proc macros) into a universal static library, built by an Xcode
  build phase (`rust/scripts/build-macos-lib.sh` -> `macos/Generated/`, git-ignored), linked through build settings.
  No XCFramework: Xcode resolves one before any build phase runs, so a clean build fails. MPL-2.0 accepted for the
  uniffi crates (our code stays MIT; unmodified MPL files only oblige us to point to their source).
- **Spike B, Mac transport** (2026-12-08): the hidapi crate. It must open **shared** (`macos-shared-device`;
  exclusive by default, which would lock the app and the CLI out of each other), and filter per path: every
  collection of a path vendor-defined, not any (the receiver mixes input and vendor collections on one interface).
  A path is the interface key for "asleep ends one receiver". hidapi starts once on a thread of its own that lives
  as long as the process and never runs its run loop (`start_once`): started on a pooled worker thread it crashed
  the menu bar app in CFRunLoopAddSource on the second poll. `crates/hid-spike` (own IOKit backend) stays as the
  fallback and the `--repeat N` comparison.
- **Spike C, Linux packages** (2026-12-08): glibc builds on native runners per architecture, one nfpm job packs
  both, on the oldest supported Ubuntu: a binary needs the glibc of its build host (built on 24.04: GLIBC_2.39, via
  `pidfd_spawnp` in `std::process`). Ubuntu 22.04 until 0.9; 24.04 since 0.10 (phase 9 decision 7). musl stays
  the fallback for the CLI. Fedora:
  `dnf install ./file.rpm` (rpm 6 refuses unsigned packages with `rpm -i`).
- **Linux transport** (phase 4): own hidraw (sysfs + report descriptors; a node is opened only if every top-level
  collection is vendor-defined), BlueZ via one `busctl` call, the device lock = flock on `squire-gear-device.lock`,
  taken by the transport.
- **Shipping the CLI** (decision 4, 2026-12-09): Linux `/usr/bin/squire` is the Rust binary (since 0.10 with the
  tray and window built in); Mac
  `Squire.app/Contents/Helpers/squire`, signed with the app (not `Contents/MacOS/`: `squire` and `Squire` are one
  name on a case-insensitive disk). The SwiftBar plugin runs it.
- **Network**: ureq + rustls with ring (aws-lc-rs needs cmake and a large C build on every runner), the system's
  trust store, User-Agent "Squire", 10 s.
- **Linux UI** (2026-12-15): option A, a PyO3 module under the Python GTK code, from 0.8.0; option B (gtk4-rs + ksni)
  tried in spike D, ported in phase 9.
- **One version**: the crates inherit `[workspace.package] version`, equal to `__version__` and
  `MARKETING_VERSION` (test_version.py; tools/bump-version.sh sets all).

## Done
| Phase | What | Result |
|---|---|---|
| 0 (2026-12-08) | workspace, CI, golden export, spikes A-C | see Decisions |
| 1 (2026-12-08) | registry + checker, framing, echo, allowlist | same problems / messages as Python's checker on 4,917 broken devices.json variants |
| 2 (2026-12-09) | the 14 capabilities, settings, firmware, presets, lighting memory | every protocol.json vector, golden builders / parses / changes |
| 3 (2026-12-09) | sessions on a fake transport | Python's session tests ported (55), two receivers, chunk repeat |
| 4 (2026-12-09) | hidraw, hidapi, lock, BlueZ, read-only CLI | output diffed identical to squire.py: Omni, two Omnis, both cables, Bluetooth |
| 5 (2026-12-09) | writes, firmware, state files, packaging | every write on hardware (Linux both routes, Mac Omni), shipped from 0.7.0 |
| 6 (2026-12-14) | Mac app on the core (uniffi) | screenshots identical, every write kind on Omni and cable, default core |
| 7 (2026-12-15) | Linux tray + window on the core (PyO3) | reads and every write identical in both cores on the devices |
| 8 (2026-12-16) | Python and Swift cores removed | 0.9.0; all `--demo` screenshots identical before and after |
| 9 (2026-12-16) | Linux tray + window in Rust, one binary `squire`, Python removed | 0.10.0; every write kind via Apply on the Omni and the cable from the .deb (owner) |

Facts found on the way that still guard behaviour: `50 55` stores everything the keyboard holds in RAM, unsaved
lighting included (a hardware check saves before it writes lighting); a CLI path into the session is not covered
by the session tests (phase 5's first run sent nothing); the keyboard's battery voltage bytes change between reads
while charging (not a core difference).

## Spike D: Linux tray + window in Rust (2026-12-16, branch spike-d-gtk-rs)
`crates/squire-gtk` (binary `squire-gtk`, app id `io.github.phifogg.Squire.Gtk`, so it runs next to the installed
apps); not in the workspace's `default-members`, so CI, release and the Mac build without GTK
(`cargo build -p squire-gtk` needs `libgtk-4-dev libadwaita-1-dev`).
- Scope: the window (sidebar, status pages, the mouse page with drawing, hotspots, callouts, chips, the LED zone
  editor, Revert / Apply / Show bytes, the Apply flow, `--demo`, `--plain`, `--screenshot PATH [ZONE] [edit]
  [bytes]`) and the tray (ksni: label, device lines, Settings…, Refresh now, Quit, 60 s poll + low-battery
  notice). Not ported: keyboard page, DPI / sensor / power editors (read-only rows), firmware and motherboard pages,
  About, the tray's switches.
- **One process**: ksni speaks D-Bus itself (no GTK 3), so tray and window share it; a second start only raises the
  window (GApplication single instance).
- **No binding layer**: the window calls `Sessions` and `api` directly with typed `MouseSettings` / `Led` / `Edit`.
- **Same look**: `--demo` screenshots against the Python window are pixel-identical for the stage, the LED editor
  and Show bytes; the rest differs only where nothing is ported yet.
- **Tray over D-Bus**: `XAyatanaLabel` "⌨︎ 78%  🖱︎ 80%" (ksni feature `ayatana`, the label Ubuntu's AppIndicator
  extension shows) and the Python tray's menu lines. Not yet seen in the top bar.
- Numbers: ~2,150 lines of Rust for ~1,300 lines of Python window code plus part of the tray: a full port is about
  1.5x the Python lines. Release binary 6.2 MB (links the system GTK 4 / libadwaita), crate build ~50 s.
- Learned: gtk-rs signals fire synchronously, so a `RefCell` borrowed across `select_row` and the like panics;
  `hexpand(false)` must be set explicitly where PyGObject passed `hexpand=False`. libadwaita APIs are compile-time
  features: `v1_6` (Spinner; AlertDialog is 1.5) needs libadwaita >= 1.6 on the build host, which Ubuntu 22.04
  (1.1) / 24.04 (1.5) and Debian 12 (1.2) lack. The Python window calls the same APIs without a fallback.

## Phase 9: the Linux tray + window in Rust
Goal: Python leaves the Linux side. One binary runs the tray and the window in one process; squire-py, squirelib,
the Python GTK code and their tests go; the packages depend on GTK 4 + libadwaita instead of python3 and the gir
bindings. Same layout and behaviour as today (CLAUDE.md, Direction); `--demo` screenshots of both windows side by side
help the review, differences are fine where the UX is as good or better.

Steps, one PR each (the Python apps keep shipping until step 6):
1. **Structure + tray** (done 2026-12-16). From the spike: a page per kind (one enum), editors per capability, drawings per
   model id, shared widgets and CSS, libadwaita `v1_4`, binary `squire-gear` with app id `io.github.phifogg.Squire`;
   tools/linux-ui-screenshots.sh takes every `--demo` view of both windows side by side. The tray complete: notify when low, launch at login (same autostart file), top bar percentages /
   icon only (same settings.json), Debug submenu, About, the daily firmware check (firmware.json, as today).
2. **Mouse page complete** (done 2026-12-16): DPI (values, colours, active stage, count), sensor (polling, angle snapping / tuning,
   surface, lift-off), power; their logic tests ported from test_squire_settings.py.
3. **Keyboard page** (done 2026-12-16): drawing with the key layout per ISO / ANSI, lighting editor (effects, speeds, colours,
   gradients, quicksand), per-key editor with presets, sleep and warning, the remembered lighting per profile.
4. **Firmware and motherboard pages** (done 2026-12-16), "No devices found", Bluetooth-only and asleep pages.
5. **Packaging switch** (done 2026-12-16, decisions 6 and 7): one binary `/usr/bin/squire` (squire-cli with feature
   `gui`; squire-gtk is a library) replaces `squire-tray` and `squire-settings`: `squire --app` (the app grid),
   `--tray` (launch at login), `--window`; one desktop entry `io.github.phifogg.Squire.desktop` replaces both. The
   packages carry no Python and depend on GTK 4 + libadwaita >= 1.4. Built on ubuntu-24.04 / -arm; the install job
   runs Debian 13, Ubuntu 24.04 / 26.04 and Fedora and takes a `--window --demo --screenshot` under Xvfb on each.
   0.9's autostart entry (`/usr/bin/squire-tray`): a shell wrapper runs `squire --tray` for 0.10, and the tray
   rewrites the entry when it starts; the wrapper goes in 0.11.
   Hardware check on the .deb (passed, owner 2026-12-16): tray + Settings… with both devices, every write kind once
   via Apply on the Omni and on the cable.
6. **Removal** (done 2026-12-16): squire-py, squirelib, linux/*.py and settings/, every test_*.py, squire.py and
   the module's build script are gone. The version lives in rust/Cargo.toml (tools/version.sh); test_version.py
   became tools/check-version.sh, the packaging tests squire-cli/tests/packaging.rs; the window logic's tests are
   squire-gtk's. tools/linux-ui-screenshots.sh takes the Rust window's views (BEFORE=DIR compares). Version 0.10.0.

Done when: the .deb carries no Python, tray and window run in one process on Ubuntu 24.04 and 26.04 with both
devices, every function of today's tray and window is there, CI builds and tests the crate on Linux.

## Decisions for phase 9 (owner, 2026-12-16)
1. **Go.**
2. **libadwaita 1.4**: the crate builds with `v1_4` and uses only APIs up to 1.4 (`adw::MessageDialog`,
   `gtk::Spinner`), no version-dependent code: Ubuntu 24.04 (1.5) and newer. Ubuntu 22.04 (1.1) and Debian 12 (1.2)
   get the CLI only; fallbacks for them only if someone asks.
3. **One name**: one binary (`squire`, decision 6), one app id `io.github.phifogg.Squire` (= the metainfo's), one desktop
   entry (GNOME ties a window to its .desktop file by app id). Started from the app grid: tray + window, or the
   window raised in the running one; the login autostart starts the tray only (`--tray`).
4. **Repository checks** (test_version.py, test_devices.py) move to shell scripts in tools/ or Rust tests; Python
   leaves the repository's checks too.
5. **Not pixel-perfect**: the windows need not match the Python window's screenshots. The functionality must be
   there and the UX good; changes are fine. The screenshot comparison is a review aid, not a gate.
6. **One binary `squire`** (owner, 2026-12-16): the CLI is the binary; the tray and window are built in on Linux
   (`--app`, `--tray`, `--window`; `--settings` stays the CLI's mouse read). The Mac CLI stays without GTK.
7. **Ubuntu 22.04 and Debian 12 dropped now** (owner, 2026-12-16; replaces "CLI only" in decision 2): one binary
   linking libadwaita 1.4 needs a build host with it (Ubuntu 24.04, glibc 2.39), which the older systems cannot run.
   0.9 stays the last release for them.

## Risks
- Re-confirming writes on hardware takes owner time; a mistake there is the only way to send a wrong byte.
- GTK in Rust is wordier than PyGObject (about 1.5x); re-entrant signals need care with shared state.
- Per-architecture Linux packages: arm64 cannot be tested on the owner's hardware.
- ksni's label relies on the AppIndicator extension (as the Python tray does); without it, only the icon shows.
