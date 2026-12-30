//! The choices a settings window offers for each capability of a model, as JSON: the Linux window (squire-gtk) and
//! the Mac app (through squire-ffi) take them. Only what people pick
//! from (names, ranges, ids); the bytes behind them stay in the capabilities.

use serde_json::{json, Map, Value};

use crate::capabilities::{kb_lighting, DeviceCapabilities};
use crate::hex;

/// Every capability's choices, keyed by its devices.json name, plus the model `id` and its `save_command` (hex,
/// or `null`). A capability the model lacks is absent; battery, the mouse's profile and the layout offer nothing to pick.
pub fn options(caps: &DeviceCapabilities) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), json!(caps.id()));
    out.insert("save_command".into(), json!(caps.save_command().map(hex::format)));
    if let Some(c) = caps.led_zones() {
        out.insert(
            "led_zones".into(),
            json!({"zones": c.zones(), "modes": c.modes(), "write_modes": c.write_modes()}),
        );
    }
    if let Some(c) = caps.dpi() {
        let (min, max, step) = c.range();
        out.insert(
            "dpi".into(),
            json!({
                "stages": c.stages(),
                "min": min,
                "max": max,
                "step": step,
                "stage_count": c.has_stage_count(),
                "colors": c.has_colors(),
            }),
        );
    }
    if let Some(c) = caps.polling() {
        out.insert(
            "polling".into(),
            json!({"write_hz": c.write_hz(), "write_codes": c.write_codes()}),
        );
    }
    if let Some(c) = caps.sensor() {
        out.insert("sensor".into(), json!({"tuning_degrees": c.tuning_degrees()}));
    }
    if let Some(c) = caps.surface() {
        let none = c.no_surface();
        // the presets in devices.json's order: id, name and the parameters written with it
        let surfaces: Vec<Value> = c
            .surfaces()
            .iter()
            .map(|(id, name)| json!({"id": id, "name": name, "params": c.surface_params(i64::from(*id)).flatten()}))
            .collect();
        out.insert(
            "surface".into(),
            json!({
                "no_surface": none,
                "no_surface_name": c.surface_name(Some(i64::from(none))),
                "surfaces": surfaces,
                "liftoff": c.liftoff_names(),
            }),
        );
    }
    if let Some(c) = caps.power() {
        out.insert(
            "power".into(),
            json!({"power_off_minutes": c.power_off_minutes(), "warning_levels": c.warning_levels()}),
        );
    }
    if let Some(c) = caps.kb_profile() {
        out.insert("kb_profile".into(), json!({"profiles": c.profiles()}));
    }
    if let Some(c) = caps.kb_lighting() {
        let effects = c.effects();
        // effect -> names, for the effects that have any
        let per_effect = |names: Vec<(&str, Vec<&str>)>| -> Map<String, Value> {
            names
                .into_iter()
                .filter(|(_, n)| !n.is_empty())
                .map(|(e, n)| (e.to_owned(), json!(n)))
                .collect()
        };
        let speeds = per_effect(effects.iter().map(|e| (*e, c.speeds(e))).collect());
        let directions = per_effect(effects.iter().map(|e| (*e, c.directions(e))).collect());
        // each preset's (position %, "rrggbb") stops: what the drawing shows
        let gradient_stops: Map<String, Value> = c
            .gradients()
            .into_iter()
            .map(|g| (g.to_owned(), json!(c.gradient_stops(Some(g)).unwrap_or_default())))
            .collect();
        out.insert(
            "kb_lighting".into(),
            json!({
                "effects": effects,
                "off": kb_lighting::OFF,
                "speeds": speeds,
                "directions": directions,
                "thickness": c.thickness(),
                "colour_modes": c.colour_modes(),
                "quicksand_modes": c.quicksand_modes(),
                "gradients": c.gradients(),
                "gradient_stops": gradient_stops,
                "quicksand_scale": c.quicksand_scale(),
            }),
        );
    }
    if let Some(c) = caps.kb_sleep() {
        out.insert(
            "kb_sleep".into(),
            json!({"minutes": c.minutes(), "codes": c.codes(), "offset": c.offset()}),
        );
    }
    if let Some(c) = caps.kb_warning() {
        out.insert("kb_warning".into(), json!({"levels": c.levels()}));
    }
    if let Some(c) = caps.per_key() {
        out.insert(
            "per_key".into(),
            json!({
                "keys": c.keys(),
                "iso": c.key_ids(Some(true)),
                "ansi": c.key_ids(Some(false)),
                "unknown_layout": c.key_ids(None),
                "rows": {"iso": c.layout(Some(true)), "ansi": c.layout(Some(false))},
            }),
        );
    }
    if let Some(c) = caps.pad_lighting() {
        out.insert(
            "pad_lighting".into(),
            json!({
                "zones": c.zones(),
                "shared_zone": c.shared_zone(),
                "effects": c.effects(),
                "speeds": c.speeds(),
                "default_speed": c.default_speed(),
                "directions": c.directions(),
            }),
        );
    }
    if let Some(c) = caps.pad_vibration() {
        out.insert("pad_vibration".into(), json!({"motors": c.motors()}));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::options;
    use crate::capabilities::DeviceCapabilities;
    use crate::registry::Registry;

    fn of(id: &str) -> serde_json::Value {
        let registry = Registry::bundled().unwrap();
        options(&DeviceCapabilities::new(registry.by_id(id).unwrap()).unwrap())
    }

    /// Each model lists its own capabilities' choices only, with its save command.
    #[test]
    fn each_model_has_its_own_choices() {
        let mouse = of("keris-ii-origin");
        assert_eq!(mouse["save_command"], "50 03");
        assert_eq!(
            mouse["led_zones"]["zones"],
            serde_json::json!(["logo", "wheel", "side"])
        );
        assert_eq!(mouse["polling"]["write_hz"], serde_json::json!([125, 250, 500, 1000]));
        assert!(mouse.get("kb_lighting").is_none());
        let keyboard = of("falchion-rx-lp");
        assert_eq!(keyboard["save_command"], "50 55");
        assert_eq!(keyboard["kb_lighting"]["off"], "off");
        assert_eq!(
            keyboard["kb_lighting"]["speeds"]["static"],
            serde_json::json!(["none"]),
            "static: ff only"
        );
        assert!(keyboard.get("dpi").is_none());
        assert_eq!(mouse["polling"]["write_codes"], serde_json::json!([0, 1, 2, 3]));
        assert_eq!(keyboard["kb_sleep"]["codes"], serde_json::json!([0, 1, 2, 3, 4, 255]));
        assert_eq!(
            keyboard["kb_lighting"]["gradient_stops"]["red"][0],
            serde_json::json!([14, "ff0029"])
        );
        assert_eq!(
            keyboard["kb_lighting"]["quicksand_scale"].as_array().map(Vec::len),
            Some(6)
        );
        assert_eq!(
            keyboard["per_key"]["rows"]["iso"].as_array().map(Vec::len),
            Some(5),
            "five rows per layout"
        );
        let pad = of("raikiri-ii");
        assert_eq!(pad["save_command"], "52 01");
        let lights = &pad["pad_lighting"];
        assert_eq!(lights["zones"], serde_json::json!(["all", "left", "right", "logo"]));
        assert_eq!(lights["shared_zone"], "all");
        assert_eq!(lights["speeds"], serde_json::json!(["slow", "normal", "fast"]));
        assert_eq!(
            pad["pad_vibration"]["motors"],
            serde_json::json!(["bottom-left", "bottom-right", "top-left", "top-right"])
        );
        let rainbow = lights["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == "rainbow")
            .unwrap();
        assert_eq!(
            rainbow,
            &serde_json::json!({"name": "rainbow", "writable": true, "all_only": true, "direction": true,
                "color": false, "speed": true})
        );
    }
}
