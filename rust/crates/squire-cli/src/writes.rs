//! `--set-...`: one write per call, built by its capability and run by the session: awake check, the reads it
//! depends on, the write, read back, and the save only with `--save` and only on a match. `--dry-run` prints the
//! bytes and sends nothing but those reads. Also the key presets (`--kb-presets`, `--save-kb-preset`,
//! `--delete-kb-preset`), which change only Squire's own file.

use squire_core::capabilities::kb_lighting::{LightingOptions, LightingValue};
use squire_core::capabilities::{Change, DeviceCapabilities, Refused};
use squire_core::lighting_memory::remember;
use squire_core::presets::{builtin_key_presets, delete_key_preset, key_presets, keyboard_keys_spec, save_key_preset};
use squire_core::registry::Kind;
use squire_core::session::{Sessions, WriteResult};
use squire_core::text;

use crate::{output, Args};

use squire_io::state::{KEYBOARD_LIGHTING as LIGHTING_FILE, KEY_PRESETS as PRESETS_FILE};

/// What the result of a write needs besides the change: the lighting value to remember once saved, or the note
/// that per-key colours cannot be read back.
enum Followup {
    Nothing,
    Lighting(Box<LightingValue>),
    Keys,
}

/// `int(text)` for a count of minutes or a percentage: digits only, else -1 (refused by the capability).
fn digits(text: &str) -> i64 {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().unwrap_or(-1)
    } else {
        -1
    }
}

/// The edit `args` asks for, the model it goes to and what its result needs, or `None` without a `--set-...`.
fn change(
    args: &Args,
    sessions: &Sessions,
    device_of: &dyn Fn(Kind) -> Result<String, String>,
) -> Result<Option<(Change, String, Followup)>, Refused> {
    let model = |kind| device_of(kind).map_err(Refused);
    let caps = |device: &str| -> Result<&DeviceCapabilities, Refused> {
        sessions
            .allowlist()
            .capabilities(device)
            .ok_or_else(|| Refused(format!("unknown device '{device}'")))
    };
    let missing = |what: &str| Refused(format!("this model has no {what}"));
    // only the model of the write's kind is looked for
    let on_keyboard = args.set_kb_light.is_some()
        || args.set_kb_keys.is_some()
        || args.set_kb_sleep.is_some()
        || args.set_kb_warning.is_some();
    // power and lights are a mouse's or a controller's (the controller only when --device names it)
    // vibration is only a controller's
    let gamepad = args.set_vibration.is_some()
        || ((args.set_power.is_some() || args.set_led.is_some())
            && args
                .device
                .as_deref()
                .and_then(|id| sessions.registry().by_id(id))
                .is_some_and(|d| d.kind() == Kind::Gamepad));
    let device = model(if on_keyboard {
        Kind::Keyboard
    } else if gamepad {
        Kind::Gamepad
    } else {
        Kind::Mouse
    })?;
    let (mouse, keyboard) = (device.clone(), device);
    let (m, k) = (caps(&mouse)?, caps(&keyboard)?);
    let on_mouse = |c: Change| Ok(Some((c, mouse.clone(), Followup::Nothing)));
    let on_keyboard = |c: Change| Ok(Some((c, keyboard.clone(), Followup::Nothing)));
    if let Some(spec) = &args.set_vibration {
        let vibration = m.pad_vibration().ok_or_else(|| missing("vibration motors"))?;
        return on_mouse(vibration.change(&vibration.levels(spec)?)?);
    }
    if let Some(zone) = &args.set_led {
        let color = args.color.as_deref().unwrap_or("#ffffff");
        if let Some(lights) = m.pad_lighting() {
            let change = lights.change(
                zone,
                &args.mode,
                args.brightness,
                color,
                args.speed.as_deref(),
                args.direction.as_deref(),
            )?;
            return on_mouse(change);
        }
        let leds = m.led_zones().ok_or_else(|| missing("LED zones"))?;
        return on_mouse(leds.change(zone, &args.mode, args.brightness, color)?);
    }
    if let Some(values) = &args.set_power {
        let minutes = if values[0] == "never" {
            None
        } else {
            Some(digits(&values[0]))
        };
        // a warning of "never" is 0, which a model offers or refuses (the mice do not offer it)
        let warning = if values[1].eq_ignore_ascii_case("never") {
            0
        } else {
            digits(&values[1])
        };
        let power = m.power().ok_or_else(|| missing("power settings"))?;
        return on_mouse(power.change(minutes, warning)?);
    }
    if let Some(on) = &args.set_angle_snapping {
        let sensor = m.sensor().ok_or_else(|| missing("sensor settings"))?;
        return on_mouse(sensor.snapping_change(on == "on")?);
    }
    if let Some(liftoff) = &args.set_liftoff {
        let surface = m.surface().ok_or_else(|| missing("surface settings"))?;
        return on_mouse(surface.liftoff_change(liftoff)?);
    }
    if let Some(stage_dpi) = &args.set_dpi {
        let dpi = m.dpi().ok_or_else(|| missing("DPI settings"))?;
        return on_mouse(dpi.change(stage_dpi[0], stage_dpi[1], args.color.as_deref())?);
    }
    if let Some(stage) = args.set_dpi_stage {
        let dpi = m.dpi().ok_or_else(|| missing("DPI settings"))?;
        return on_mouse(dpi.active_stage_change(stage)?);
    }
    if let Some(count) = args.set_dpi_count {
        let dpi = m.dpi().ok_or_else(|| missing("DPI settings"))?;
        return on_mouse(dpi.stage_count_change(count)?);
    }
    if let Some(hz) = args.set_polling {
        let polling = m.polling().ok_or_else(|| missing("polling rate"))?;
        return on_mouse(polling.change(hz)?);
    }
    if let Some(effect) = &args.set_kb_light {
        let lighting = k.kb_lighting().ok_or_else(|| missing("lighting"))?;
        let background = args
            .background
            .clone()
            .filter(|b| !b.is_empty() && !b.eq_ignore_ascii_case("none"));
        let options = LightingOptions {
            color: Some(args.color.clone().unwrap_or_else(|| "#ffffff".into())),
            speed: args.speed.clone(),
            gradient: args.gradient.clone(),
            direction: args.direction.clone(),
            thickness: args.thickness.clone(),
            mode: args.color_mode.clone(),
            color2: args.color2.clone(),
            background,
        };
        let value = lighting.value(effect, args.brightness, &options)?;
        return Ok(Some((
            lighting.change(&value)?,
            keyboard.clone(),
            Followup::Lighting(Box::new(value)),
        )));
    }
    if let Some(spec) = &args.set_kb_keys {
        if args.save {
            return Err(Refused(
                "per-key colours cannot be saved: the keyboard keeps them in RAM only (50 55 stores nothing)".into(),
            ));
        }
        let per_key = k.per_key().ok_or_else(|| missing("per-key colours"))?;
        let file = squire_io::state::read_state_file(PRESETS_FILE);
        let colours = keyboard_keys_spec(spec, per_key, None, file.as_deref())?;
        return Ok(Some((per_key.change(&colours), keyboard.clone(), Followup::Keys)));
    }
    if let Some(off) = &args.set_kb_sleep {
        let sleep = k.kb_sleep().ok_or_else(|| missing("sleep setting"))?;
        return on_keyboard(sleep.change(if off == "never" { None } else { Some(digits(off)) })?);
    }
    if let Some(warn) = &args.set_kb_warning {
        let warning = k.kb_warning().ok_or_else(|| missing("warning setting"))?;
        let warn = warn.to_lowercase();
        return on_keyboard(warning.change(if warn == "never" { 0 } else { digits(&warn) })?);
    }
    if let Some(id) = &args.set_surface {
        let surface = m.surface().ok_or_else(|| missing("surface settings"))?;
        let id = if id.eq_ignore_ascii_case("none") {
            i64::from(surface.no_surface())
        } else {
            i64::from(
                text::hex_int(id)
                    .ok_or_else(|| Refused(format!("invalid literal for int() with base 16: {}", text::quote(id))))?,
            )
        };
        return on_mouse(surface.surface_change(id)?);
    }
    if let Some(degrees) = args.set_angle_tuning {
        let sensor = m.sensor().ok_or_else(|| missing("sensor settings"))?;
        return on_mouse(sensor.tuning_change(degrees)?);
    }
    Ok(None)
}

fn print_result(result: &WriteResult, args: &Args, kind: Kind) {
    if args.json {
        println!("{}", output::json(result, true));
        return;
    }
    let message = if result.message.is_empty() {
        String::new()
    } else {
        format!(": {}", result.message)
    };
    println!("{}{message}", result.status);
    for line in &result.sent {
        println!("  > {line}");
    }
    if let Some(before) = &result.before {
        println!("  before: {}", text::repr(before));
    }
    if let Some(after) = &result.after {
        println!("  after:  {}", text::repr(after));
    }
    if result.saved {
        println!(
            "{}",
            match kind {
                Kind::Keyboard => "  saved (keyboard 50 55)",
                Kind::Gamepad => "  saved in the controller (52 01)",
                Kind::Mouse => "  saved in the mouse (50 03)",
            }
        );
    }
}

/// Run the `--set-...` of `args`: `None` without one, else the exit code.
pub fn run(
    args: &Args,
    sessions: &Sessions,
    device_of: &dyn Fn(Kind) -> Result<String, String>,
) -> Result<Option<u8>, String> {
    let given = [
        args.set_led.is_some(),
        args.set_power.is_some(),
        args.set_angle_snapping.is_some(),
        args.set_angle_tuning.is_some(),
        args.set_liftoff.is_some(),
        args.set_polling.is_some(),
        args.set_surface.is_some(),
        args.set_dpi.is_some(),
        args.set_dpi_stage.is_some(),
        args.set_dpi_count.is_some(),
        args.set_kb_light.is_some(),
        args.set_kb_sleep.is_some(),
        args.set_kb_warning.is_some(),
        args.set_kb_keys.is_some(),
        args.set_vibration.is_some(),
    ]
    .iter()
    .filter(|g| **g)
    .count();
    if given == 0 {
        return Ok(None);
    }
    if given > 1 {
        eprintln!("refused: one write per call");
        return Ok(Some(2));
    }
    let refused = |error: Refused| {
        eprintln!("refused: {error}");
        Ok(Some(2))
    };
    let (change, device, followup) = match change(args, sessions, device_of) {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(None),
        Err(error) => return refused(error),
    };
    let result = if args.dry_run && change.fixed_commands().is_some() {
        // the packets need no read: no device is opened
        sessions.write_verified(&NoDevice, &change, &device, args.save, true)
    } else {
        let transport = squire_io::system()?;
        sessions.write_verified(transport.as_ref(), &change, &device, args.save, args.dry_run)
    };
    let mut result = match result {
        Ok(result) => result,
        Err(error) => {
            let untested = error.0.contains(" is untested on ");
            let code = refused(error);
            if untested {
                eprintln!("  nobody has checked this write on this model with Squire; --untested sends it anyway");
            }
            return code;
        }
    };
    match followup {
        Followup::Lighting(value) => lighting_written(&mut result, &value),
        Followup::Keys => keys_written(&mut result),
        Followup::Nothing => {}
    }
    let kind = sessions.registry().by_id(&device).map_or(Kind::Mouse, |d| d.kind());
    print_result(&result, args, kind);
    if args.save && result.status == "ok" && !result.saved {
        return Ok(Some(1));
    }
    Ok(Some(if matches!(result.status.as_str(), "ok" | "dry-run") {
        0
    } else {
        1
    }))
}

/// After a lighting write: once saved, remember the value for the profile read back (the keyboard cannot report
/// colour or brightness), and say that only the effect was read back.
fn lighting_written(result: &mut WriteResult, value: &LightingValue) {
    if result.status != "ok" {
        return;
    }
    let profile = result
        .after
        .as_ref()
        .and_then(|a| a.get("profile"))
        .and_then(|p| p.as_i64());
    if let (true, Some(profile)) = (result.saved, profile.filter(|p| *p != 0)) {
        let file = squire_io::state::read_state_file(LIGHTING_FILE);
        if let Err(error) =
            squire_io::state::write_state_file(LIGHTING_FILE, &remember(file.as_deref(), profile, value))
        {
            let path = squire_io::state::state_dir().join(LIGHTING_FILE);
            eprintln!(
                "squire: could not remember the keyboard lighting: {}",
                squire_io::os_error_text(&error, &path.to_string_lossy())
            );
        }
    }
    if result.message.is_empty() {
        result.message = "effect read back; colour and brightness cannot be read from the keyboard".into();
    }
}

/// After per-key colours: what can be said about them (nothing is readable but the effect).
fn keys_written(result: &mut WriteResult) {
    if result.status == "ok" {
        let effect = result.after.as_ref().and_then(|a| a.get("light_mode")).cloned();
        result.message = format!(
            "sent; effect now reads {}; key colours cannot be read back; lost at off/on",
            text::repr(&effect.unwrap_or(serde_json::Value::Null))
        );
    }
}

/// `--kb-presets`, `--save-kb-preset NAME` (with `--set-kb-keys`), `--delete-kb-preset NAME`: Squire's preset file
/// only, nothing is sent. `None` without one of them, else the exit code.
pub fn presets(
    args: &Args,
    sessions: &Sessions,
    keyboard: &dyn Fn() -> Result<String, String>,
) -> Result<Option<u8>, String> {
    if !args.kb_presets && args.save_kb_preset.is_none() && args.delete_kb_preset.is_none() {
        return Ok(None);
    }
    let keyboard = keyboard()?;
    let per_key = sessions
        .allowlist()
        .capabilities(&keyboard)
        .and_then(DeviceCapabilities::per_key)
        .ok_or("this model has no per-key colours")?;
    let file = squire_io::state::read_state_file(PRESETS_FILE);
    let write = |text: &str| {
        squire_io::state::write_state_file(PRESETS_FILE, text).map_err(|e| {
            let path = squire_io::state::state_dir().join(PRESETS_FILE);
            Refused(squire_io::os_error_text(&e, &path.to_string_lossy()))
        })
    };
    let outcome: Result<(), Refused> = (|| {
        if let Some(name) = &args.save_kb_preset {
            let spec = args.set_kb_keys.as_deref().filter(|s| !s.starts_with('@'));
            let spec = spec.ok_or_else(|| Refused("--save-kb-preset needs --set-kb-keys KEY=RRGGBB,...".into()))?;
            let keys: std::collections::BTreeMap<u8, String> = per_key
                .keys_value(spec)?
                .into_iter()
                .map(|(k, [r, g, b])| (k, format!("#{r:02x}{g:02x}{b:02x}")))
                .collect();
            write(&save_key_preset(file.as_deref(), name, &keys, per_key)?)?;
            println!(
                "saved key preset {} ({} keys); nothing sent",
                text::quote(name),
                keys.len()
            );
        } else if let Some(name) = &args.delete_kb_preset {
            let rest = delete_key_preset(file.as_deref(), name, per_key)
                .ok_or_else(|| Refused(format!("no key preset {}", text::quote(name))))?;
            write(&rest)?;
            println!("deleted key preset {}", text::quote(name));
        } else {
            // the file's order: names without regard to case
            let mut stored: Vec<_> = key_presets(file.as_deref(), per_key).into_iter().collect();
            stored.sort_by_key(|(name, _)| name.to_lowercase());
            for (name, keys) in stored {
                println!("  {name}  ({} keys)", keys.len());
            }
            for (name, _) in builtin_key_presets(per_key, None) {
                println!("  {name}  (Squire default)");
            }
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => Ok(Some(0)),
        Err(error) => {
            eprintln!("refused: {error}");
            Ok(Some(2))
        }
    }
}

/// A transport that finds nothing (a dry run with fixed packets never asks it).
struct NoDevice;

impl squire_core::transport::Transport for NoDevice {
    fn enumerate(&self, _: u16, _: u16) -> Vec<squire_core::transport::DeviceInfo> {
        Vec::new()
    }

    fn open(
        &self,
        path: &str,
    ) -> Result<Box<dyn squire_core::transport::HidDevice + '_>, squire_core::transport::OpenError> {
        Err(squire_core::transport::OpenError::Other(format!(
            "{path}: not opened in a dry run"
        )))
    }
}
