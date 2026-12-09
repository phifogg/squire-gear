//! `--set-...`: one write per call, built by its capability. Until phase 5 only as `--dry-run`: the bytes it would
//! send for every route, or (when they depend on a read: lift-off, surface, DPI) after the reads they need.

use squire_core::capabilities::kb_lighting::LightingOptions;
use squire_core::capabilities::{Change, DeviceCapabilities, Refused};
use squire_core::presets::keyboard_keys_spec;
use squire_core::registry::Kind;
use squire_core::session::{Sessions, WriteResult};
use squire_core::text;

use crate::{output, Args};

/// `int(text)` for a count of minutes or a percentage: digits only, else -1 (refused by the capability).
fn digits(text: &str) -> i64 {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().unwrap_or(-1)
    } else {
        -1
    }
}

/// The edit `args` asks for and the model it goes to, or `None` without a `--set-...`.
fn change(
    args: &Args,
    sessions: &Sessions,
    device_of: &dyn Fn(Kind) -> Result<String, String>,
) -> Result<Option<(Change, String)>, Refused> {
    let model = |kind| device_of(kind).map_err(Refused);
    let caps = |device: &str| -> Result<&DeviceCapabilities, Refused> {
        sessions
            .allowlist()
            .capabilities(device)
            .ok_or_else(|| Refused(format!("unknown device '{device}'")))
    };
    let missing = |what: &str| Refused(format!("this model has no {what}"));
    let mouse = model(Kind::Mouse)?;
    let keyboard = model(Kind::Keyboard)?;
    let m = caps(&mouse)?;
    let k = caps(&keyboard)?;
    let on_mouse = |c: Change| Ok(Some((c, mouse.clone())));
    let on_keyboard = |c: Change| Ok(Some((c, keyboard.clone())));
    if let Some(zone) = &args.set_led {
        let color = args.color.as_deref().unwrap_or("#ffffff");
        let leds = m.led_zones().ok_or_else(|| missing("LED zones"))?;
        return on_mouse(leds.change(zone, &args.mode, args.brightness, color)?);
    }
    if let Some(values) = &args.set_power {
        let minutes = if values[0] == "never" {
            None
        } else {
            Some(digits(&values[0]))
        };
        let power = m.power().ok_or_else(|| missing("power settings"))?;
        return on_mouse(power.change(minutes, digits(&values[1]))?);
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
        return on_keyboard(lighting.change(&value)?);
    }
    if let Some(spec) = &args.set_kb_keys {
        if args.save {
            return Err(Refused(
                "per-key colours cannot be saved: the keyboard keeps them in RAM only (50 55 stores nothing)".into(),
            ));
        }
        let per_key = k.per_key().ok_or_else(|| missing("per-key colours"))?;
        let file = std::fs::read_to_string(squire_io::state::state_dir().join("keyboard-keys.json")).ok();
        let colours = keyboard_keys_spec(spec, per_key, None, file.as_deref())?;
        return on_keyboard(per_key.change(&colours));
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

fn print_result(result: &WriteResult, args: &Args, keyboard: bool) {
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
            if keyboard {
                "  saved (keyboard 50 55)"
            } else {
                "  saved in the mouse (50 03)"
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
    if !args.dry_run {
        eprintln!("refused: the Rust squire sends no writes yet (phase 5); add --dry-run to see the bytes");
        return Ok(Some(2));
    }
    let refused = |error: Refused| {
        eprintln!("refused: {error}");
        Ok(Some(2))
    };
    let (change, device) = match change(args, sessions, device_of) {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(None),
        Err(error) => return refused(error),
    };
    let result = if change.fixed_commands().is_some() {
        // the packets need no read: no device is opened
        sessions.write_verified(&NoDevice, &change, &device, args.save, true)
    } else {
        let transport = squire_io::system()?;
        sessions.write_verified(transport.as_ref(), &change, &device, args.save, true)
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => return refused(error),
    };
    let keyboard = device_of(Kind::Keyboard).is_ok_and(|k| k == device);
    print_result(&result, args, keyboard);
    if args.save && result.status == "ok" && !result.saved {
        return Ok(Some(1));
    }
    Ok(Some(if matches!(result.status.as_str(), "ok" | "dry-run") {
        0
    } else {
        1
    }))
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
