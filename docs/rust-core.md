# Rust core: plan

Status: phases 0-5 done (2026-12-09); the Rust CLI ships from 0.7.0. Phase 6 done (the Mac app's default core,
2026-12-14); phase 7 (Linux, option A, 2026-12-15): the tray and window run on the Rust core from 0.8.0; the SwiftBar
plugin on the Rust CLI (macOS) is in review (branch rust-phase-7-swiftbar). The decision of 2026-11-13 ("not
now") is reopened by this plan; each phase below still needs the owner's go.

## Why
The core exists twice: Python `squirelib/` (~3.9k lines, Linux tray + window, CLI, SwiftBar) and Swift
`SquireCore` + `SquireHID` (~5k lines, Mac app). devices.json and protocol.json hold them together, but every
capability, rule and fix is written, reviewed and tested twice. One Rust core with one CLI gives:
- one implementation of the protocol rules (allowlist, echo search, `ff aa`, write_verified, chunk repeat);
- one CLI on both platforms (replaces `squire.py` and `squire-probe`), later a Windows capture/compare CLI;
- a base for the local API (MQTT, OpenRGB SDK server) without a third copy.

Cost (known, accepted when the owner gives the go): every behaviour is re-confirmed on hardware, Linux packages
become per architecture (amd64 + arm64), the Mac build gets a cargo step.

## Goal state
```
rust/                      Cargo workspace (MIT, same repo)
  crates/squire-core       pure logic, no I/O: registry (devices.json), protocol framing, allowlist,
                           capabilities (reads, parsers, builders, allows, Change), settings structs, key ids,
                           presets, low battery, firmware manifest parse + version compare, Sessions generic
                           over a Transport trait (testable with a fake device)
  crates/squire-hid        transports: Linux hidraw (own, like squirelib/transport/hidraw.py), macOS hidapi (spike B),
                           device_lock (same flock file as today)
  crates/squire-bluez      Linux BlueZ Battery1 (zbus or busctl, same rules); macOS CoreBluetooth stays in Swift
  crates/squire-net        the firmware HTTP request, nothing else talks to a server
  crates/squire-cli        binary `squire`: today's squire.py flags and --json output
  crates/squire-ffi        uniffi bindings for the Swift app (XCFramework, universal)
  crates/squire-py         PyO3 module squire_rust for the Linux tray and window (phase 7, option A)
devices.json, protocol.json  stay at the repo root, shared test vectors (include_str! / read in tests)
```
UIs stay native: SwiftUI on the Mac, GTK on Linux. Layers stay as in CLAUDE.md (Transport, Route, Protocol,
Model = data, Capabilities = code).

## Ground rules for the port
- Every rule in CLAUDE.md "Rules" becomes a Rust test before the code it guards ships (timeout > 0, vendor
  collections only, report ID per device, confirmed commands only, never `50 02`, saves only on echo, chunk repeat
  only for multi-chunk writes, `ff aa` provisional, asleep per interface, IOKit fresh device per query).
- Parity first, improvements later: the Rust output equals Python's byte for byte (golden snapshots, below).
  A behaviour change is its own PR after the port.
- No new command, read or write, enters through the port. The allowlist is ported, not extended.
- Each phase = its own branch + PR, merged only with tests green on Linux and macOS. No release until phase 5
  (the CLI) is complete; the apps switch in phases 6 and 7.
- Comments: the code is read by people who do not know the protocol by heart.
  - Document the Rust code only. Device protocol facts (bytes, offsets, codes of a model) live in devices.json and
    protocol.json (with notes); sources and approvals in README.md / CLAUDE.md. No references to the Python or
    Swift code being replaced.
  - Each module starts with `//!` docs: what the capability does and the packet layout its code builds or checks,
    in general terms (values come from devices.json).
  - Every public item (type, function, trait method) has a `///` comment; `cargo doc` turns them into the
    developer reference. squire-core sets `#![warn(missing_docs)]` and CI fails on warnings.
  - Keep it short: no comment that repeats a name. Fields stay private unless other modules need them, and a
    field gets a comment only when its name leaves something open (an offset: into which reply?).
  - Inside functions, comments say why, not what: a byte layout, an offset that comes from elsewhere, a rule from
    CLAUDE.md the line enforces.
  - Each test has a one-line `///` saying what it guards; each refused case in a list says why it is refused.
  - Example: rust/crates/squire-core/src/capabilities/power.rs.
- Dependencies: reuse existing crates rather than writing our own (owner 2026-12-08), permissive licences only
  (cargo-deny in CI: MIT, Apache-2.0, Unicode-3.0, Zlib), plus MPL-2.0 for the uniffi crates (by name, owner
  2026-12-08); no GPL crates, no code from G-Helper / OpenRGB.

## Golden snapshots (the parity harness)
Done in phase 0: `tools/export_golden.py` writes `tests/golden/*.json` from the current Python core (well under a
second, nothing sent to a device); `test_golden.py` fails when a file no longer equals what the core answers.
Inputs come from each model's devices.json parameters plus values just outside them.
- `allowlist.json`: ~1,500 commands (every read, prefix, built and captured write, near misses: one byte changed,
  short, long; `50 02`, debounce, `51 36`, `51 29`): models accepting it as read / write, owning capability,
  echo length, acknowledgement of a non-echoed write; confirmed prefixes and save command per model.
- `framing.json`: every Target (pid, interface, report ID, lengths), `packet()` per read and route length, refused
  packets with their message (other model's command or report ID, read as write and back, `50 02`), echo search
  and `ff aa` detection on every protocol.json reply.
- `builders.json`: per model and capability, a grid of inputs -> packets or the refusal message (lighting:
  `value()` + `packets()`, per-key: key specs, packets, key ids per layout).
- `parses.json`: every protocol.json reply parsed (battery, each mouse / keyboard read alone, the full Omni read),
  BlueZ objects, Gear Link answer, firmware version comparison and display.
- `changes.json`: 27 typical edits: packets built on the read before (or the refusal), reads, and the read-back
  verdict for several answers (wanted, unchanged, partly changed, not read).
- `cli.json`: `squire.py` (`--json`, `--settings`, `--keyboard-settings`, text, `--swiftbar`) against a fake
  Omni receiver answering with protocol.json's captures.
Refusal messages are Squire's own (a test checks that none comes from Python's parsing), so Rust can repeat them.
Not covered yet: sessions (exchange order, chunk repeat, candidate search; phase 3 ports those tests), the GATT
battery value (Swift only). Rust tests read these files; Swift tests may where it has the same function. A
deliberate behaviour change = re-export + reviewed diff in the same PR.

## Phases
Each phase lists what it does and when it is done.

### Phase 0: skeleton and spikes (done 2026-12-08)
- One product version for Python, Swift, Rust and the Linux metainfo (done: test_version.py,
  tools/bump-version.sh).
- `rust/` workspace, CI job (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo doc`, cargo-deny) on
  Linux and macOS next to the Python and Swift jobs. MSRV fixed in `rust-toolchain.toml` (1.100.1, the stable
  release of 2026-11-27; green on Linux and macOS since PR #43).
- Golden exporter + first snapshots committed; Python tests check them too (done: tools/export_golden.py,
  tests/golden/, test_golden.py).
- Spike A: uniffi library linked into the Xcode app (universal static lib / XCFramework, one call returning a
  string). Spike B: IOKit from Rust (objc2 / io-kit-sys) vs the hidapi crate: which one keeps the "fresh device
  per query" rule and survives `--repeat 60`. Spike C: nfpm .deb for amd64 + arm64 from CI (cross or native runner).
- Done when: CI green with an empty core, the three spikes written up here with a decision. Met: all three
  decided (below), CI green on every spike PR (main's run after #46 lost its macOS runners to GitHub capacity and
  was re-run).

#### Spike A: uniffi in the Xcode app (2026-12-08, branch spike-a-uniffi)
What was built: `crates/squire-ffi` (uniffi 0.33, proc macros, no UDL) exports `core_version() -> String`;
`crates/uniffi-bindgen` is the generator as a workspace binary, so it always matches the library's uniffi version.
`rust/scripts/build-macos-lib.sh [debug|release]` builds both Apple targets, merges them with `lipo` and generates
the Swift side from the static library itself (library mode; no cdylib needed) into `macos/Generated/`
(git-ignored): `libsquire_ffi.a`, `SquireFFIC/` (header + module map) and `squire_ffi.swift`. project.yml runs it
as the Squire target's first build phase ("Build Rust core") and links the library through build settings
(`LIBRARY_SEARCH_PATHS`, `SWIFT_INCLUDE_PATHS`, `OTHER_LDFLAGS -lsquire_ffi`); the generated Swift file is a source
of the app target. `Squire --rust-core` prints the string and quits (development aid, sends nothing).
Results:
- Works from a clean checkout: `build-release.sh` (and plain `xcodebuild`) with no `Generated/` folder gives a
  universal, ad-hoc signed app; `--rust-core` answers on arm64 and on x86_64 (Rosetta). Debug builds too.
- A Rust change alone relinks the app on the next Xcode build (checked). An unchanged core costs ~2 s per build.
- No XCFramework: Xcode resolves an XCFramework before any build phase runs, so one written by the build itself
  fails a clean build ("no XCFramework found"). For a macOS-only app it adds nothing; a plain universal `.a` does.
- Size: with `DEAD_CODE_STRIPPING: YES` (now set; Xcode's default for this project was off) the universal binary
  is 8.2 MB against 7.3 MB for main with the same setting, i.e. ~0.9 MB for the Rust runtime + uniffi (~280 KB of
  code per architecture). LTO / one codegen unit made no difference after dead stripping, so not set.
- Swift packages untouched: `swift test` and SquireCore / SquireHID do not see Rust. Release CI needs
  `rustup toolchain install` before `build-release.sh` (added to release.yml, plus `rust/crates/**`,
  `rust/scripts/**`, `rust/rust-toolchain.toml` in its PR paths).
- Licence: uniffi is **MPL-2.0** (file-level copyleft; our code stays MIT, unmodified MPL files only oblige us to
  point to their source). That is not "permissive only" as the ground rules say. deny.toml allows it for the nine
  uniffi crates by name only (plus `target-lexicon`, Apache-2.0 WITH LLVM-exception, generator only).
  Alternatives if MPL is unwanted: swift-bridge (MIT / Apache-2.0, smaller community) or a hand-written C ABI
  (`extern "C"` + a header; more code per function, no generator in the build).
Decision (owner, 2026-12-08): uniffi + universal static lib, linked via build settings, built by an Xcode phase;
MPL-2.0 accepted for the uniffi crates.

#### Spike B: IOKit from Rust vs the hidapi crate (2026-12-08, branch spike-b-iokit)
What was built: `crates/hid-spike` (macOS only; a no-op elsewhere) reads the battery of both bundled devices the
way the app polls: one read cycle per worker thread, under the shared device lock, the two approved battery reads
only, vendor-defined collections only, every wait bounded (1 s). Two backends behind one trait:
- `iokit`: own calls through objc2-io-kit / objc2-core-foundation (MIT / Apache-2.0 / Zlib). Same structure as
  the Swift transport: an IOHIDManager that only lists (matching vendor id + pages ff00..ff02, never opened), and
  per query a fresh IOHIDDevice created from the listed entry's service, scheduled on the thread's run loop,
  callback registered, written, pumped, unregistered, closed and released before the callback's context and
  buffer are freed. In Rust that order is enforced by ownership: the device object is a local of the function
  the context and buffer outlive. 196 lines, 11 `unsafe` uses.
- `hidapi`: the hidapi crate 2.6 (MIT; bundles the C library, built with `cc`). One `HidApi` per process, one
  `open_path` per query, dropped after it. 91 lines, no `unsafe`. Its macOS code (`mac/hid.c`) does what our rule
  asks: every open calls `IOHIDDeviceCreate` and starts its own read thread; close unregisters the callback,
  joins the thread, releases the device and only then frees the buffer.
Results (owner's Mac, both devices on one Omni):
- Both read keyboard 57 % / mouse 63 %, the same as `squire-probe`.
- `--repeat 60`: 60/60 with both values, no crash, for each backend.
- 2,000 reads back to back (no pause): 2,000/2,000 for each, no crash, no missing value. Memory flat: IOKit
  8,976 KB after 60 reads -> 8,992 KB after 2,000; hidapi 9,216 -> 9,424 KB (allocator noise, not per read).
- Time per read cycle (both devices): hidapi median 18 ms (p99 35, slowest 350: the receiver's slow radio slot);
  IOKit median 80 ms (p99 93). The IOKit gap is our loop (10 ms settle before the write, 20 ms run-loop slices),
  not IOKit itself; it could be tuned, hidapi already waits on a condition variable.
- Two traps in hidapi, both handled in the spike and to be kept in the core:
  - It opens **exclusively** (seize) by default; the `macos-shared-device` feature makes it shared, as the app
    and squire.py open. Without it a running Squire app and the CLI would lock each other out.
  - It lists one entry per top-level collection; entries of one interface share the path (`DevSrvsID:<id>`).
    The receiver has an interface mixing keyboard / consumer collections with vendor pages ffc0..ffc2, so the
    filter must be "every collection of the path vendor-defined" (the Linux rule), not "any". With "any" that
    interface would be opened once the vendor interface answers asleep. The path is also the interface key for
    "asleep ends one receiver" (two Omnis = two services = two paths); LocationID is not exposed.
- Not tested here (devices were on the Omni): cable routes and two receivers; both go through the same
  enumerate / open path code and come back in phase 4's hardware checks.
Costs of hidapi (weighed, accepted):
- C inside the Rust core: the bundled library is built with `cc`, so its memory safety is C's; a lifetime bug
  there is fixed upstream or in a patched copy, not by us directly. Every build needs a C compiler (also the
  arm64 Linux packages of spike C; Xcode provides it on the Mac).
- Defaults against our rules: exclusive open unless `macos-shared-device`; upstream changed this default before,
  so an update can change behaviour.
- Less control and diagnostics: a read thread per open device (harmless at our rate), no LocationID (a receiver
  is its path, which changes on replug), errors as text instead of IOReturn codes in `--debug`.
- Linux undecided: own hidraw plus hidapi on the Mac means two transport styles; hidapi's hidraw backend (not the
  libusb one ruled out for Python) could cover Linux, but whether it lists every collection of a node, as the
  "every collection vendor-defined" rule needs, is not checked yet.
- Licence fine print: the C library is GPL-3 / BSD / its own licence (we use BSD); cargo-deny sees only the
  crate's MIT. A note for the project licence decision, no blocker.
Guards that come with it: hidapi pinned (Cargo.lock, updates reviewed), a test that devices open shared
(`is_open_exclusive`), a test that every read passes a timeout > 0, the per-path vendor filter tested with a
mixed interface; the spike's own IOKit backend stays as the fallback until phase 4 is done.
Decision (owner, 2026-12-08): **hidapi crate** for the Mac transport (shared mode, per-path filter, open per
query). Less unsafe code of our own, the lifetime rule kept by hidapi's own open/close, faster as is, and the same
crate covers Windows for the later capture/compare CLI. Linux: own hidraw or hidapi's hidraw backend, decided in
phase 4. CoreBluetooth stays in Swift either way.

#### Spike C: Linux packages per architecture (2026-12-08, branch spike-c-packages)
What was built: `crates/squire-cli` (binary `squire`, only `--version` so far), a test package
`squire-gear-rust-spike` (`rust/packaging/nfpm-spike.yaml`, `/usr/lib/squire-gear-rust-spike/squire`, never
released) and `.github/workflows/packages-spike.yml` (PRs touching `rust/**`, or by hand):
build five ways -> one job packs a .deb + .rpm per variant -> every package installed and run in containers on a
runner of its own architecture.
Results (run 48122903482, all green):

| variant | runner | size | needs |
|---|---|---|---|
| glibc amd64, native | ubuntu-24.04 | 453 KB | GLIBC_2.34 |
| glibc arm64, native | ubuntu-24.04-arm | 472 KB | GLIBC_2.34 |
| glibc arm64, cross from amd64 | ubuntu-24.04 + gcc-aarch64-linux-gnu | 472 KB | GLIBC_2.34 |
| musl amd64, static | ubuntu-24.04 | 556 KB | nothing |
| musl arm64, static | ubuntu-24.04-arm | 627 KB | nothing |

- Every package installs, prints `squire 0.7.0-alpha` and uninstalls on Debian 12, Ubuntu 22.04 / 24.04 / 26.04
  and Fedora (latest), amd64 and arm64: 30 install runs, all ok. arm64 ran on real arm64 runners, no emulation.
- nfpm is architecture-independent: one amd64 job with the nfpm already pinned in release.yml packs both
  architectures (deb `amd64` / `arm64`, rpm `x86_64` / `aarch64`); no second pin.
- Native vs cross: same binary size and glibc need; cross costs an apt install of the linker (+14 s, job 34 s vs
  12-17 s) and only stays this simple while the crate graph is pure Rust. A C dependency (for example libudev if
  Linux took hidapi's hidraw backend) would need an arm64 sysroot or Docker-based cross; on a native runner it is
  one `apt-get install`. `ubuntu-24.04-arm` is free for public repositories (this one is).
- glibc vs musl: building on Ubuntu 24.04 still only needs GLIBC_2.34 (Ubuntu 22.04 has 2.35, Debian 12 2.36), so
  glibc reaches every distribution the Python package supports (python3 >= 3.10). New dependencies can raise it,
  which the install matrix would catch. musl runs everywhere too (+100-150 KB) but cannot be the PyO3 module of
  phase 7 option A, which must link the system Python's glibc.
- Fedora: `rpm -i` refuses unsigned packages on current Fedora (rpm 6: "does not verify: no signature"); the first
  run failed there. `dnf install ./file.rpm` installs them, which is what the README already tells Fedora users.
  The release .rpm is unsigned too, so the same applies to it; signing is a separate decision (a key to keep).
Decision (owner, 2026-12-08): **native runners per architecture** (`ubuntu-24.04` + `ubuntu-24.04-arm`),
**glibc** targets, one nfpm job for both, the install matrix (Debian 12, Ubuntu 22.04 / 24.04 / 26.04, Fedora;
both architectures) in release.yml when phase 5 ships the CLI. musl stays the fallback if the glibc floor ever
becomes a problem.

### Phase 1: model and protocol (pure)
- Registry: serde structs for devices.json with `deny_unknown_fields` plus the semantic checks of
  `squirelib/registry.py` (same error cases; port its tests).
- Framing, echo search (`"echo"` lengths), `ff aa` handling, allowlist (confirmed prefix + capability `allows()`,
  longest prefix wins), report ID per Target.
- Done when: golden allowlist + framing snapshots match; registry tests ported.

#### Phase 1 results (2026-12-08, branch rust-phase-1)
What was built in `crates/squire-core`:
- `registry/`: `check` (the checker on the untyped JSON, every problem at once with its path, same messages as
  Python's, values shown as there: `'1b04'`, `None`, `True`) and the typed model (`Registry`, `Device`, `Route`,
  `Command`, `Receiver`, `FirmwareUpdates`; every struct `deny_unknown_fields`; hex strings become numbers while
  loading). `Registry::bundled()` builds devices.json into the library; receiver routes are resolved and sorted at
  load. `echo_length`, `reads`, `confirmed_write_prefixes`, `by_kind` (an error unless exactly one).
- `protocol`: `frame`, `find_echo`, `is_error` (`ff aa`; at `[1]` only after this route's report ID).
- `routes`: `Target`, `build_targets` (receiver first, then cable).
- `capabilities/`: one module per capability with its devices.json parameters (typed) and the byte check of its
  writes (`allows`, plus `reply_expected` for per-key); `DeviceCapabilities` = confirmed prefix + owner's `allows`,
  longest prefix wins, save command. Builders, parsers and Changes stay phase 2 (power already has them).
- `allowlist`: `Allowlist::packet`, the one place packets are built (confirmed reads, writes only with
  `write = true`, report ID of the device's own routes), with Python's refusal messages.
Tests: `tests/golden.rs` checks allowlist.json (1,549 commands: read / write per model, owner, echo, ack; confirmed
prefixes, save command) and framing.json (4 targets, packets per length, 20 refusals with message, 43 echo / error
replies); `tests/registry.rs` ports test_devices.py's checker and model tests (plus: unknown keys refused, file order
of capabilities, the gate). A deliberately broken byte check fails the golden test (checked).
Findings:
- Differential check, not committed: 4,917 broken variants of devices.json (every key deleted, set to null / a
  wrong type / an out-of-range value) through both checkers. 4,868 give the same problems; 47 crash Python's
  checker (Rust lists problems instead); 2 differ: `true` as a range limit, which Python's `isinstance(True, int)`
  accepts and then reports every gradient / key id as outside "2..True" (Rust reports the one real problem).
  The others match exactly, problem order included.
- Key order: serde_json's `preserve_order` keeps devices.json's key order, so a device's capabilities stay in
  file order (prefix ties and "first capability with a save" as in Python) and problems come in Python's order. It
  pulls in `indexmap` and `foldhash` (Zlib); Zlib is allowed in deny.toml since (owner, 2026-12-08: reuse existing
  crates where the licence is permissive).
- Stricter than Python, on purpose: an unknown key anywhere is refused (the Python checker ignores most), and
  building a capability fails with a message where Python would raise a KeyError / StopIteration (a write command
  named in code, `angle_snapping`, `active_stage`, missing; a per-key command without `reply`; an effect write on a
  model without a "single" colour mode is refused, not a crash).
- Golden gap: no snapshot command has a gradient stop at position 0 (allowing it went unnoticed by the test); the
  Rust check refuses it like Python. Worth a near miss in tools/export_golden.py with phase 2.

### Phase 2: capabilities
- The 14 capabilities (battery, profile, led_zones, dpi, polling, sensor, surface, power, kb_profile, kb_layout,
  kb_lighting, kb_sleep, kb_warning, per_key) as one module each with a shared trait; Change with read-back check.
- Mouse/KeyboardSettings parse, key ids (ISO/ANSI), presets, lighting memory file format, low-battery rules,
  firmware manifest parse + version compare (two-digit display).
- Done when: every protocol.json vector passes; golden builders, parses and Changes match.

#### Phase 2 results (2026-12-09, branch rust-phase-2)
What was built in `crates/squire-core`, without I/O (files are read and written by the caller, as text):
- `capabilities/`: builders, parsers and `Change` for all 14 capabilities, with Python's refusal messages. A built
  capability is a `Cap` (enum, one variant each); `DeviceCapabilities` gives typed access (`caps.dpi()`,
  `caps.kb_lighting()`) next to the common `Capability` trait (`allows`, `parse`, `reply_expected`). Every builder
  checks what it built against the model's confirmed prefixes and its own `allows`, like Python's `checked()`.
- `Change`: packets built on the value read just before (lift-off keeps the surface, DPI keeps the stage colour),
  the reads, `extract` and `matches`. The edited value is JSON (`serde_json::Value`), the shape `--settings --json`
  prints, so sessions (phase 3) can show before / after without knowing the capability.
- `settings`: `MouseSettings`, `KeyboardSettings` (`Settings` = either); `DeviceCapabilities::parse` ignores a
  reply too short for a settings reply (mouse 20 bytes, keyboard 14) like Python, and pads the rest to 64.
- `kb_lighting`: `LightingOptions` (what people give) -> `value()` -> `LightingValue` (normalised) ->
  `packets()`; custom gradients `POS:RRGGBB,...`. `per_key`: key spec, packets, key ids per layout.
- `battery` (`Battery`, the low-battery notice rule), `bluez` (Battery1 from `busctl --json`), `firmware` (Gear
  Link URL and answer, version compare and two-digit display, checks, status, schedule, notices), `presets`
  (built-in key presets per layout, the presets file), `lighting_memory` (the remembered lighting per profile,
  the version 1 -> 2 migration), `text` (Python's spelling of values in messages, colours, hex).
Tests (`tests/golden.rs`): builders.json (669 rows: packets or message), parses.json (8 battery vectors, 13 mouse
and 20 keyboard replies, the full read of both, BlueZ, Gear Link, 121 version pairs), changes.json (27 edits,
55 read-back verdicts; extract() of the full read where the case does not alter it), every protocol.json write
recorded with its builder (rebuilt and put through the gate), and a new snapshot state.json (key presets: built-in,
file read / save, colours; the remembered lighting, 14 lookups and 4 saves; 8 low-battery steps), exported from
Python by `tools/export_golden.py` like the others. Broken builders, parsers and read-back checks were tried and
fail the tests (checked).
Findings:
- The phase 1 golden gap is closed: allowlist.json now has gradient chunks with a stop at position 0 (refused) next
  to the same chunk at 1 (allowed); a check that accepts 0 fails the test.
- Python behaviour kept on purpose, though odd: `polling`, `sensor`, `dpi` parse fixed read names (`settings`,
  `profile`, `dpi_xy`, `dpi_colors`) instead of devices.json's; the reply-too-short limits are per kind, not per
  read. Worth moving into devices.json once the Python core is retired.
- Where Python would fail on its own parsing (`int()` of a non-number in a gradient or key spec, `bytes.fromhex`),
  Rust gives Python's message text; the snapshots avoid those inputs (test_golden.py checks), so they are not
  compared.

### Phase 3: sessions on a fake transport
- Transport trait (enumerate, open, write, read with timeout); Sessions: exchange, query, read_settings,
  write_verified (save once, only on a match), multi-chunk writes with per-chunk echo, `c0 81` -> `c0 82` acks,
  reads a write depends on (`12 06`, `12 04 03`) in the same session, the Omni chunk repeat (injectable clock),
  candidate search with "asleep ends one receiver, not the search", Bluetooth merge (HID wins).
- Done when: the session tests of test_squire.py are ported and pass against a fake device replaying protocol.json.

#### Phase 3 results (2026-12-09, branch rust-phase-3)
What was built in `crates/squire-core`, still without real I/O:
- `transport`: the `Transport` trait (enumerate, open; `lock()` is a hook that holds nothing yet, phase 4 takes
  the device lock file there), `HidDevice` (write, read with a `NonZeroU32` timeout, so "0 = block forever" cannot
  be written), `OpenError` (permission denied = "no-access"), `enumerate_paths` (vendor collections only, the
  route's interface, each path once), and the `Clock` trait (`SystemClock`; tests pass one that only notes waits).
- `protocol::exchange`: drain stale input, write with each report length until one is taken, read past other
  traffic and the provisional `ff aa`, match the echo (devices.json length) or the acknowledgement (`c0 82`).
- `session::Sessions` (owns the registry, the targets and the allowlist): `exchange`, `query`, `read_batteries`,
  `read_all` (Bluetooth asked through a closure, only when a device has no HID value), `read_settings`,
  `write_verified` (awake check, read before, build on it, gate, chunks each echoed or acknowledged, the one full
  repeat after `CHUNK_REPEAT_PAUSE` for an echoed multi-chunk write whose chunk got only `ff aa`, read back, save
  only when asked and matched, counted only when echoed; dry runs as in Python), and `best_reading` (HID wins).
  `--debug` output is a log callback (`with_log`), not stderr.
- `Change` now knows whether its packets are fixed (a dry run of those needs no device) or built on a read.
Tests (`tests/session.rs`, 55): a fake transport whose devices answer per packet: a Keris that keeps LED, power,
sensor, polling, surface / lift-off and DPI state and a Falchion that keeps effect, sleep and warning and can
refuse a chunk (both as in test_squire.py), the protocol.json battery vectors, scripted replies for single
exchanges. Ported: EchoTests, QueryTests, RealCaptureTests, read_all, ModelIdentityTests (second mouse model on a
cable only), the Bluetooth merge, ReadMouseSettingsTests, the write tests of LED, power, sensor, polling,
lift-off / surface, DPI, per-key acknowledgement and dry run, and KeyboardWriteTests' session cases. New: two
receivers where one answers only `ff aa` (reads and the write go on to the other), asleep on every path, no access.
Saving on a mismatch, no chunk repeat, asleep ending the search, the first path winning and a merge where HID
always wins were tried and fail the tests (checked).
Left for phase 5 (they live in Python's writes.py, not the session): the lighting result's "colour cannot be read"
note and remembering it once saved, and refusing `--save` with per-key colours.

### Phase 4: real transports + read-only CLI
- hidraw (descriptor parse, only nodes whose every top-level collection is vendor-defined), macOS via hidapi
  (spike B: shared mode, every collection of a path vendor-defined),
  device_lock on the same file as Python and Swift (`squire-gear-device.lock`) so old and new processes serialise,
  BlueZ Battery1.
- `squire --version --list --debug --settings --keyboard-settings --json --swiftbar`; writes only as `--dry-run`.
- Done when: on the owner's hardware (Mac + Linux; cable, Omni, two Omnis, Bluetooth) the Rust and Python outputs
  are identical (diffed), and `--repeat 60` style polling runs without a crash on the Mac.

#### Phase 4 results (2026-12-09, branch rust-phase-4)
- New crate `squire-io` (everything that touches the OS; `squire-core` stays without I/O):
  - `hidraw` (Linux): sysfs + report descriptors, one entry per node with its lowest top-level usage page, so a
    node that mixes vendor and input collections is never opened. Reads poll with the timeout.
  - `hidapi_backend` (macOS): the hidapi crate in shared mode, a fresh device per session. Every entry of a path
    carries the lowest usage page of that path (the spike B rule).
  - `lock`: an exclusive flock on `squire-gear-device.lock` in `$XDG_RUNTIME_DIR` or the state folder, the file the
    Python and Swift apps use.
  - `bluez`: one busctl call with a 3 s timeout. `board`: DMI. `state`: `state_dir()` with `SQUIRE_STATE_DIR`.
  - Open errors read like Python's (`[Errno 13] Permission denied: '/dev/hidraw9'`), so `--json` and `--debug`
    stay equal.
- `squire` (crate `squire-cli`, clap):
  - Reads: `--version --list --debug --json --swiftbar --settings --keyboard-settings --list-surfaces`.
  - Every `--set-...` with its options, only with `--dry-run`; without it, "refused" and exit 2.
  - New, Rust only: `--repeat N` reads the batteries N times in one process (the Mac crash check, like
    `squire-probe --repeat`).
  - Not yet (phase 5): `--notify`, `--check-firmware` and the key preset commands.
- Settings JSON: `name`, `connection` and `raw` are serialised like Python's. The LED zones, LED speeds and raw
  replies keep their read order (`indexmap`; a BTreeMap sorted them).
  The golden test now compares the JSON text, so the key order counts. It missed the order before, because JSON
  map equality ignores order.
- Session `--debug` lines read like Python's (`open b'/dev/hidraw9' (report id 2)`).
Diffed against `squire.py` on the owner's Linux machine (Omni, both devices, awake and asleep), stdout and exit codes:
- `--list`, the default output, `--json`, `--swiftbar`: identical.
- `--settings` and `--keyboard-settings`, text and JSON: identical. The battery reply's voltage bytes change from
  read to read.
- `--debug` stderr: identical.
- 14 dry runs: identical. They include the ones that read first (lift-off, surface, DPI), the refused ones (exit 2)
  and `--json`.
Only an invalid choice reads differently: argparse prints its usage, Rust prints the capability's message, and
both exit 2.
Tests: `squire-io/tests/io.rs` ports DescriptorTests, HidrawBackendTests (a fake sysfs with symlinks),
HidrawDeviceTests (a pipe) and BoardReadTests, and adds the lock (held, released, unusable path). `squire-cli` has
a clap consistency test.
Two Omnis on Linux (2026-12-09): with the empty receiver first in the list, both CLIs read it, get `ff aa` and go
on to the receiver the devices are paired with. All 10 checks give the same output, `--debug` shows the same paths
and replies, and the read-first dry runs pass the empty receiver too.
Keyboard on the cable, Linux (2026-12-09): the Omni answers `ff aa` for it, both CLIs go on to the wired route and
open only interface 1 (`ff00`; interface 2 mixes vendor and input collections). All nine checks give the same output,
including the 65-byte dry runs, and `--debug` shows the same paths and replies.
Mouse on the cable, Linux (2026-12-09): the Omni answers `ff aa`, both CLIs go on to interface 0 (`ff01`, 65-byte
packets; interface 2 mixes collections and is skipped). All 10 checks give the same output: settings text and JSON
(wired firmware 01.00.10) and the read-first dry runs. `--debug` shows the same paths and replies.
Both devices on Bluetooth, Linux (2026-12-09): the Omni answers `ff aa` for both, the Bluetooth hidraw nodes (input
collections only) are never opened, and both CLIs take the levels from BlueZ's Battery1 (one busctl call). All
seven checks give the same output (`--list` with the Bluetooth lines, the default output, `--json`, `--swiftbar`,
settings "asleep"), and `--debug` shows the same paths and BlueZ lines. Linux is complete: Omni, two Omnis,
both cables, Bluetooth.
Mac (2026-12-09): tested by the owner (`--repeat 60`, outputs against the venv's `squire.py`). CI fixes from that
round: cargo-deny's `allow-wildcard-paths` (path dependencies between our crates), and hidapi's
`disable_device_discovery()` + `new()` in place of the deprecated `new_without_enumerate()`.
Packages (spike C's install matrix caught it, as predicted): the first `std::process` use (busctl) adds weak
references to `pidfd_spawnp` / `pidfd_getpid`. Built on Ubuntu 24.04 these carry `GLIBC_2.39`. amd64 still starts
on older glibc, but the arm64 loader refuses the binary on Debian 12 and Ubuntu 22.04. The glibc builds now run on
Ubuntu 22.04 (glibc 2.35), the oldest supported release; release.yml must do the same in phase 5.

### Phase 5: writes, firmware, state
- Writes enabled per capability only after the owner has compared `--dry-run` bytes with `squire.py --dry-run`,
  then each confirmed write tested once per route (cable, Omni) with read-back. Per-key, multi-chunk lighting and
  surface (read-before-write) get their own check.
- `--check-firmware` (squire-net: one request, User-Agent "Squire", cable pid only), `--notify`, state_dir and
  SQUIRE_STATE_DIR, keyboard-lighting.json, firmware.json compatible with today's files.
- Done when: the CLI covers all of squire.py; the owner has re-confirmed every write. From here the Rust CLI can
  ship (e.g. inside the Mac zip and the packages) while the apps still run their own cores.

#### Phase 5 results (2026-12-09, branch rust-phase-5)
- `squire` covers all of `squire.py` now:
  - Writes: every `--set-...` is sent (awake check, reads it depends on, write, read back, `--save` only on a
    match). After a lighting write the result says only the effect was read back. Once saved, the value is
    remembered for the profile read back (keyboard-lighting.json). Per-key colours report the effect read back and
    refuse `--save`.
  - `--kb-presets`, `--save-kb-preset`, `--delete-kb-preset` (keyboard-keys.json, written atomically).
  - `--notify` (notified.json, the Python apps' spelling).
  - `--check-firmware` (firmware.json: attempt, success, notified versions; the window's "daily" switch is read
    again before writing).
- squire-io: `net` (the plan's squire-net crate as one module, since a crate of its own would add nothing; the
  one web request: ureq + rustls with ring, certificates checked against the system's trust
  store, User-Agent "Squire", 10 s), `notify` (notify-send / osascript, arguments only, 10 s bound),
  `state::read_state_file` / `write_state_file`. squire-core `firmware`: `check` (reads, then one request through a
  closure), `record`, `daily`; tests in `tests/firmware.rs` against protocol.json's Gear Link answer.
- New licences in deny.toml, from the HTTPS stack: ISC (rustls, ring, webpki, untrusted), BSD-3-Clause (subtle),
  CDLA-Permissive-2.0 by name for webpki-root-certs (Mozilla's CA list, only on targets without a system store).
  ring, not rustls' default aws-lc-rs: aws-lc-rs needs cmake and a large C build on every runner. rustls 0.23.48
  marks ring deprecated because it has no post-quantum key exchange, which a public version list does not need.
- Diffed against `squire.py` on the owner's Linux machine (mouse on the Omni, stdout, stderr, exit codes and the
  files written):
  - Key presets: 12 calls, identical (list, save, the refused saves, `@NAME`, delete).
  - The presets file: byte for byte.
  - `--check-firmware`, text and `--json`: identical.
  - firmware.json: equal apart from the times.
  - A failed request: exit 1 from both, but the error text is the library's: Python says
    `<urlopen error [Errno 111] Connection refused>`, Rust `io: Connection refused (os error 111)`.
  - `--notify` with no battery low: identical.
  - 36 dry runs, every write including the multi-chunk lighting and the refused ones: identical. Two with an
    invalid choice (`--thickness medium`) read differently, as in phase 4.
- Writes on hardware, Linux, both devices on the Omni (2026-12-09, owner's go). Every write was sent once unsaved
  and then the write restoring the value read before. All 29 answered `ok`: written, read back, matching.
  - Mouse: LED, power, angle snapping, angle tuning, polling, DPI value (stage colour kept from the read before),
    active stage, stage count, lift-off (surface kept), surface (lift-off kept).
  - Keyboard: sleep, warning, lighting single-colour, rainbow (three chunks) and quicksand (two chunks), per-key
    (`c0 82` acknowledged; the effect read back).
  - One `--save` per device with the value it already had: `50 03` and `50 55` echoed, "saved".
  - A saved lighting (profile 1's own starry night) rewrote keyboard-lighting.json byte for byte as Python had
    written it.
  - The Omni's chunk repeat was not needed in this run (no `ff aa` on a chunk); session tests cover it.
  - Found on the way: the first run sent nothing. The CLI still passed phase 4's fixed `dry_run = true` to the
    session, and no test covers the CLI's call into it.
- Keyboard on the cable (same day): the same nine keyboard steps (65-byte packets on interface 1) all `ok`, the
  `50 55` save echoed, profile 1's lighting saved back.
- Mouse on the cable (same day): the same 20 mouse steps (65-byte packets on interface 0) all `ok`, the `50 03`
  save echoed. Linux is complete: every write on both routes of both devices.
- Mac (2026-12-09, owner's go; release build, both devices on the Omni):
  - The same 29 steps through hidapi: all `ok`, every exit code 0. Before the run, the mouse's settings were read and
    matched the restore values hardcoded in the check. The mouse read back exactly as before. `50 03` and `50 55`
    echoed. Rainbow (three chunks) and quicksand (two chunks) went through without the Omni's chunk repeat.
  - Found on the way: `50 55` stores everything the keyboard holds in RAM, unsaved lighting included. The check ran
    its keyboard save after the lighting steps, so profile 1 kept the test's quicksand (the owner restored it). Any
    keyboard save after an unsaved lighting write saves that lighting; a hardware check must save before it writes
    lighting.
  - `--check-firmware` (text and `--json`) and `--notify` with no battery low: identical to the venv's `squire.py`.
    The request went through against the macOS trust store. firmware.json is equal apart from the time.
  - A low-battery notification from `squire --notify` was shown on the Mac (osascript; owner, 2026-12-14).
  - Not tested on the Mac: writes on the cable.
- The temporary hardware check (tools/write-check.sh) was removed again once Linux and the Mac had passed.
- Shipping (decision 4):
  - release.yml builds the CLI on `ubuntu-22.04` and `ubuntu-22.04-arm`. One job packs both architectures with the
    pinned nfpm: `squire-gear_<v>-1_{amd64,arm64}.deb` and `squire-gear-<v>-1.{x86_64,aarch64}.rpm`.
  - A new job `install` installs every package with apt / dnf (dependencies included) on Debian 12, Ubuntu
    22.04 / 24.04 / 26.04 and Fedora, both architectures. It runs `squire --version`, `squire --list-surfaces` and
    `squire.py --version` there. The draft release waits for it.
  - Spike C's workflow and test package are removed, since release.yml now does what they did.
  - `linux/build-packages.sh` builds the CLI for the machine it runs on (or packs `SQUIRE_BIN` + `ARCH`).
  - Mac: `macos/scripts/build-release.sh` runs `rust/scripts/build-macos-cli.sh` (universal binary via `lipo`),
    copies it to `Contents/Helpers/squire` and signs it before the bundle.
  - `[profile.release] strip = "symbols"`: the binary goes from 6.1 to 4.7 MB (Linux amd64). The HTTPS stack
    accounts for most of the growth over the spike's 0.45 MB.

### Phase 6: Mac app on the Rust core
- squire-ffi (uniffi): sessions, settings, Changes, firmware; blocking HID calls run off the main thread.
  CoreBluetooth stays in Swift and hands levels to the core's merge.
- Replace SquireCore + SquireHID step by step (batteries first, then settings pages, then Apply); the SwiftUI views
  stay. squire-probe retired in favour of the Rust CLI. build-release.sh and project.yml build the universal lib.
- Done when: `--demo --screenshot` images identical before/after, the app tested on the owner's Mac (batteries,
  every page, Apply), Swift tests reduced to UI-side logic.

#### Phase 6 progress (branch rust-phase-6)
- Hidden switch (owner's choice, 2026-12-13): `defaults write io.github.phifogg.squire core rust` puts the reads
  already moved on the Rust core, `defaults delete io.github.phifogg.squire core` goes back to Swift (the default
  until the owner flips it). Read at every poll; `-core rust` on the command line sets it for one run. The app's
  `CoreSwitch` is the only place that picks; phase 8 removes it together with the Swift core.
- Step 1, batteries (2026-12-13): squire-ffi exports `Core` (`read_batteries`, `merge_bluetooth`, `device_ids`) and
  the `BatteryReading` record. `read_batteries` opens a fresh hidapi transport per call and takes the device
  lock, so `Core` holds no device between calls and is shared by the menu bar poll and the settings window
  (`Clock` is now `Send + Sync` for that). CoreBluetooth stays in Swift; its levels go through `merge_bluetooth`.
  The Linux-only status `no-access` becomes `.error` in Swift. Still on the Swift core: settings reads, Apply,
  low-battery notices (UserDefaults state), the firmware check.
  - Tests: squire-ffi reads both devices through a fake Omni answering with protocol.json's captures; merge and
    conversion round trip.
  - `--demo --screenshot`: byte-identical for main, the Swift core and `-core rust`. Corrected 2026-12-14: the
    four arguments used (none, `keyboard`, `keyboard edit`, `wheel`) gave only two distinct views, the keyboard
    page and the mouse's wheel zone (see step 3b).
  - `Squire [-core rust] --read-batteries [N]` (development aid): the menu bar poll (`CoreSwitch.poll`: HID, then
    Bluetooth for a device without a value, merged) N times on a background queue, printed. On the owner's Mac (2026-12-13, both devices on the Omni, debug build): 60 polls per core in
    one process, no crash, all 120 `ok` and line for line identical (keyboard 38 %, mouse 55 %, warning 20 %);
    Swift 5.9 s, Rust 4.1 s. `squire --repeat 60`: 60/60 ok.
  - Mouse on the cable, Omni unplugged (same day): 3 polls per core, identical (wired, 55 %, charging, warning
    20 %); the keyboard absent from both.
  - Keyboard on the cable, nothing else attached (same day): 3 polls per core, identical (wired, 38 %, charging,
    warning 20 %).
  - Mouse on Bluetooth only, nothing on USB (same day): 3 polls per core, identical (bluetooth, 56 %, no charging
    flag or warning level, as GATT gives neither); the merge ran in Rust for `-core rust`.
  - Open: a device asleep with `-core rust`; the menu bar app over a day with `core rust`.
- Step 2, settings reads (2026-12-13): `Core.read_mouse_settings` / `read_keyboard_settings` return records
  mirroring squire-core's settings (LED zones as a list in read order, `raw` keyed by the devices.json read
  names, the battery read as `battery`, as the Swift pages expect). `CoreSwitch.readMouseSettings` /
  `readKeyboardSettings` feed the settings window's pages and the firmware check's installed versions. Apply
  still writes through the Swift core and reads back there.
  - Tests: both devices through a fake Omni answering with protocol.json's settings captures; every `expect`
    value arrives in the record, `raw` holds each reply from the echo on; the wrong kind is an error, no device a
    `not-found` status.
  - `Squire --compare-settings [N]` (development aid): each device read with both cores in one process, the Swift
    structs compared field by field. No device attached: both `not-found`, identical. `--demo --screenshot`:
    still byte-identical to main for both cores.
  - Both devices on the Omni (owner's Mac, same day): `--compare-settings 5`, all 10 reads `ok` and identical. The
    reads were far from defaults (mouse: 4 DPI stages, three different LED zones, surface 0b with its parameters,
    high lift-off; keyboard: starry night, CH-DE ISO, both firmware versions).
  - Mouse on the cable, nothing else (same day): `--compare-settings 3`, all `ok` (wired) and identical; the
    keyboard `not-found` in both.
  - Keyboard on the cable, nothing else (same day): 38 rounds, every parsed field identical; 2 rounds differed
    only in `raw["battery"]`'s voltage bytes (one: Swift `00 00`, Rust `09 0f` read a moment later). The keyboard
    changes them between reads while charging: each core alone, over 40 and 80 reads, saw only nonzero, varying
    values (`1c 0f`, `22 0f`), so the two back-to-back reads of the comparison can differ there. Not a core
    difference; neither core puts the voltage in the settings.
  - Open: the settings window used with `core rust`.
- Step 3a, planned packets (2026-12-13; nothing written): squire-ffi `Edit` (one case per edit the window makes:
  LED zone, power, angle snapping / tuning, lift-off, surface, polling, DPI stage, active stage, stage count,
  keyboard sleep, warning, lighting, per-key colours), turned into the core's `Change` by the owning capability.
  `Core.plan_write(device, edit)` returns the packets it would send; an edit built on the current value reads the
  device first. Swift maps `SettingChange` / `KeyboardChange` onto `Edit` (`CoreSwitch.swift`).
  - Tests: every golden builder case of the fixed edits (LED, power, polling, sensor, sleep, warning, 184
    lighting cases) plans the golden packets or is refused, with a transport that fails if touched; per-key; the
    built edits (DPI keeping the colour read, lift-off without a surface, surface, active stage) on the fake Omni.
  - `Squire --compare-writes` (development aid): 24 mouse and 17 keyboard sample edits, the packets of both
    cores side by side. Sends only the settings reads.
  - Both devices on the Omni (owner's Mac, 2026-12-14): all 41 sample edits plan identical packets in both
    cores, built on what each read (lift-off kept surface 0b and its parameters, surface kept high lift-off, DPI
    stage 1 kept its colour; rainbow / ripple three chunks, quicksand two, 20 keys two per-key packets).
- Step 3b, Apply (2026-12-14; nothing written to a device yet): `Core.write(device, edit, save)` runs
  `write_verified` and returns `WriteOutcome` (status, packets sent, saved, message, the settings read back).
  squire-core's `WriteResult` gained `after_settings` (not in `--json`), and the read-back keeps each reply in
  `raw` (the keyboard page needs `raw["battery"]` after a sleep or warning change). The pages' Apply loops call
  `CoreSwitch.writeMouse` / `writeKeyboard`; order, the single save with the last edit, no save for per-key
  colours and the lighting memory stay in Swift.
  - Tests: a matching write is read back and saved (`03 51 31 04 00 03`, `03 50 03`); a mismatch is not saved
    and sends no save; a refused value sends nothing; a silent device writes nothing; a keyboard sleep write
    keeps the battery reply read back.
  - Screenshots, retaken at the display's new scale (1x) against a fresh main build: every view identical for
    both cores, each taken up to three times (the window's focus state now varies between captures). Only three
    distinct images came out of seven views: the dev aid's sample edits and page switch (scheduled 1.5 s after
    launch) do not show on main either, so the views are the keyboard page and the mouse's wheel zone.
  - `Squire --write-check [--run]` (development aid, `CoreWriteCheck.swift`): every kind of write once through
    the Rust core, each followed by a write restoring the value read before, neither saved; one save per device
    rewriting a value it has, the keyboard's before any lighting write; lighting only when the profile's lighting
    is remembered, so it can be put back. Without `--run`: the plan with the packets, reads only.
  - On the owner's Mac (2026-12-14, owner's go, both devices on the Omni, debug build): 31 writes, all `ok`; both
    saves (`50 55`, `50 03`) echoed. Keyboard: sleep, warning, static, rainbow (three chunks) and quicksand (two
    chunks) without the Omni's chunk repeat, per-key (20 keys, two `c0 81` packets acknowledged), profile 1's
    starry night restored. Mouse: LED, power-off, angle snapping, angle tuning, polling, DPI value (colour kept),
    active stage, stage count, lift-off (surface kept), surface (lift-off kept). Read afterwards: both devices as
    before the run.
  - Apply in the settings window with `-core rust --settings` (owner, 2026-12-14): working.
  - Keyboard on the cable, mouse on the Omni (2026-12-14, owner's go): 31 writes, all `ok`, the keyboard's ten
    steps (save, lighting chunks, per-key) over the cable. Read afterwards: both devices at the restored values.
  - Mouse on the cable, keyboard on the Omni (2026-12-14, owner's go): 31 writes, all `ok`, the mouse's 21 steps
    (save, every setting and its restore) over the cable. Read afterwards: both devices at the restored values.
    Every write kind has now passed on the Omni and on the cable.
- Step 4, low-battery notices (2026-12-14): `low_battery(batteries, notified)` (squire-ffi, no device) runs the
  core's rule and returns the notices (title and body as the app showed them) and the notified set. The set stays
  in the app's UserDefaults (`notificationState`), not in notified.json: sharing it with the CLI would change
  behaviour, the owner's call. `BatteryStore` posts what `CoreSwitch.lowBattery` returns, identifiers unchanged.
  - Tests: once per discharge, not twice while low, asleep keeps the flag, charging resets it, 0 never warns.
  - `Squire --compare-low-battery` (development aid, no device): both rules over every level 0-100 and asleep,
    warning level none / 0 / 10 / 20 / 50, charging, notified or not: 2040 cases, 0 different.
- Step 5, the firmware check's request (2026-12-14): `Core::fetch_firmware()` asks Gear Link for the bundled
  models' cable pids through squire-io's `fetch_gearlink` (ureq + rustls, User-Agent "Squire", 10 s) and returns
  the parsed entries per pid. `BatteryStore` gets them from `CoreSwitch.fetchFirmware()`; reading the installed
  versions (step 2), comparing, the state and the notices stay as they were. A Rust error reaches the window as
  its plain message.
  - Test: protocol.json's captured Gear Link answer gives one record for 1c0c, and the core's pid list builds the
    captured URL.
  - `Squire --compare-firmware` (development aid, no device; two requests): both cores' answers identical
    (1c0c: device 1.00.10, receiver 7.00.07, tool 1.00.06).
- Menu bar run with `-core rust` (2026-12-14): the app crashed on its second poll (60 s), every time, in
  CoreFoundation (`__CFCheckCFInfoPACSignature` in `CFRunLoopAddSource`, from `IOHIDDeviceScheduleWithRunLoop`
  under hidapi's `hid_enumerate`). hidapi keeps one IOHIDManager per process, scheduled on the run loop of the
  thread that started it, and schedules every device a listing adds there; the app started it on the poll
  queue's pooled worker thread. Fix in squire-io: hidapi starts once on a thread of its own that lives as long
  as the process and never runs its run loop (`start_once`), the situation of the CLI's main thread. Under lldb:
  crash at 61 s before, 6 minutes / 6 polls clean after. Not reproduced outside the app (plain threads and a
  dispatch queue in a test process ran clean), so there is no automated regression test.
  - Also seen: `SMAppService.mainApp.status` (the popover's "Launch at login" toggle) blocks the main thread
    while SwiftUI builds the menu; once for over a minute (no icon). Swift-side, older than phase 6. Fixed:
    `LaunchAtLogin` (Views.swift) asks for the status and registers / unregisters on a queue of its own; the
    toggle shows the last answer, refreshed when the popover opens.
- A day in the menu bar with `-core rust` (owner, 2026-12-14, under lldb): 1 h 25 min, ~85 polls, no crash, no
  core error, 49 MB, 8 threads, idle between polls; owner saw nothing wrong in the menu, Settings or Apply.
- Rust is the default core (owner, 2026-12-14): `core` unset = Rust, `defaults write io.github.phifogg.squire
  core swift` (or `-core swift` for one run) = the Swift core, which also reads if the Rust core cannot start.

### Phase 7: Linux on the Rust core
- Decision point (owner): **A** PyO3 module: squirelib becomes a thin shim over `squire_core`, the GTK 3 tray and
  GTK 4 window stay Python (least UI work, recommended first). **B** gtk4-rs window + ksni tray: Python gone, more
  UI work, one language.
- Packages stay per architecture as since phase 5, udev rule unchanged.
- Done when: the .deb tested as in CLAUDE.md (every file present, CLI, tray + Settings… with both devices) and the
  SwiftBar plugin shows both devices and a low-battery notice through the Rust CLI on the owner's Mac.

#### Phase 7 progress (branch rust-phase-7)
- Option A now, B later (owner, 2026-12-15).
- squire-core `edit`: one serde `Edit` per kind of write (LED, power, sensor, surface, polling, DPI, stages, keyboard
  sleep / warning / lighting / per-key), turned into a `Change` by its capability. squire-ffi's uniffi `Edit` now
  converts into it instead of mapping to the capabilities itself (same behaviour, its tests unchanged).
- squire-py (`squire_rust`, PyO3 0.30, abi3-py310: one module for every python3 >= 3.10): `read_all` (hidraw, then
  BlueZ for a device without a HID value), `read_settings`, `write` (write_verified; the save only on a match),
  `commands` (an edit's packets without a device), `fetch_gearlink`, `set_debug`, `version`, `device_ids`. Values
  cross as JSON with squirelib's dataclass fields (squire-core's structs already serialize to them); device calls
  take the device lock and release the GIL. Refusals are `ValueError` as in squirelib. The binding is behind the
  crate's `python` feature, so `cargo test` needs no libpython; module builds set `PYO3_BUILD_EXTENSION_MODULE`
  (otherwise PyO3 links the build machine's libpython3.x and the module loads only with that Python; checked with
  readelf in build-linux-py.sh and release.yml).
- squirelib/rust.py is the switch: the Rust core answers when `squire_rust` imports and its version equals
  `__version__`; `SQUIRE_CORE=python` (or no module: a from-source install without cargo, the Mac's SwiftBar venv)
  keeps the Python core. squirelib.core routes `read_all`, `read_*_settings` / the new `read_settings(device)`,
  `apply_change` (every capability's `Change` carries its `edit`) and firmware.fetch_gearlink through it; a fake
  device (`hid`) and dry runs stay in Python, so the existing tests and golden snapshots keep testing the Python
  core (they set `SQUIRE_CORE=python`). Show bytes, presets, the remembered lighting, notices and firmware state
  stay Python for now. Tray and window `--debug` name the core.
- Packages: `/usr/share/squire-gear/squire_rust.abi3.so` per architecture, built in release.yml's `cli` job on
  Ubuntu 22.04 next to the CLI; the install job checks on every distribution that squirelib picks the Rust core.
  linux/install.sh builds the module when cargo is there.
- Tests: squire-py on a fake Omni (settings JSON = the dataclass fields in order, a write read back and saved, a
  refused edit sends nothing); test_rust_core.py: the switch, the routing, and 224 edits over every model's
  parameters building the same packets in both cores (CI builds the module on Linux).
- On the devices (owner's Linux machine, 2026-12-15/16, awake): batteries and both settings reads identical in both
  cores via the Omni and on the cable (each device), and the keyboard's battery over Bluetooth (BlueZ); the mouse on
  Bluetooth was skipped (same code path). Every write kind once via core.apply_change on the Rust core, via the Omni
  and on the cable (mouse LED, power, polling, angle snapping / tuning, lift-off, surface, DPI, active stage, stage
  count; keyboard sleep, warning, lighting, per-key), each read back and restored, one save per device and route
  (`50 03`, `50 55`) after the restore; final read equal to the first.
- Open, in this order:
  1. The .deb in daily use (tray + Settings…, a day in the top bar).
  2. The Swift app build with the moved `Edit` (squire-ffi, macOS CI).
     Done (2026-12-16): the app builds in Xcode (Debug, arm64); `--compare-low-battery` 2040 cases, 0 different;
     `--compare-writes` with both devices via the Omni: 41 alike, 0 different.
  3. Last: the SwiftBar plugin calls the Rust CLI (`squire --swiftbar --notify`) instead of the Python venv
     (macOS). `install.sh` takes the CLI from `Squire.app/Contents/Helpers/squire` (`~/Applications` or
     `/Applications`), else builds it with cargo, and no longer creates the venv; README's "command line and
     SwiftBar" section and `<xbar.dependencies>` follow.
     Done in code (2026-12-16, branch rust-phase-7-swiftbar): `install.sh [--build] [folder]`; the plugin runs
     the app's `Contents/Helpers/squire` (follows app updates) or, with `--build` or without the app,
     `bin/squire` in the state folder, built by build-macos-cli.sh with `SQUIRE_BUILD` from tools/build-id.sh.
     A missing CLI shows a hint in the menu instead of an error. The state folder stays; the old venv,
     `squire.py`, `squirelib`, `devices.json` and `BUILD` there are only named with an `rm` line. README,
     CONTRIBUTING and the issue templates ask for the app's CLI instead of the venv. Both ways run on the Mac
     (no device connected). Open: the owner's plugin with both devices and a low-battery notice.

### Phase 8: retire the old cores
- Remove the Python core (or keep only the PyO3 shim) and the Swift core; CLAUDE.md layout, checklist and README
  updated; golden snapshots stay as Rust test vectors.
- Decided (owner, 2026-12-16): start now on main and release as 0.9.0 once the steps are done (no waiting period:
  the owner is the only user so far); 0.8.x keeps both fallbacks (`SQUIRE_CORE=python`, `defaults write ... core
  swift`; a 0.8.x fix branches from v0.8.0). Python side on Linux, the Swift side in a session on the Mac. linux/install.sh requires cargo (the
  packages stay the way without a Rust toolchain).
- Steps, one PR each:
  1. The Python CLI goes: the Rust CLI's output is tested against golden `cli.json` (a fake Omni in squire-core
     behind the `testing` feature, shared with squire-py's tests), squire.py keeps only `__version__`,
     squirelib's `writes` and `swiftbar` go, linux/install.sh builds the Rust CLI and module (cargo required).
  2. squire-py gives the Linux UI what it still takes from the Python core: each capability's options (zones,
     modes, speeds, gradients, directions, DPI range, surfaces, power and sleep codes, key ids), settings parsed
     from captures (`--demo`), a command framed for its route (Show bytes), the lighting value check, presets,
     the remembered lighting, the low-battery rule and the firmware comparison and state.
  3. squirelib becomes the shim over it: capability objects only build edits; transport/, protocol, session,
     registry's checker, the parsers, bluetooth and the `SQUIRE_CORE` switch go. The Python core's tests go
     (Rust has them); the UI tests run on the module. Golden files become fixed Rust vectors (export_golden.py and
     test_golden.py go; a behaviour change edits them by hand in the same PR).
  4. Mac session: the app's pages, editors and settings models on the uniffi types; CoreSwitch, CoreChecks,
     CoreWriteCheck, SquireHID and squire-probe (`squire --repeat N` replaces it) go; SquireCore keeps UI-only
     logic (sidebar rules, page zones, key layout) or moves into App/; `swift test` keeps those tests.
  5. CLAUDE.md, README, CONTRIBUTING, CI and release.yml follow each step; then 0.9.0 (done: version bumped 2026-12-16).
- Step 1 done (PR #61): squire.py holds only the version, the Rust CLI is tested against cli.json.
- Step 2 (branch rust-phase-8-ui): squire-core `options` (each capability's choices as JSON, for both bindings),
  `testing::FakeOmni`; squire-io `firmware::run` / `load_state` / `set_daily` and `notify::notify_low_battery`
  (moved out of the CLI, which uses them now) and the state file names; squire-py `options`, `parse_settings`,
  `packet`, `lighting_value`, `key_presets` / `save_key_preset` / `delete_key_preset`, `remembered_lighting` /
  `remember_lighting`, `notify_low_battery`, `send_notification`, `firmware_run` / `firmware_state` /
  `set_firmware_daily` / `firmware_due` / `firmware_status`; squirelib/rust.py wraps them. test_rust_core.py
  compares each with the Python core (options, the demo parse, framing, lighting values over every effect and
  option, presets and remembered lighting read across both, firmware status and schedule); not compared from
  Python: `notify_low_battery` (it would show real notifications; its rule is the golden state.json one). Nothing
  in the window uses them yet: step 3.
- Step 3 (branch rust-phase-8-shim): squirelib is the shim. Gone: registry, transport/, protocol, routes,
  session, bluetooth, writes, capabilities/ (the builders, byte checks and parsers), the `SQUIRE_CORE` switch,
  tools/export_golden.py, test_golden.py, test_squire.py and the Python checker / model / firmware-run tests (Rust
  has them). squirelib keeps: core (models from the module, reads, Apply, the demo parse, Show-bytes framing),
  capabilities.py (choices from `options`, edits only; a Change's packets come from the new `planned`, which also
  checks the values when the change is built), the dataclasses, and the wording of the firmware page; presets,
  remembered lighting, the low-battery rule (new `low_battery`: notices without showing them, so the tray keeps its
  D-Bus notifier) and the firmware check run in Rust. `options` gained raw codes (polling, sleep), gradient stops,
  quicksand's scale and the key rows per layout; squire-py also `devices`, `gradient_stops`,
  `builtin_key_presets`; firmware notices carry their device. A missing or stale module is an ImportError (no
  fallback); CI's Python job runs on Linux with the module, release.yml's tests take the built one. The packages
  no longer carry devices.json (built into the module). All 23 `--demo` screenshots identical before and after.
- Step 4 (branch rust-phase-8-mac): the Swift core is gone: SquireHID (IOKit transport, sessions, device lock),
  squire-probe (`squire --list` / `--debug` / `--repeat N` replace it), CoreSwitch, CoreChecks, CoreWriteCheck and
  SquireCore's protocol, routes, allowlist, capabilities, parsers, Bluetooth rule, low-battery rule, presets file
  and the devices.json copy. squire-py's JSON calls moved into squire-core `api` (squire-py re-exports them), so
  both bindings share them; new there: `demo_with` (the --demo settings from protocol.json),
  `Sessions::battery_from_reply`, `bluez::gatt_battery`; `options` gained `kb_profile` and kb_sleep's offset.
  squire-ffi gives settings, devices, options and the demo as JSON (squire-py's fields), and typed: `planned`,
  `packet`, the lighting check, gradient stops, presets, remembered lighting, the Bluetooth models and the 2A19
  rule, `check_firmware` (read + request + compare) with its status / notice / shown / due rules,
  `default_low_warning`. App/RustCore.swift is the app's one wrapper; BluetoothReader moved into App/ (CoreBluetooth
  stays Swift). SquireCore keeps the window's logic only and does not link Rust: it decodes the core's JSON
  (Models.swift); the lighting check, gradient stops and firmware rules come in as closures. `swift test` runs on
  tests/golden/ui.json (devices, options, demo), which a squire-core golden test keeps equal to what the core gives.
  One change: Show bytes lists a change the core refuses as "<title>: not sent (reason)" and then no save (before:
  left out silently). State files and UserDefaults keys unchanged. All 30 `--demo` screenshots (15 views, drawing
  and plain) identical to main's.
- Later, outside this plan: Windows CLI (capture/compare), local API (MQTT, OpenRGB SDK), option B if A was taken.

## Open decisions (owner)
1. Go / no go, and when: before or after stage 5 (a second model). Suggestion: a data-only second model on the
   current code if a tester shows up; otherwise do not wait for it, the Rust core takes it later.
2. ~~Mac transport~~ (decided 2026-12-08, spike B): the hidapi crate, shared mode; own IOKit as fallback.
3. ~~Linux UI~~ (decided 2026-12-15, owner): option A now (PyO3), option B (gtk4-rs + ksni) later.
4. ~~Shipping the CLI~~ (decided 2026-12-09, owner): Linux `/usr/bin/squire` is the Rust binary, replacing the
   Python wrapper; the packages keep `squire.py` (the tray and window import it for `__version__`) and become per
   architecture. Mac: `Squire.app/Contents/Helpers/squire`, signed with the app (not `Contents/MacOS/`, where
   `squire` and `Squire` are one name on a case-insensitive disk). The SwiftBar plugin and the from-source
   installers (`install.sh`, `linux/install.sh`) stay on Python until phase 7. The UIs need no change: the Linux
   tray and window run the Python core, the Mac app its Swift core; they share only the state files and the
   device lock with the CLI, both compatible.
5. ~~Versioning~~ (done in phase 0): the crates inherit `[workspace.package] version` in rust/Cargo.toml, which
   equals `__version__` and `MARKETING_VERSION` (test_version.py on every push, release.yml before a build;
   tools/bump-version.sh sets all of them). The CLI's `--version` will print `CARGO_PKG_VERSION`.

## Risks
- Re-confirming every write on hardware takes owner time; a mistake there is the only way to send a wrong byte.
- IOKit lifetime bugs (the use-after-free seen in Swift) can come back through FFI; spike B and the repeat test.
- uniffi and Xcode build integration (universal binary, code signing of the bundled CLI).
- Per-arch Linux packages: arm64 cannot be tested on the owner's hardware.
- Two cores and one Rust core in parallel until phase 8: keep the transition short, no new capability in the
  old cores after phase 2 unless it also goes into Rust.
