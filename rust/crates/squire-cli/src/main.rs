//! `squire`, the command line tool on the Rust core: battery levels (with `--notify`), the settings of both devices,
//! `--list` and `--debug`, the writes (`--set-...`, each read back, saved only with `--save`), the key presets and
//! the firmware check. The output equals `squire.py`'s.

mod output;
mod writes;

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use squire_core::battery::Battery;
use squire_core::bluez::parse_bluez_objects;
use squire_core::firmware;
use squire_core::registry::{Connection, Kind, Registry};
use squire_core::report;
use squire_core::session::{path_repr, Sessions};
use squire_core::text;
use squire_core::transport::Transport;
use squire_io::SystemTransport;

/// Squire: battery and settings of ASUS ROG peripherals (tested: Falchion RX Low Profile, Keris II Origin; see
/// --models).
///
/// Battery display and the settings only send get requests. Writes only on an explicit --set-... (+ --save), only
/// from the device's own allowlist, each read back before it is saved. It never touches firmware or switches
/// profiles.
#[derive(Parser, Debug)]
#[command(name = "squire", version = env!("SQUIRE_VERSION"))]
#[cfg_attr(
    all(feature = "gui", target_os = "linux"),
    command(
        after_help = "Top bar and window: squire --app (both), --tray (the top bar alone, as at login), \
                          --window (the settings window alone; --demo shows captured values and sends nothing)"
    )
)]
pub struct Args {
    /// JSON output
    #[arg(long, group = "output")]
    pub json: bool,
    /// SwiftBar/xbar menu bar output
    #[arg(long, group = "output")]
    pub swiftbar: bool,
    /// List ASUS HID collections; sends nothing
    #[arg(long, group = "output")]
    pub list: bool,
    /// Read the mouse settings (DPI, LEDs, sensor, power); read-only, add --json for JSON
    #[arg(long)]
    pub settings: bool,
    /// Read the keyboard settings (profile, layout, lighting effect), or a controller's with --device (power, lights,
    /// vibration); read-only, add --json
    #[arg(long)]
    pub keyboard_settings: bool,
    /// Print raw replies to stderr
    #[arg(long)]
    pub debug: bool,
    /// List the surface presets; sends nothing
    #[arg(long)]
    pub list_surfaces: bool,
    /// List the models Squire knows (id, kind, tested or untested); sends nothing
    #[arg(long, group = "output")]
    pub models: bool,
    /// Report how an untested model works: reads it (get requests only), adds this computer's write log and prints
    /// a link to a prefilled GitHub issue; Squire itself sends nothing to GitHub. ID: the model (see --models),
    /// else the untested model connected
    #[arg(long, value_name = "ID", num_args = 0..=1, default_missing_value = "")]
    pub report: Option<String>,
    /// The model a read or write is for, by id (see --models); needed only when two models of a kind are connected
    #[arg(long, value_name = "ID")]
    pub device: Option<String>,
    /// Send a desktop notification when a battery reaches the device's low-battery warning level
    #[arg(long)]
    pub notify: bool,
    /// compare the firmware versions with ASUS Gear Link (one web request: the cable pid only)
    #[arg(long)]
    pub check_firmware: bool,
    /// Diagnostics: read the batteries N times in one process (what the tray does every minute), to catch
    /// lifetime bugs in the HID backend that a single read never triggers
    #[arg(long, value_name = "N")]
    pub repeat: Option<u32>,

    /// WRITE: set one LED zone of the mouse (logo, wheel, side) or, with --device, of a controller (all, left,
    /// right, logo; also --speed, --direction); with --mode, --brightness, --color
    #[arg(long, value_name = "ZONE")]
    pub set_led: Option<String>,
    /// WRITE: auto power-off / sleep (1, 2, 3, 5, 10 min or never) and low-battery warning (10-50 %; a controller
    /// also never)
    #[arg(long, num_args = 2, value_names = ["OFF", "WARN"])]
    pub set_power: Option<Vec<String>>,
    /// WRITE: angle snapping on or off
    #[arg(long, value_parser = ["on", "off"])]
    pub set_angle_snapping: Option<String>,
    /// WRITE: angle tuning in degrees, -20..20 in steps of 5
    #[arg(long, value_name = "DEG", allow_negative_numbers = true)]
    pub set_angle_tuning: Option<i64>,
    /// WRITE: DPI of one stage (1-4), X and Y alike, in the model's range and step (Keris II Origin: 100-42000 in
    /// steps of 50); --color also sets the stage colour (models with stage colours)
    #[arg(long, num_args = 2, value_names = ["STAGE", "DPI"])]
    pub set_dpi: Option<Vec<i64>>,
    /// WRITE: the active DPI stage (1-4)
    #[arg(long, value_name = "N")]
    pub set_dpi_stage: Option<i64>,
    /// WRITE: stages on the DPI button (1-4)
    #[arg(long, value_name = "N")]
    pub set_dpi_count: Option<i64>,
    /// WRITE: polling rate, 125, 250, 500 or 1000 Hz
    #[arg(long, value_name = "HZ")]
    pub set_polling: Option<i64>,
    /// WRITE: surface (mouse pad) preset by hex id (see --list-surfaces) or 'none'; keeps the lift-off
    #[arg(long, value_name = "ID")]
    pub set_surface: Option<String>,
    /// WRITE: lift-off distance (low, high), keeps the surface setting
    #[arg(long)]
    pub set_liftoff: Option<String>,
    /// WRITE: keyboard lighting effect, with --brightness, --color, --speed and the effect's options
    #[arg(long, value_name = "EFFECT")]
    pub set_kb_light: Option<String>,
    /// keyboard rainbow / ripple colours: a preset name or 2-7 stops like 14:ff0000,100:0000ff
    #[arg(long, value_name = "NAME|POS:RRGGBB,...")]
    pub gradient: Option<String>,
    /// keyboard rainbow direction, quicksand down / up; a controller's rainbow / comet clockwise or
    /// counter-clockwise
    #[arg(long)]
    pub direction: Option<String>,
    /// keyboard rainbow / ripple thickness
    #[arg(long)]
    pub thickness: Option<String>,
    /// keyboard starry night / current / raindrop: single, double, random; quicksand: scale, random
    #[arg(long)]
    pub color_mode: Option<String>,
    /// #rrggbb: second keyboard colour (double / random)
    #[arg(long)]
    pub color2: Option<String>,
    /// #rrggbb or none: keyboard background (starry night, current, raindrop)
    #[arg(long)]
    pub background: Option<String>,
    /// keyboard effect speed; a controller's light speed (fast, normal, slow)
    #[arg(long, value_parser = ["fast", "normal", "slow", "none"])]
    pub speed: Option<String>,
    /// WRITE (test): per-key colours, hex key id = column * 8 + row (Esc 01, Q 0a) or all; @NAME = a key preset
    #[arg(long, value_name = "KEY=RRGGBB,...")]
    pub set_kb_keys: Option<String>,
    /// store --set-kb-keys' colours as a key preset in Squire (sends nothing)
    #[arg(long, value_name = "NAME")]
    pub save_kb_preset: Option<String>,
    /// delete a key preset (sends nothing)
    #[arg(long, value_name = "NAME")]
    pub delete_kb_preset: Option<String>,
    /// list the key presets; sends nothing
    #[arg(long)]
    pub kb_presets: bool,
    /// WRITE: keyboard sleep after 1, 2, 3, 5, 10 min or never
    #[arg(long, value_name = "MIN")]
    pub set_kb_sleep: Option<String>,
    /// WRITE: keyboard low-battery warning in % (10-50) or never
    #[arg(long, value_name = "PCT")]
    pub set_kb_warning: Option<String>,
    /// WRITE: a controller's vibration strength in %, per motor (bottom-left, bottom-right, top-left, top-right;
    /// all: every motor), e.g. bottom-left=50 or all=80
    #[arg(long, value_name = "MOTOR=PCT,...")]
    pub set_vibration: Option<String>,
    /// LED mode (a controller's light effect) for --set-led
    #[arg(long, default_value = "static")]
    pub mode: String,
    /// brightness in % (--set-led, --set-kb-light)
    #[arg(long, default_value_t = 100, allow_negative_numbers = true)]
    pub brightness: i64,
    /// #rrggbb: LED colour (default #ffffff), or the DPI stage colour (default: keep)
    #[arg(long)]
    pub color: Option<String>,
    /// print the bytes a write would send, send nothing
    #[arg(long)]
    pub dry_run: bool,
    /// after a write, store it in the device (mouse 50 03, keyboard 50 55)
    #[arg(long)]
    pub save: bool,
    /// allow writes devices.json marks untested: nobody has checked them on this model with Squire (at your own risk)
    #[arg(long)]
    pub untested: bool,
}

/// The Bluetooth levels the OS holds: BlueZ's on Linux, Windows' own on Windows; none on macOS (the Mac app reads
/// them through CoreBluetooth).
fn read_bluetooth(registry: &Registry, log: &dyn Fn(&str)) -> Vec<Battery> {
    let results = if cfg!(target_os = "linux") {
        parse_bluez_objects(&squire_io::bluez::bluez_objects(log), registry)
    } else if cfg!(windows) {
        squire_io::windows_bt::batteries(&squire_io::windows_bt::connected(registry.vendor_id(), log), registry)
    } else {
        return Vec::new();
    };
    for b in &results {
        log(&format!(
            "[{}] bluetooth: {} -> {} ({})",
            b.device,
            b.raw,
            text::opt(b.percent),
            b.status
        ));
    }
    results
}

fn list_devices(registry: &Registry, transport: &dyn SystemTransport, log: &dyn Fn(&str)) {
    for info in transport.list(registry.vendor_id()) {
        let usage = match &info.collections {
            Some(pages) => {
                let pages: Vec<String> = pages.iter().map(|(p, u)| format!("{p:04x}:{u:04x}")).collect();
                format!(" collections={}", pages.join(","))
            }
            None => format!(" usage_page={:04x} usage={:04x}", info.usage_page, info.usage),
        };
        println!(
            "pid={:04x} iface={}{usage} name={} path={}",
            info.product_id,
            info.interface,
            text::quote(&info.name),
            path_repr(&info.path)
        );
    }
    // Bluetooth (what BlueZ / Windows already holds; sends nothing to the device)
    for b in read_bluetooth(registry, log) {
        let pid = registry
            .by_id(&b.device)
            .and_then(|d| d.route(Connection::Bluetooth))
            .map_or(0, |r| r.pid);
        let level = b.percent.map_or_else(|| b.status.clone(), |p| format!("{p}%"));
        let object = b.raw.split_whitespace().next().unwrap_or("");
        println!(
            "pid={pid:04x} bluetooth battery={level} name={} ({object})",
            text::quote(&b.name)
        );
    }
    // Linux DMI: identity only, nothing is sent
    if cfg!(target_os = "linux") {
        if let Some(board) = squire_io::board::read_board(std::path::Path::new(squire_io::board::DMI_DIR)) {
            println!(
                "board: {}  BIOS {}  vendor={}  [display only, not configurable]",
                board.model,
                board.bios(),
                text::quote(&board.vendor)
            );
        }
    }
}

/// `--notify`: a desktop notification once per device when its battery reaches the device's warning level; who was
/// told is kept in notified.json (asleep devices keep their state).
/// `--check-firmware`: the installed versions (settings reads, read-only) against ASUS Gear Link, one request.
/// The result goes into firmware.json like the daily check's, so the tray and the window show it too.
fn check_firmware(sessions: &Sessions, transport: &dyn SystemTransport, as_json: bool) -> u8 {
    let registry = sessions.registry();
    let result = squire_io::firmware::run(
        sessions,
        transport,
        squire_io::firmware::now(),
        &squire_io::net::fetch_gearlink,
    );
    let checks = match result {
        Ok((checks, _)) => checks,
        Err(error) => {
            eprintln!("firmware check failed: {error}");
            return 1;
        }
    };
    if as_json {
        println!("{}", output::json(&checks, true));
        return 0;
    }
    for c in &checks {
        let state = if c.update {
            "update available"
        } else if !c.note.is_empty() {
            &c.note
        } else {
            "up to date"
        };
        println!(
            "{:<22} installed {:<9} published {:<9} {state}",
            c.name,
            firmware::shown(c.installed.as_deref(), "?"),
            firmware::shown(c.published.as_deref(), "-")
        );
    }
    for d in registry.devices() {
        if !checks.iter().any(|c| c.device == d.id()) {
            println!("{:<22} no published source known", d.name());
        }
    }
    0
}

fn run(args: &Args) -> Result<u8, String> {
    let registry = Registry::bundled().map_err(|e| format!("devices.json: {e:?}"))?;
    let debug = args.debug;
    let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |line: &str| {
        if debug {
            eprintln!("{line}");
        }
    });
    let sessions = Sessions::new(Registry::bundled().map_err(|e| format!("devices.json: {e:?}"))?)
        .map_err(|e| e.to_string())?
        .with_log(log.clone())
        .with_write_note(squire_io::state::write_note());
    if args.untested {
        // this call only; the windows keep their own choice
        for d in registry.devices().iter().filter(|d| d.has_untested()) {
            sessions.accept_untested(d.id());
        }
    }
    if args.models {
        print!("{}", output::models(&registry));
        return Ok(0);
    }
    let connected = || -> Result<Vec<String>, String> {
        let transport = squire_io::system()?;
        let found = sessions.read_batteries(transport.as_ref()).map_err(|e| e.to_string())?;
        Ok(found.into_iter().map(|b| b.device).collect())
    };
    let device_of = |kind: Kind| model_of(&sessions, args.device.as_deref(), kind, &|_| true, &connected);
    if let Some(id) = &args.report {
        let chosen = Some(id.as_str()).filter(|id| !id.is_empty()).or(args.device.as_deref());
        let device = report_model(&sessions, chosen, &connected)?;
        let transport = squire_io::system()?;
        let settings = sessions
            .read_settings(transport.as_ref(), &device)
            .map_err(|e| e.to_string())?;
        let log = squire_io::state::read_state_file(squire_io::state::DEVICE_REPORT);
        let facts = report::Facts {
            version: env!("SQUIRE_VERSION"),
            os: std::env::consts::OS,
            settings: Some(&settings),
            log: log.as_deref(),
        };
        let model = registry.by_id(&device).ok_or("unknown model")?;
        print!("{}", report::text(model, &facts));
        println!("\n{}", report::features(model, &facts));
        println!(
            "\nTo send this report, open the link below: it fills in a GitHub issue that you check, correct and \
             submit yourself (Squire sends nothing):\n{}",
            report::issue_url(model, &facts)
        );
        return Ok(0);
    }

    let has_keys = |id: &str| {
        sessions
            .allowlist()
            .capabilities(id)
            .is_some_and(|c| c.per_key().is_some())
    };
    let keyboard = || model_of(&sessions, args.device.as_deref(), Kind::Keyboard, &has_keys, &connected);
    if let Some(code) = writes::presets(args, &sessions, &keyboard)? {
        return Ok(code);
    }
    if args.list_surfaces {
        let has_surface = |id: &str| {
            sessions
                .allowlist()
                .capabilities(id)
                .is_some_and(|c| c.surface().is_some())
        };
        let mouse = model_of(&sessions, args.device.as_deref(), Kind::Mouse, &has_surface, &connected)?;
        if let Some(surface) = sessions.allowlist().capabilities(&mouse).and_then(|c| c.surface()) {
            let none = surface.no_surface();
            let mut ids: Vec<u8> = surface.surfaces().iter().map(|s| s.0).collect();
            ids.push(none);
            let name = |id: u8| surface.surface_name(Some(i64::from(id))).unwrap_or_default();
            ids.sort_by_key(|id| (*id == none, name(*id)));
            for id in ids {
                let shown = if id == none {
                    "none".to_owned()
                } else {
                    format!("{id:02x}")
                };
                println!("  {shown}  {}", name(id));
            }
        }
        return Ok(0);
    }
    if let Some(code) = writes::run(args, &sessions, &device_of)? {
        return Ok(code);
    }
    let transport = squire_io::system()?;
    if args.list {
        list_devices(&registry, transport.as_ref(), log.as_ref());
        return Ok(0);
    }
    if args.check_firmware {
        return Ok(check_firmware(&sessions, transport.as_ref(), args.json));
    }
    let bluetooth = || read_bluetooth(&registry, log.as_ref());
    reads(
        args,
        &sessions,
        transport.as_ref(),
        &bluetooth,
        &mut std::io::stdout().lock(),
    )
}

/// The model of `kind` a call is for: `--device ID`; else the only model of that kind that `has` what the call
/// needs; else, of several, the one connected (`connected` = the models a battery read finds).
fn model_of(
    sessions: &Sessions,
    chosen: Option<&str>,
    kind: Kind,
    has: &dyn Fn(&str) -> bool,
    connected: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<String, String> {
    let registry = sessions.registry();
    if let Some(id) = chosen {
        let device = registry
            .by_id(id)
            .ok_or_else(|| format!("no model '{id}' (see --models)"))?;
        if device.kind() != kind {
            return Err(format!(
                "'{id}' is a {}, this needs a {}",
                device.kind().as_str(),
                kind.as_str()
            ));
        }
        return Ok(id.to_owned());
    }
    let models: Vec<&str> = registry
        .devices()
        .iter()
        .filter(|d| d.kind() == kind && has(d.id()))
        .map(|d| d.id())
        .collect();
    match models.as_slice() {
        [] => return Err(format!("no {} model can do this", kind.as_str())),
        [one] => return Ok((*one).to_owned()),
        _ => {}
    }
    let found: Vec<String> = connected()?
        .into_iter()
        .filter(|id| models.contains(&id.as_str()))
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!(
            "no {} found (--device ID picks one, see --models)",
            kind.as_str()
        )),
        _ => Err(format!(
            "found {} {} models: {}; pick one with --device ID",
            found.len(),
            kind.as_str(),
            found.join(", ")
        )),
    }
}

/// The model `--report` is for: the one named, else the one connected model that has untested commands.
fn report_model(
    sessions: &Sessions,
    chosen: Option<&str>,
    connected: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<String, String> {
    let registry = sessions.registry();
    if let Some(id) = chosen {
        return registry
            .by_id(id)
            .map(|d| d.id().to_owned())
            .ok_or_else(|| format!("no model '{id}' (see --models)"));
    }
    let untested = |id: &str| registry.by_id(id).is_some_and(|d| d.has_untested());
    let found: Vec<String> = connected()?.into_iter().filter(|id| untested(id)).collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err("no untested model found; --report ID reports a model by id (see --models)".into()),
        _ => Err(format!("found {}; pick one with --report ID", found.join(", "))),
    }
}

/// The reads (`--settings`, `--keyboard-settings`, the batteries with `--json`, `--swiftbar`, `--repeat`,
/// `--notify`) on `transport`, printed to `out`. tests/golden/cli.json holds what they print against a fake Omni.
fn reads(
    args: &Args,
    sessions: &Sessions,
    transport: &dyn Transport,
    bluetooth: &dyn Fn() -> Vec<Battery>,
    out: &mut dyn Write,
) -> Result<u8, String> {
    let print = |out: &mut dyn Write, text: &str| writeln!(out, "{text}").map_err(|e| e.to_string());
    for (wanted, kind) in [(args.keyboard_settings, Kind::Keyboard), (args.settings, Kind::Mouse)] {
        if !wanted {
            continue;
        }
        let connected = || -> Result<Vec<String>, String> {
            let found = sessions.read_batteries(transport).map_err(|e| e.to_string())?;
            Ok(found.into_iter().map(|b| b.device).collect())
        };
        // a controller's settings have the keyboard's shape: --keyboard-settings with --device names one
        let kind = match args.device.as_deref().and_then(|id| sessions.registry().by_id(id)) {
            Some(d) if kind == Kind::Keyboard && d.kind() == Kind::Gamepad => Kind::Gamepad,
            _ => kind,
        };
        let device = model_of(sessions, args.device.as_deref(), kind, &|_| true, &connected)?;
        let settings = sessions.read_settings(transport, &device).map_err(|e| e.to_string())?;
        let caps = sessions.allowlist().capabilities(&device).ok_or("no capabilities")?;
        let text = match (&settings.mouse(), &settings.keyboard()) {
            (Some(m), _) if args.json => output::json(m, false),
            (_, Some(k)) if args.json => output::json(k, false),
            (Some(m), _) => output::mouse_settings(m, caps),
            (_, Some(k)) => output::keyboard_settings(k, caps),
            _ => unreachable!("settings are a mouse's or a keyboard's"),
        };
        print(out, &text)?;
        let untested = sessions.untested_capabilities(&device);
        if !args.json && !untested.is_empty() {
            print(
                out,
                &format!("  Untested:     {} (writes need --untested)", untested.join(", ")),
            )?;
        }
        return Ok(0);
    }
    if let Some(rounds) = args.repeat {
        for round in 1..=rounds.max(1) {
            let results = sessions
                .read_all(transport, Some(bluetooth))
                .map_err(|e| e.to_string())?;
            let levels: Vec<String> = results
                .iter()
                .map(|b| format!("{} {} ({})", b.device, output::label(b, false), b.status))
                .collect();
            print(out, &format!("{round}/{rounds}: {}", levels.join(", ")))?;
        }
        return Ok(0);
    }
    let results = sessions
        .read_all(transport, Some(bluetooth))
        .map_err(|e| e.to_string())?;
    if args.notify {
        squire_io::notify::notify_low_battery(&results);
    }
    let text = if args.json {
        output::json(&results, false)
    } else if args.swiftbar {
        output::swiftbar(&results)
    } else {
        output::battery_lines(&results)
    };
    print(out, &text)?;
    Ok(0)
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.iter().any(|a| GUI_FLAGS.contains(&a.as_str())) {
        return gui(raw);
    }
    let args = Args::parse();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("squire: {error}");
            ExitCode::from(1)
        }
    }
}

/// The flags that start the tray or the settings window (Linux packages) instead of the command line tool.
const GUI_FLAGS: [&str; 3] = ["--app", "--tray", "--window"];

/// The tray and / or the window (squire-gtk), until they quit.
#[cfg(all(feature = "gui", target_os = "linux"))]
fn gui(args: Vec<String>) -> ExitCode {
    debug_assert!(squire_gtk::is_gui(&args));
    squire_gtk::run(args)
}

#[cfg(not(all(feature = "gui", target_os = "linux")))]
fn gui(_args: Vec<String>) -> ExitCode {
    eprintln!("squire: this build has no tray or window (they come with the Linux packages)");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};
    use serde_json::Value;
    use squire_core::registry::Registry;
    use squire_core::session::Sessions;
    use squire_core::testing::FakeOmni;

    #[test]
    fn arguments_are_consistent() {
        super::Args::command().debug_assert();
    }

    /// The reads print what tests/golden/cli.json holds: a fake Omni with both devices on it (protocol.json
    /// captures), no Bluetooth. The file was written from squire.py; since phase 8 it is this CLI's reference.
    #[test]
    fn reads_print_the_golden_output() {
        let golden: Value =
            serde_json::from_str(include_str!("../../../../tests/golden/cli.json")).expect("cli.json parses");
        let runs = golden["runs"].as_array().expect("runs");
        assert!(runs.len() >= 7, "a run went missing");
        for run in runs {
            let argv: Vec<&str> = run["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let args = super::Args::try_parse_from(std::iter::once("squire").chain(argv.iter().copied())).unwrap();
            let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
            let omni = FakeOmni::with(&[("keyboard", "keyboard_settings"), ("mouse", "mouse_settings")]);
            let mut out = Vec::new();
            let code = super::reads(&args, &sessions, &omni, &Vec::new, &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert_eq!(i64::from(code), run["exit"].as_i64().unwrap(), "{argv:?}");
            if let Some(json) = run.get("json") {
                let printed: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(&printed, json, "{argv:?}");
            } else {
                let lines: Vec<Value> = text.lines().map(|l| Value::String(l.to_owned())).collect();
                assert_eq!(&Value::Array(lines), &run["stdout"], "{argv:?}");
            }
        }
    }

    /// `--keyboard-settings --device` takes a controller (its settings have the keyboard's shape): read, not
    /// refused as the wrong kind (#101); without one connected it says so.
    #[test]
    fn keyboard_settings_read_a_controller() {
        let args = super::Args::try_parse_from(["squire", "--device", "raikiri-ii", "--keyboard-settings"]).unwrap();
        let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
        let omni = FakeOmni::with(&[("keyboard", "keyboard_settings"), ("mouse", "mouse_settings")]);
        let mut out = Vec::new();
        let result = super::reads(&args, &sessions, &omni, &Vec::new, &mut out);
        let text = String::from_utf8(out).unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert!(text.starts_with("ROG Raikiri II Xbox Wireless"), "{text}");
        let args = super::Args::try_parse_from(["squire", "--device", "raikiri-ii", "--settings"]).unwrap();
        let error = super::reads(&args, &sessions, &omni, &Vec::new, &mut Vec::new()).unwrap_err();
        assert!(error.contains("is a gamepad"), "{error}");
    }

    /// The model of a call: `--device` (of the right kind), else the only model of the kind that can do it, else
    /// the one of several that is connected; none or two connected is an error naming --device.
    #[test]
    fn the_model_of_a_call() {
        use squire_core::registry::Kind;
        let sessions = Sessions::new(Registry::bundled().unwrap()).unwrap();
        let connected = |ids: &'static [&'static str]| move || Ok(ids.iter().map(|s| s.to_string()).collect());
        let any = |_: &str| true;
        let pick = |chosen, kind, ids: &'static [&'static str]| {
            super::model_of(&sessions, chosen, kind, &any, &connected(ids))
        };
        assert_eq!(pick(Some("keris-ii-ace"), Kind::Mouse, &[]).unwrap(), "keris-ii-ace");
        assert!(pick(Some("keris-ii-ace"), Kind::Keyboard, &[])
            .unwrap_err()
            .contains("is a mouse"));
        assert!(pick(Some("nope"), Kind::Mouse, &[]).unwrap_err().contains("--models"));
        let ids = &["falchion-rx-lp", "keris-ii-origin"];
        assert_eq!(pick(None, Kind::Mouse, ids).unwrap(), "keris-ii-origin");
        assert_eq!(pick(None, Kind::Keyboard, ids).unwrap(), "falchion-rx-lp");
        assert!(pick(None, Kind::Mouse, &[]).unwrap_err().contains("--device"));
        let two = &["keris-ii-origin", "harpe-ace-mini"];
        assert!(pick(None, Kind::Mouse, two)
            .unwrap_err()
            .contains("found 2 mouse models"));
        // only one keyboard has per-key colours: no read needed
        let keys = |id: &str| {
            sessions
                .allowlist()
                .capabilities(id)
                .is_some_and(|c| c.per_key().is_some())
        };
        let unreachable = || -> Result<Vec<String>, String> { panic!("no read for one candidate") };
        assert_eq!(
            super::model_of(&sessions, None, Kind::Keyboard, &keys, &unreachable).unwrap(),
            "falchion-rx-lp"
        );
    }
}
