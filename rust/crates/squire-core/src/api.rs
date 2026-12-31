//! The calls the windows make (squire-gtk for the Linux window, squire-ffi for the Mac app), on the sessions and
//! a transport they pass: values cross as JSON text with the field names of the settings structs (`--settings
//! --json`), an edit as [`crate::edit`]'s JSON. Nothing here opens a device or a file: reads and writes take the
//! transport, presets and the remembered lighting take the file's text and return the new text.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::battery::Battery;
use crate::capabilities::kb_lighting::{KbLighting, LightingOptions};
use crate::capabilities::per_key::PerKey;
use crate::capabilities::{DeviceCapabilities, Refused};
use crate::edit::Edit;
use crate::hex;
use crate::registry::{Connection, Kind};
use crate::session::Sessions;
use crate::settings::Settings;
use crate::transport::Transport;
use crate::{firmware, lighting_memory, presets, report};

/// Why a call failed: refused by the core (a value or edit it does not take) or anything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The core refused the edit or value; the message says why.
    Refused(String),
    /// Anything else.
    Failed(String),
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        Error::Refused(r.0)
    }
}

/// Anything but a refusal.
pub fn failed(message: impl ToString) -> Error {
    Error::Failed(message.to_string())
}

/// `value` as JSON text.
pub fn to_json(value: &impl serde::Serialize) -> Result<String, Error> {
    serde_json::to_string(value).map_err(failed)
}

/// An edit from its JSON; a refusal if it is not one.
pub fn edit_of(edit: &str) -> Result<Edit, Error> {
    serde_json::from_str(edit).map_err(|e| Error::Refused(format!("not an edit Squire knows: {e}")))
}

/// A settings struct as its JSON fields.
pub fn settings_json(settings: &Settings) -> Result<Value, Error> {
    match settings {
        Settings::Mouse(s) => serde_json::to_value(s),
        Settings::Keyboard(s) => serde_json::to_value(s),
    }
    .map_err(failed)
}

// --- reads and writes, on any transport (the bindings pass the system's; tests a fake device) ----------------

/// Every battery: HID first (receiver, cable), BlueZ only for a device without a HID value.
pub fn read_all_with(
    sessions: &Sessions,
    transport: &dyn Transport,
    bluetooth: &dyn Fn() -> Vec<Battery>,
) -> Result<String, Error> {
    to_json(&sessions.read_all(transport, Some(bluetooth))?)
}

/// One device's settings, as their JSON fields.
pub fn read_settings_with(sessions: &Sessions, transport: &dyn Transport, device: &str) -> Result<String, Error> {
    to_json(&settings_json(&sessions.read_settings(transport, device)?)?)
}

/// write_verified for `edit`: the WriteResult fields plus `settings`, the settings as read back (`null`
/// when nothing was read back).
pub fn write_with(
    sessions: &Sessions,
    transport: &dyn Transport,
    device: &str,
    edit: &str,
    save: bool,
) -> Result<String, Error> {
    let caps = sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let change = edit_of(edit)?.change(caps)?;
    let result = sessions.write_verified(transport, &change, device, save, false)?;
    let settings = match &result.after_settings {
        Some(s) => settings_json(s)?,
        None => Value::Null,
    };
    let mut out = serde_json::to_value(&result).map_err(failed)?;
    out["settings"] = settings;
    to_json(&out)
}

/// The packets `edit` sends to `device` (hex, without report ID), without a device: `before` is the value read
/// just before (the core's `Change::extract`), needed only by an edit built on it.
pub fn commands_with(
    sessions: &Sessions,
    device: &str,
    edit: &str,
    before: Option<&str>,
) -> Result<Vec<String>, Error> {
    let caps = sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let change = edit_of(edit)?.change(caps)?;
    let commands = match change.fixed_commands() {
        Some(commands) => commands.to_vec(),
        None => {
            let before: Value = match before {
                Some(text) => serde_json::from_str(text).map_err(failed)?,
                None => return Err(Error::Refused("this edit is built on a value read first".into())),
            };
            change.commands(&before)?
        }
    };
    Ok(commands.iter().map(|c| hex::format(c)).collect())
}

// --- what the windows take besides reads and writes ----------------------------------------------------------

/// The capabilities of model `device`.
pub fn caps_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a DeviceCapabilities, Error> {
    sessions
        .allowlist()
        .capabilities(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))
}

/// The per-key capability of model `device`.
pub fn per_key_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a PerKey, Error> {
    caps_of(sessions, device)?
        .per_key()
        .ok_or_else(|| Error::Refused(format!("{device} has no per-key colours")))
}

/// The keyboard lighting capability of model `device`.
pub fn lighting_of<'a>(sessions: &'a Sessions, device: &str) -> Result<&'a KbLighting, Error> {
    caps_of(sessions, device)?
        .kb_lighting()
        .ok_or_else(|| Error::Refused(format!("{device} has no keyboard lighting")))
}

/// The choices the window offers for each of `device`'s capabilities (squire_core::options).
pub fn options_with(sessions: &Sessions, device: &str) -> Result<String, Error> {
    to_json(&crate::options::options(caps_of(sessions, device)?))
}

/// The device models of the sessions, in devices.json's order: JSON `[{id, name, kind, capabilities,
/// firmware_source, untested}, ...]` (`capabilities`: their names; `firmware_source`: whether Squire can check its
/// firmware; `untested`: the capabilities whose writes nobody checked on this model, empty for a tested one; with
/// `source`, what the windows mark: `Sessions::window_untested`).
pub fn devices_with(sessions: &Sessions) -> Result<String, Error> {
    let models: Vec<Value> = sessions
        .registry()
        .devices()
        .iter()
        .map(|d| {
            let (untested, source) = sessions.window_untested(d.id());
            let caps: Vec<&str> = caps_of(sessions, d.id())
                .map(|c| c.iter().map(|cap| cap.name()).collect())
                .unwrap_or_default();
            serde_json::json!({
                "id": d.id(),
                "name": d.name(),
                "kind": d.kind().as_str(),
                "capabilities": caps,
                "firmware_source": d.firmware_updates().is_some(),
                "untested": untested,
                "source": source,
            })
        })
        .collect();
    to_json(&models)
}

/// Whether Apply of `edit` (and the save, if `save`) on `device` would send an untested write the user has not
/// accepted yet: the window asks first, then calls `accept_untested_with`.
pub fn needs_acceptance_with(sessions: &Sessions, device: &str, edit: &str, save: bool) -> Result<bool, Error> {
    caps_of(sessions, device)?;
    Ok(sessions.needs_acceptance(device, edit_of(edit)?.capability(), save))
}

/// The user accepted untested writes for `device` (until the sessions end; the windows keep the choice).
pub fn accept_untested_with(sessions: &Sessions, device: &str) -> Result<(), Error> {
    caps_of(sessions, device)?;
    sessions.accept_untested(device);
    Ok(())
}

/// The packets `edit` sends to `device` (hex, without report ID) when the device holds `settings` (JSON with the
/// settings dataclass fields): an edit built on a value read first (surface, lift-off, DPI stages) is built on
/// them, as Apply builds it on the read it makes just before (Show bytes). Without `settings` such an edit gives
/// `None`, every other one its packets: building the change checks its values either way.
pub fn planned_with(
    sessions: &Sessions,
    device: &str,
    edit: &str,
    settings: Option<&str>,
) -> Result<Option<Vec<String>>, Error> {
    let caps = caps_of(sessions, device)?;
    let change = edit_of(edit)?.change(caps)?;
    let commands = match (change.fixed_commands(), settings) {
        (Some(commands), _) => commands.to_vec(),
        (None, None) => return Ok(None),
        (None, Some(settings)) => {
            let settings = settings_of(sessions, device, settings)?;
            change.commands(&change.extract(&settings))?
        }
    };
    Ok(Some(commands.iter().map(|c| hex::format(c)).collect()))
}

/// `device`'s settings from their JSON (the settings dataclass fields of its kind).
fn settings_of(sessions: &Sessions, device: &str, json: &str) -> Result<Settings, Error> {
    let model = sessions
        .registry()
        .by_id(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    Ok(match model.kind() {
        Kind::Mouse => Settings::Mouse(serde_json::from_str(json).map_err(failed)?),
        // a battery-only kind shares the keyboard's settings (every field optional): see Settings::new
        Kind::Keyboard | Kind::Gamepad => Settings::Keyboard(serde_json::from_str(json).map_err(failed)?),
    })
}

/// The device report of `device` ("Report…"): the text the user reviews (report and feature lines) and the link
/// to the prefilled GitHub issue. `settings` = the window's last read (JSON), `log` = the write log's text.
pub fn report_with(
    sessions: &Sessions,
    device: &str,
    settings: Option<&str>,
    version: &str,
    os: &str,
    log: Option<&str>,
) -> Result<(String, String), Error> {
    let model = sessions
        .registry()
        .by_id(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let settings = settings.map(|s| settings_of(sessions, device, s)).transpose()?;
    let facts = report::Facts {
        version,
        os,
        settings: settings.as_ref(),
        log,
    };
    let text = format!("{}\n{}\n", report::text(model, &facts), report::features(model, &facts));
    Ok((text, report::issue_url(model, &facts)))
}

/// (position %, "rrggbb") per stop of a gradient preset or a custom `POS:RRGGBB,...` gradient, as JSON.
pub fn gradient_stops_with(sessions: &Sessions, device: &str, gradient: Option<&str>) -> Result<String, Error> {
    to_json(&lighting_of(sessions, device)?.gradient_stops(gradient)?)
}

/// The built-in key presets of `device` for the layout, as `[[name, {key id: "#rrggbb"}], ...]`.
pub fn builtin_key_presets_with(sessions: &Sessions, device: &str, iso: Option<bool>) -> Result<String, Error> {
    to_json(&presets::builtin_key_presets(per_key_of(sessions, device)?, iso))
}

/// Settings filled from replies the way a read fills them, without a device (`--demo` with protocol.json's
/// captures): `replies` is JSON `[[read name, payload hex], ...]`, each payload from the echoed command on.
pub fn parse_settings_with(
    sessions: &Sessions,
    device: &str,
    connection: &str,
    replies: &str,
) -> Result<String, Error> {
    let model = sessions
        .registry()
        .by_id(device)
        .ok_or_else(|| failed(format!("unknown device {device}")))?;
    let caps = caps_of(sessions, device)?;
    let replies: Vec<(String, String)> = serde_json::from_str(replies).map_err(failed)?;
    let mut settings = Settings::new(model.kind(), model.name(), connection);
    for (read, payload) in &replies {
        caps.parse(
            &mut settings,
            read,
            &hex::parse(payload).ok_or_else(|| failed(format!("not hex: {payload}")))?,
        );
    }
    to_json(&settings_json(&settings)?)
}

/// What a window shows without a device (`--demo`), from protocol.json's captures (`protocol`, its JSON): per
/// model the first battery capture on the receiver (its reading, and what the settings take from it) and the first capture of each read in its `<kind>_settings`
/// section, parsed the way a read parses them. JSON `{"batteries": [...], "settings": {model id: settings}}`.
pub fn demo_with(sessions: &Sessions, protocol: &Value) -> Result<String, Error> {
    let mut batteries = Vec::new();
    let mut settings = serde_json::Map::new();
    // the captures are the owner's models' own (no command from a source): the models from other sources stay
    // out of the demo, also once a user's report confirmed them (their captures are in user_reports)
    let own = |d: &&crate::registry::Device| d.commands().iter().all(|c| c.source().is_none());
    for model in sessions.registry().devices().iter().filter(own) {
        let kind = model.kind().as_str();
        let battery = protocol["vectors"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["device"] == kind && v["connection"] == Connection::Omni.as_str());
        let mut replies: Vec<(String, String)> = Vec::new();
        if let Some(reply) = battery.and_then(|v| v["reply"].as_str()).and_then(hex::parse) {
            batteries.push(sessions.battery_from_reply(model.id(), Connection::Omni, &reply)?);
            replies.push(("battery".into(), hex::format(reply.get(1..).unwrap_or_default())));
        }
        for capture in protocol[format!("{kind}_settings")]["captures"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let (Some(read), Some(reply)) = (capture["command"].as_str(), capture["reply"].as_str()) else {
                continue;
            };
            let reply = hex::parse(reply).ok_or_else(|| failed(format!("not hex: {reply}")))?;
            if replies.iter().all(|(r, _)| r != read) {
                replies.push((read.to_owned(), hex::format(reply.get(1..).unwrap_or_default())));
            }
        }
        let parsed = parse_settings_with(sessions, model.id(), Connection::Omni.as_str(), &to_json(&replies)?)?;
        settings.insert(model.id().to_owned(), serde_json::from_str(&parsed).map_err(failed)?);
    }
    to_json(&serde_json::json!({"batteries": batteries, "settings": settings}))
}

/// `command` as it goes out to `device` over `connection` (report ID, padded to the route's first report length),
/// built through the allowlist gate like every packet sent: Show bytes. Hex.
pub fn packet_with(sessions: &Sessions, device: &str, connection: &str, command: &str) -> Result<String, Error> {
    let connection: Connection = serde_json::from_value(Value::String(connection.into())).map_err(failed)?;
    let target = sessions
        .target(device, connection)
        .ok_or_else(|| failed(format!("{device} has no {} route", connection.as_str())))?;
    let length = *target
        .report_lengths
        .first()
        .ok_or_else(|| failed("a route without a length"))?;
    let command = hex::parse(command).ok_or_else(|| Error::Refused(format!("not hex: {command}")))?;
    Ok(hex::format(&sessions.packet(
        target.report_id,
        &command,
        length,
        true,
        device,
    )?))
}

/// A lighting value checked and normalised the way it is written (`value` holds the LightingValue fields; missing
/// options take the effect's defaults). Refused like the write would refuse it.
pub fn lighting_value_with(sessions: &Sessions, device: &str, value: &str) -> Result<String, Error> {
    let value: Value = serde_json::from_str(value).map_err(failed)?;
    let effect = value["effect"]
        .as_str()
        .ok_or_else(|| Error::Refused("a lighting value needs an effect".into()))?;
    let brightness = value["brightness"]
        .as_i64()
        .ok_or_else(|| Error::Refused("a lighting value needs a brightness".into()))?;
    let options: LightingOptions = serde_json::from_value(value.clone()).map_err(failed)?;
    to_json(&lighting_of(sessions, device)?.value(effect, brightness, &options)?)
}

/// The key presets of `device` as `[[name, {key id: "#rrggbb"}], ...]`: the saved ones, then the built-in ones
/// (a built-in name cannot be saved over, so it wins).
pub fn key_presets_with(
    sessions: &Sessions,
    device: &str,
    iso: Option<bool>,
    file: Option<&str>,
) -> Result<String, Error> {
    let per_key = per_key_of(sessions, device)?;
    let builtin = presets::builtin_key_presets(per_key, iso);
    let mut all: Vec<(String, presets::KeyPreset)> = presets::key_presets(file, per_key)
        .into_iter()
        .filter(|(name, _)| !builtin.iter().any(|(b, _)| b == name))
        .collect();
    all.extend(builtin);
    to_json(&all)
}

/// The presets file after saving `keys` (JSON `{key id: "#rrggbb"}`) as `name`.
pub fn save_key_preset_with(
    sessions: &Sessions,
    device: &str,
    name: &str,
    keys: &str,
    file: Option<&str>,
) -> Result<String, Error> {
    let keys: BTreeMap<String, String> = serde_json::from_str(keys).map_err(failed)?;
    let keys: BTreeMap<u8, String> = keys
        .into_iter()
        .map(|(k, c)| {
            k.parse::<u8>()
                .map(|k| (k, c))
                .map_err(|_| Error::Refused(format!("key id {k}")))
        })
        .collect::<Result<_, _>>()?;
    Ok(presets::save_key_preset(
        file,
        name,
        &keys,
        per_key_of(sessions, device)?,
    )?)
}

/// The remembered lighting of `profile` if the keyboard still runs `effect`, as JSON (`null`: none or stale).
pub fn remembered_lighting_with(
    sessions: &Sessions,
    device: &str,
    profile: Option<i64>,
    effect: Option<&str>,
    file: Option<&str>,
) -> Result<String, Error> {
    to_json(&lighting_memory::remembered(
        file,
        profile,
        effect,
        lighting_of(sessions, device)?,
    ))
}

/// What a firmware check's row shows: (ok | newer | update | unknown, short text).
pub fn firmware_status(check: &str) -> Result<(String, String), Error> {
    let check: firmware::Check = serde_json::from_str(check).map_err(failed)?;
    let (status, text) = firmware::status(&check);
    let kind = match status {
        firmware::Status::Ok => "ok",
        firmware::Status::Newer => "newer",
        firmware::Status::Update => "update",
        firmware::Status::Unknown => "unknown",
    };
    Ok((kind.into(), text.into()))
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::registry::Registry;
    use std::sync::OnceLock;

    fn sessions() -> Result<&'static Sessions, Error> {
        static SESSIONS: OnceLock<Sessions> = OnceLock::new();
        Ok(SESSIONS.get_or_init(|| Sessions::new(Registry::bundled().unwrap()).unwrap()))
    }

    const MOUSE: &str = "keris-ii-origin";
    const KEYBOARD: &str = "falchion-rx-lp";

    /// A fixed edit gives its packets without a device; the hex is the golden spelling.
    #[test]
    fn fixed_edit_packets() {
        let s = sessions().unwrap();
        assert_eq!(
            commands_with(s, MOUSE, r#"{"kind": "polling", "hz": 1000}"#, None).unwrap(),
            ["51 31 04 00 03"]
        );
        assert_eq!(
            commands_with(s, KEYBOARD, r#"{"kind": "kb_warning", "percent": 20}"#, None).unwrap(),
            ["51 3a 00 00 14"]
        );
    }

    /// An edit built on a read needs the value read before; given it, the packet keeps what was read.
    #[test]
    fn built_edit_needs_before() {
        let s = sessions().unwrap();
        let edit = r#"{"kind": "liftoff", "liftoff": "high"}"#;
        assert!(matches!(commands_with(s, MOUSE, edit, None), Err(Error::Refused(_))));
        let before = r#"{"liftoff": "low", "surface_id": 11, "surface_params": "1c 34 16"}"#;
        let packets = commands_with(s, MOUSE, edit, Some(before)).unwrap();
        assert_eq!(packets.len(), 1);
        assert!(packets[0].starts_with("51 35 00 00 0b 01"), "{packets:?}");
    }

    /// Refusals carry the core's message; a device the core does not know is not a refusal.
    #[test]
    fn refusals() {
        let s = sessions().unwrap();
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "polling", "hz": 999}"#, None),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "kb_warning", "percent": 20}"#, None),
            Err(Error::Refused(m)) if m.contains("no warning setting")
        ));
        assert!(matches!(
            commands_with(s, MOUSE, r#"{"kind": "profile", "profile": 2}"#, None),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            commands_with(s, "no-such-model", r#"{"kind": "polling", "hz": 1000}"#, None),
            Err(Error::Failed(_))
        ));
    }

    /// The demo parse fills the settings exactly as a read of the same replies does (apart from `raw`).
    #[test]
    fn parse_settings_equals_a_read() {
        let s = sessions().unwrap();
        for (device, kind, section) in [
            (MOUSE, "mouse", "mouse_settings"),
            (KEYBOARD, "keyboard", "keyboard_settings"),
        ] {
            let mut read: Value =
                serde_json::from_str(&read_settings_with(s, &omni(kind, section), device).unwrap()).unwrap();
            let replies: Vec<(String, String)> = read["raw"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, hex)| (name.clone(), hex.as_str().unwrap().to_owned()))
                .collect();
            let replies = serde_json::to_string(&replies).unwrap();
            let mut parsed: Value =
                serde_json::from_str(&parse_settings_with(s, device, "omni", &replies).unwrap()).unwrap();
            read["raw"] = json!({});
            parsed["raw"] = json!({});
            assert_eq!(parsed, read, "{device}");
        }
    }

    /// Show bytes frames through the allowlist gate: the route's report ID and length; a refused command is refused.
    #[test]
    fn packet_is_framed_for_the_route() {
        let s = sessions().unwrap();
        let omni_packet = packet_with(s, MOUSE, "omni", "51 31 04 00 03").unwrap();
        assert!(omni_packet.starts_with("03 51 31 04 00 03 00"), "{omni_packet}");
        assert_eq!(omni_packet.split(' ').count(), 64);
        let wired = packet_with(s, MOUSE, "wired", "51 31 04 00 03").unwrap();
        assert!(wired.starts_with("00 51 31 04 00 03"), "{wired}");
        assert!(matches!(packet_with(s, MOUSE, "omni", "50 02"), Err(Error::Refused(_))));
    }

    /// The lighting check normalises like the write and refuses what the write refuses.
    #[test]
    fn lighting_values() {
        let s = sessions().unwrap();
        let value: Value = serde_json::from_str(
            &lighting_value_with(
                s,
                KEYBOARD,
                r##"{"effect": "breathing", "brightness": 60, "color": "#00FF00"}"##,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(value["color"], "#00ff00");
        assert_eq!(value["speed"], "normal", "the effect's default speed");
        assert!(matches!(
            lighting_value_with(s, KEYBOARD, r#"{"effect": "lava", "brightness": 60}"#),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            lighting_value_with(s, MOUSE, r#"{"effect": "static", "brightness": 60}"#),
            Err(Error::Refused(_))
        ));
    }

    /// Saved presets come first, the built-in ones after; a saved preset can be read back.
    #[test]
    fn presets_saved_then_builtin() {
        let s = sessions().unwrap();
        let file = save_key_preset_with(s, KEYBOARD, "mine", r##"{"9": "#ff0000"}"##, None).unwrap();
        let all: Vec<(String, Value)> =
            serde_json::from_str(&key_presets_with(s, KEYBOARD, Some(true), Some(&file)).unwrap()).unwrap();
        assert_eq!(all[0].0, "mine");
        assert_eq!(all[0].1, json!({"9": "#ff0000"}));
        assert!(all.len() > 1, "the built-in presets follow");
        assert!(matches!(
            save_key_preset_with(s, KEYBOARD, &all[1].0, r##"{"9": "#ff0000"}"##, None),
            Err(Error::Refused(_))
        ));
    }

    /// The models in devices.json's order with their capability names; the firmware source only where known.
    #[test]
    fn devices_are_the_models() {
        let models: Vec<Value> = serde_json::from_str(&devices_with(sessions().unwrap()).unwrap()).unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids[..2], [KEYBOARD, MOUSE], "the tested models first");
        assert_eq!(ids.len(), sessions().unwrap().registry().devices().len());
        assert_eq!(models[1]["kind"], "mouse");
        assert!(models[1]["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("led_zones")));
        assert_eq!(
            (
                models[0]["firmware_source"].clone(),
                models[1]["firmware_source"].clone()
            ),
            (json!(false), json!(true))
        );
    }

    /// Show bytes: a fixed edit has its packets without settings; one built on a read needs them and takes the
    /// surface it finds there; a refused value is refused when the change is built.
    #[test]
    fn planned_packets() {
        let s = sessions().unwrap();
        assert_eq!(
            planned_with(s, MOUSE, r#"{"kind": "polling", "hz": 500}"#, None).unwrap(),
            Some(vec!["51 31 04 00 02".to_owned()])
        );
        let liftoff = r#"{"kind": "liftoff", "liftoff": "high"}"#;
        assert_eq!(planned_with(s, MOUSE, liftoff, None).unwrap(), None);
        let mut on_balteus: Value =
            serde_json::from_str(&parse_settings_with(s, MOUSE, "omni", "[]").unwrap()).unwrap();
        on_balteus["surface_id"] = json!(11);
        on_balteus["surface_params"] = json!("1a 32 20");
        on_balteus["liftoff"] = json!("low");
        let on_balteus = on_balteus.to_string();
        assert_eq!(
            planned_with(s, MOUSE, liftoff, Some(&on_balteus)).unwrap(),
            Some(vec!["51 35 00 00 0b 01 00 1a 32 20".to_owned()])
        );
        assert!(matches!(
            planned_with(s, MOUSE, r#"{"kind": "polling", "hz": 333}"#, None),
            Err(Error::Refused(_))
        ));
    }

    /// A preset's stops and a custom gradient's; a malformed one is refused.
    #[test]
    fn gradient_stops_of_presets_and_custom() {
        let s = sessions().unwrap();
        assert_eq!(
            gradient_stops_with(s, KEYBOARD, Some("red")).unwrap(),
            r#"[[14,"ff0029"],[100,"ff0029"]]"#
        );
        assert_eq!(
            gradient_stops_with(s, KEYBOARD, Some("10:FF0000,100:00ff00")).unwrap(),
            r#"[[10,"ff0000"],[100,"00ff00"]]"#
        );
        assert!(matches!(
            gradient_stops_with(s, KEYBOARD, Some("10:ff0000")),
            Err(Error::Refused(_))
        ));
    }

    /// The built-in presets alone: the same names key_presets lists after the saved ones.
    #[test]
    fn builtin_presets_alone() {
        let s = sessions().unwrap();
        let builtin: Vec<(String, Value)> =
            serde_json::from_str(&builtin_key_presets_with(s, KEYBOARD, Some(true)).unwrap()).unwrap();
        let all: Vec<(String, Value)> =
            serde_json::from_str(&key_presets_with(s, KEYBOARD, Some(true), None).unwrap()).unwrap();
        assert_eq!(builtin, all);
        assert!(builtin.iter().any(|(name, _)| name == "Fixed rainbow"));
    }

    // --- a fake Omni answering with protocol.json's captures --------------------------------------------------------

    use crate::testing::FakeOmni;

    /// The Omni with `device` (keyboard | mouse) on it: its battery capture and every capture of `section`.
    fn omni(device: &str, section: &str) -> FakeOmni {
        FakeOmni::with(&[(device, section)])
    }

    fn keys(v: &Value) -> Vec<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }

    /// The bindings build their settings from these keys: exactly these fields, in this order.
    #[test]
    fn settings_json_has_the_dataclass_fields() {
        let s = sessions().unwrap();
        let mouse: Value =
            serde_json::from_str(&read_settings_with(s, &omni("mouse", "mouse_settings"), MOUSE).unwrap()).unwrap();
        assert_eq!(
            keys(&mouse),
            [
                "name",
                "connection",
                "status",
                "profile",
                "dpi_stage",
                "dpi_stage_count",
                "dpi",
                "dpi_xy",
                "dpi_colors",
                "polling_hz",
                "debounce_index",
                "debounce_ms",
                "polling_raw",
                "angle_snapping",
                "angle_tuning",
                "liftoff",
                "surface_id",
                "surface_params",
                "leds",
                "led_speed_raw",
                "power_off_minutes",
                "low_warning",
                "firmware",
                "receiver_firmware",
                "raw"
            ]
        );
        assert_eq!(mouse["status"], "ok");
        assert_eq!(keys(&mouse["leds"]), ["logo", "wheel", "side"]);
        let keyboard: Value =
            serde_json::from_str(&read_settings_with(s, &omni("keyboard", "keyboard_settings"), KEYBOARD).unwrap())
                .unwrap();
        assert_eq!(
            keys(&keyboard),
            [
                "name",
                "connection",
                "status",
                "profile",
                "light_mode",
                "layout_id",
                "layout",
                "iso",
                "sleep_minutes",
                "low_warning",
                "firmware",
                "receiver_firmware",
                "raw"
            ]
        );
        assert_eq!(keyboard["status"], "ok");
    }

    /// A matching write is read back and saved; the JSON holds WriteResult's fields and the settings read back.
    #[test]
    fn write_reads_back_and_saves() {
        let s = sessions().unwrap();
        let device = omni("mouse", "mouse_settings");
        let settings: Value = serde_json::from_str(&read_settings_with(s, &device, MOUSE).unwrap()).unwrap();
        let hz = settings["polling_hz"].as_i64().unwrap();
        let out: Value = serde_json::from_str(
            &write_with(
                s,
                &device,
                MOUSE,
                &format!(r#"{{"kind": "polling", "hz": {hz}}}"#),
                true,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            keys(&out),
            ["status", "sent", "before", "after", "saved", "message", "settings"]
        );
        assert_eq!(out["status"], "ok", "{out}");
        assert_eq!(out["saved"], true);
        assert_eq!(out["after"], json!({"polling_hz": hz}));
        assert_eq!(out["settings"]["polling_hz"], hz);
        let sent = device.sent();
        assert_eq!(sent.last().unwrap()[..3], [0x03, 0x50, 0x03], "the save goes last");
    }

    /// A refused edit sends nothing.
    #[test]
    fn refused_write_sends_nothing() {
        let s = sessions().unwrap();
        let device = omni("mouse", "mouse_settings");
        let result = write_with(s, &device, MOUSE, r#"{"kind": "polling", "hz": 999}"#, true);
        assert!(matches!(result, Err(Error::Refused(_))));
        assert!(device.sent().is_empty());
    }
}
