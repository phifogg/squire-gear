//! The Rust core as the tray and window see it: one `Sessions` per process, the reads (or `--demo`'s captures from
//! protocol.json), Apply's verified write and Show bytes' framing. Everything here may block on a device: call it
//! from a worker (GTK: `gio::spawn_blocking`), never on the UI thread.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use squire_core::api;
use squire_core::battery::Battery;
use squire_core::bluez::parse_bluez_objects;
use squire_core::capabilities::kb_lighting::{LightingOptions, LightingValue};
use squire_core::edit::{Edit, LightingEdit};
use squire_core::presets::KeyPreset;
use squire_core::registry::Registry;
use squire_core::session::{Sessions, WriteResult};
use squire_core::settings::Settings;
use squire_io::board::Board;

/// protocol.json, built in: `--demo` shows its captures and sends nothing.
const PROTOCOL: &str = include_str!("../../../../protocol.json");

/// Log the sessions' lines to stderr (`--debug`).
pub static DEBUG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The sessions over the device models built into the core, made once per process.
pub fn sessions() -> &'static Sessions {
    static SESSIONS: OnceLock<Sessions> = OnceLock::new();
    SESSIONS.get_or_init(|| {
        let registry = Registry::bundled().expect("the built-in devices.json is checked by the core's tests");
        let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(|line: &str| {
            if DEBUG.load(std::sync::atomic::Ordering::Relaxed) {
                eprintln!("{line}");
            }
        });
        let sessions = Sessions::new(registry)
            .expect("the built-in models are valid")
            .with_log(log)
            .with_write_note(squire_io::state::write_note());
        // the models whose untested writes the user accepted in an earlier run
        squire_io::state::load_accepted(&sessions);
        sessions
    })
}

/// The user accepted untested writes for `device` (the window's dialog): now and in later runs.
pub fn accept_untested(device: &str) -> Result<(), String> {
    squire_io::state::remember_accepted(sessions(), device).map_err(|e| e.to_string())
}

/// The device report of model `device` ("Report…"): the text the user reviews (report and feature lines) and the
/// link to the prefilled GitHub issue. `settings` = the window's last read; `version` = the app's.
pub fn report(device: &str, settings: Option<&Settings>, version: &str) -> Option<(String, String)> {
    use squire_core::report;
    let model = sessions().registry().by_id(device)?;
    let log = squire_io::state::read_state_file(squire_io::state::DEVICE_REPORT);
    let facts = report::Facts {
        version,
        os: std::env::consts::OS,
        settings,
        log: log.as_deref(),
    };
    let text = format!("{}\n{}\n", report::text(model, &facts), report::features(model, &facts));
    Some((text, report::issue_url(model, &facts)))
}

/// One model of devices.json, as the window lists it.
#[derive(Debug, Clone)]
pub struct Model {
    /// devices.json id (`keris-ii-origin`): keys every page, battery and setting.
    pub id: String,
    /// Product name.
    pub name: String,
    /// `mouse` or `keyboard`: icon and wording only.
    pub kind: String,
    /// Squire knows where ASUS publishes this model's firmware (devices.json `firmware_updates`).
    pub firmware_source: bool,
    /// The capabilities whose writes nobody checked on this model with Squire (devices.json "untested"); empty for
    /// a tested model.
    pub untested: Vec<String>,
    /// Where the untested commands come from (devices.json `source`, "g-helper"), if any are.
    pub source: Option<String>,
}

impl Model {
    /// Whether any of the model's commands is untested (reads included).
    pub fn is_untested(&self) -> bool {
        self.source.is_some() || !self.untested.is_empty()
    }
}

/// Every model, in devices.json's order.
pub fn models() -> Vec<Model> {
    sessions()
        .registry()
        .devices()
        .iter()
        .map(|d| Model {
            id: d.id().into(),
            name: d.name().into(),
            kind: d.kind().as_str().into(),
            firmware_source: d.firmware_updates().is_some(),
            untested: sessions()
                .untested_capabilities(d.id())
                .into_iter()
                .map(str::to_owned)
                .collect(),
            source: d
                .commands()
                .iter()
                .find(|c| c.is_untested())
                .map(|c| c.source().unwrap_or("another tool").to_owned()),
        })
        .collect()
}

/// What one read gives the window: the batteries found and each model's settings (`None`: not read).
#[derive(Debug, Clone, Default)]
pub struct Reading {
    /// Battery per model id (only the devices found).
    pub batteries: HashMap<String, Battery>,
    /// Settings per model id; the status inside says whether the read worked.
    pub settings: HashMap<String, Settings>,
    /// The ASUS motherboard from DMI (display only); `None` for another vendor or without DMI.
    pub board: Option<Board>,
}

impl Reading {
    /// The devices this read found (incl. asleep, no access, Bluetooth only), in `models`' order.
    pub fn listed(&self, models: &[Model]) -> Vec<Model> {
        models
            .iter()
            .filter(|m| {
                self.batteries.contains_key(&m.id)
                    || self.settings.get(&m.id).is_some_and(|s| status_of(s) != "not-found")
            })
            .cloned()
            .collect()
    }
}

/// A settings read's status.
pub fn status_of(s: &Settings) -> &str {
    match s {
        Settings::Mouse(m) => &m.status,
        Settings::Keyboard(k) => &k.status,
    }
}

/// The batteries alone (the tray's poll): HID first, the OS's Bluetooth level for a device without a HID value.
pub fn read_batteries(demo: bool) -> Vec<Battery> {
    if demo {
        return read_demo().batteries.into_values().collect();
    }
    let sessions = sessions();
    let transport = match squire_io::system() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("squire: {e}");
            return Vec::new();
        }
    };
    let bluetooth = || read_bluetooth(sessions.registry());
    sessions
        .read_all(transport.as_ref(), Some(&bluetooth))
        .unwrap_or_else(|e| {
            eprintln!("squire: battery read failed: {}", e.0);
            Vec::new()
        })
}

/// The Bluetooth levels the OS already holds: Windows' own on Windows, else BlueZ's. Sends nothing.
fn read_bluetooth(registry: &Registry) -> Vec<Battery> {
    if cfg!(windows) {
        let connected = squire_io::windows_bt::connected(registry.vendor_id(), &|_: &str| {});
        squire_io::windows_bt::batteries(&connected, registry)
    } else {
        parse_bluez_objects(&squire_io::bluez::bluez_objects(&|_: &str| {}), registry)
    }
}

/// Batteries and every model's settings: the devices, or with `demo` protocol.json's captures.
pub fn read(demo: bool) -> Reading {
    if demo {
        return read_demo();
    }
    let sessions = sessions();
    let mut reading = Reading {
        batteries: read_batteries(false)
            .into_iter()
            .map(|b| (b.device.clone(), b))
            .collect(),
        board: squire_io::board::read_board(std::path::Path::new(squire_io::board::DMI_DIR)),
        ..Default::default()
    };
    let Ok(transport) = squire_io::system() else {
        return reading;
    };
    for model in models() {
        match sessions.read_settings(transport.as_ref(), &model.id) {
            Ok(s) => {
                reading.settings.insert(model.id, s);
            }
            Err(e) => eprintln!("squire: {} read failed: {}", model.name, e.0),
        }
    }
    reading
}

/// protocol.json's captures, parsed the way a read parses them (squire_core::api::demo_with).
fn read_demo() -> Reading {
    let sessions = sessions();
    let protocol: serde_json::Value = serde_json::from_str(PROTOCOL).expect("protocol.json is valid JSON");
    let demo: serde_json::Value =
        serde_json::from_str(&api::demo_with(sessions, &protocol).expect("the demo parses")).expect("JSON");
    let mut reading = Reading {
        board: Some(crate::pages::board::demo_board()),
        ..Default::default()
    };
    for b in demo["batteries"].as_array().into_iter().flatten() {
        let mut b: Battery = serde_json::from_value(b.clone()).expect("a battery");
        b.low_warning = Some(20);
        // the same levels as the Python window's --demo (its screenshots are the reference)
        b.percent = Some(if b.kind == "mouse" { 80 } else { 78 });
        reading.batteries.insert(b.device.clone(), b);
    }
    for model in models() {
        let value = demo["settings"][&model.id].clone();
        let settings = match model.kind.as_str() {
            "mouse" => serde_json::from_value(value).map(Settings::Mouse),
            _ => serde_json::from_value(value).map(Settings::Keyboard),
        };
        if let Ok(s) = settings {
            reading.settings.insert(model.id, s);
        }
    }
    reading
}

/// The packets `edit` sends to `device` when it holds `settings` (hex, each framed for the route it was read on,
/// through the allowlist gate): Show bytes. `Err` = the core refuses the edit there.
pub fn planned(
    device: &str,
    edit: &Edit,
    settings: &impl serde::Serialize,
    connection: &str,
) -> Result<Vec<String>, String> {
    let sessions = sessions();
    let edit_json = serde_json::to_string(edit).map_err(|e| e.to_string())?;
    let settings_json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    let commands = api::planned_with(sessions, device, &edit_json, Some(&settings_json))
        .map_err(error_text)?
        .unwrap_or_default();
    commands.iter().map(|c| frame(device, connection, c)).collect()
}

/// The save command of `device`, framed (Show bytes' last line).
pub fn save_line(device: &str, connection: &str) -> Option<String> {
    let caps = sessions().allowlist().capabilities(device)?;
    let save = caps.save_command()?;
    frame(device, connection, &squire_core::hex::format(save)).ok()
}

/// One command (hex) as it goes out: report ID and the command, the zero padding cut to "…".
fn frame(device: &str, connection: &str, command: &str) -> Result<String, String> {
    let packet = api::packet_with(sessions(), device, connection, command).map_err(error_text)?;
    let packet = squire_core::hex::parse(&packet).ok_or("the core framed no hex")?;
    let length = squire_core::hex::parse(command).map_or(0, |c| c.len()) + 1; // report ID + the command
    Ok(format!(
        "{} …",
        squire_core::hex::format(&packet[..length.min(packet.len())])
    ))
}

fn error_text(e: api::Error) -> String {
    match e {
        api::Error::Refused(m) | api::Error::Failed(m) => m,
    }
}

/// Apply's write of one edit: written, read back, saved only with `save` and a match.
pub fn write(device: &str, edit: &Edit, save: bool) -> WriteResult {
    let sessions = sessions();
    let fail = |message: String| WriteResult {
        status: "error".into(),
        sent: Vec::new(),
        before: None,
        after: None,
        saved: false,
        message,
        after_settings: None,
        feature: None,
    };
    let Some(caps) = sessions.allowlist().capabilities(device) else {
        return fail(format!("unknown device {device}"));
    };
    let change = match edit.change(caps) {
        Ok(c) => c,
        Err(e) => return fail(e.0),
    };
    let transport = match squire_io::system() {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    let mut result = sessions
        .write_verified(transport.as_ref(), &change, device, save, false)
        .unwrap_or_else(|e| fail(e.0));
    match edit {
        Edit::KbLighting { light } => lighting_written(device, light, &mut result),
        Edit::KbKeys { .. } if result.status == "ok" => {
            let effect = result
                .after
                .as_ref()
                .and_then(|a| a["light_mode"].as_str().map(str::to_owned));
            result.message = format!(
                "sent; effect now reads {}; key colours cannot be read back; lost at off/on",
                effect.as_deref().unwrap_or("–")
            );
        }
        _ => {}
    }
    result
}

/// After a keyboard lighting write: once saved, remember it for the profile read back (the keyboard cannot report
/// its colour or brightness), and say that only the effect was read back.
fn lighting_written(device: &str, light: &LightingEdit, result: &mut WriteResult) {
    let profile = result.after.as_ref().and_then(|a| a["profile"].as_i64());
    if let (true, Some(profile), Some(value)) = (
        result.status == "ok" && result.saved,
        profile,
        lighting_value(device, light),
    ) {
        use squire_io::state::{read_state_file, write_state_file, KEYBOARD_LIGHTING};
        let text =
            squire_core::lighting_memory::remember(read_state_file(KEYBOARD_LIGHTING).as_deref(), profile, &value);
        let _ = write_state_file(KEYBOARD_LIGHTING, &text);
    }
    if result.status == "ok" && result.message.is_empty() {
        result.message = "effect read back; colour and brightness cannot be read from the keyboard".into();
    }
}

/// A lighting edit as the keyboard gets it (checked and normalised), `None` if the core refuses it.
pub fn lighting_value(device: &str, light: &LightingEdit) -> Option<LightingValue> {
    let lighting = api::lighting_of(sessions(), device).ok()?;
    lighting
        .value(&light.effect, light.brightness, &lighting_options(light))
        .ok()
}

/// The options of a lighting edit.
pub fn lighting_options(light: &LightingEdit) -> LightingOptions {
    LightingOptions {
        color: light.color.clone(),
        speed: light.speed.clone(),
        gradient: light.gradient.clone(),
        direction: light.direction.clone(),
        thickness: light.thickness.clone(),
        mode: light.mode.clone(),
        color2: light.color2.clone(),
        background: light.background.clone(),
    }
}

/// The lighting Squire last saved to `profile` of keyboard `device`, if it still runs `effect`.
pub fn remembered_lighting(device: &str, profile: Option<i64>, effect: Option<&str>) -> Option<LightingValue> {
    let lighting = api::lighting_of(sessions(), device).ok()?;
    let file = squire_io::state::read_state_file(squire_io::state::KEYBOARD_LIGHTING);
    squire_core::lighting_memory::remembered(file.as_deref(), profile, effect, lighting)
}

/// The key presets of keyboard `device` for its layout: the saved ones, then the built-in ones, and the built-in
/// names.
pub fn key_presets(device: &str, iso: Option<bool>) -> (Vec<(String, KeyPreset)>, Vec<String>) {
    let Ok(per_key) = api::per_key_of(sessions(), device) else {
        return (Vec::new(), Vec::new());
    };
    let builtin = squire_core::presets::builtin_key_presets(per_key, iso);
    let names: Vec<String> = builtin.iter().map(|(n, _)| n.clone()).collect();
    let file = squire_io::state::read_state_file(squire_io::state::KEY_PRESETS);
    let mut all: Vec<(String, KeyPreset)> = squire_core::presets::key_presets(file.as_deref(), per_key)
        .into_iter()
        .filter(|(name, _)| !names.contains(name))
        .collect();
    all.extend(builtin);
    (all, names)
}

/// Save `keys` as preset `name` (a built-in or empty name is refused).
pub fn save_key_preset(device: &str, name: &str, keys: &KeyPreset) -> Result<(), String> {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let per_key = api::per_key_of(sessions(), device).map_err(error_text)?;
    let text = squire_core::presets::save_key_preset(read_state_file(KEY_PRESETS).as_deref(), name, keys, per_key)
        .map_err(|e| e.0)?;
    write_state_file(KEY_PRESETS, &text).map_err(|e| e.to_string())
}

/// Delete preset `name`.
pub fn delete_key_preset(device: &str, name: &str) {
    use squire_io::state::{read_state_file, write_state_file, KEY_PRESETS};
    let Ok(per_key) = api::per_key_of(sessions(), device) else {
        return;
    };
    if let Some(text) = squire_core::presets::delete_key_preset(read_state_file(KEY_PRESETS).as_deref(), name, per_key)
    {
        let _ = write_state_file(KEY_PRESETS, &text);
    }
}
