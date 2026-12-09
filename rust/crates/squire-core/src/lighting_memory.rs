//! The keyboard lighting Squire last saved per profile (keyboard-lighting.json; reading and writing it is the
//! caller's): the keyboard reports only its effect, never colour or brightness, so this is the only way to show
//! them.

use serde_json::{json, Map, Value};

use crate::capabilities::kb_lighting::{effect_read, KbLighting, LightingOptions, LightingValue};

/// Version of the file.
pub const KEYBOARD_LIGHT_FILE_VERSION: u64 = 2;

/// The file's data, migrated: before version 2 Squire sent reactive only at 0f and called it "fast"; Armoury Crate
/// calls 0f "normal". `None` for a file that is not one.
fn data(file: Option<&str>) -> Option<Map<String, Value>> {
    let mut data: Map<String, Value> = serde_json::from_str(file?).ok()?;
    let old = data.get("version").and_then(Value::as_f64).unwrap_or(1.0) < 2.0;
    let profiles = data.get_mut("profiles")?.as_object_mut()?;
    if old {
        for stored in profiles.values_mut() {
            if stored.get("effect") == Some(&json!("reactive")) && stored.get("speed") == Some(&json!("fast")) {
                stored["speed"] = json!("normal");
            }
        }
    }
    Some(data)
}

/// A stored value, normalised again by `value()`; `None` if it is not (or no longer) valid.
fn value_from(stored: &Value, lighting: &KbLighting) -> Option<LightingValue> {
    let effect = stored.get("effect")?.as_str()?;
    let brightness = stored.get("brightness")?.as_i64()?;
    let options: LightingOptions = serde_json::from_value(stored.clone()).ok()?;
    lighting.value(effect, brightness, &options).ok()
}

/// The lighting Squire last saved to this profile, if the keyboard still runs that effect. If the effect differs
/// (changed on the keyboard or in Armoury Crate) the remembered values are stale: `None`.
pub fn remembered(
    file: Option<&str>,
    profile: Option<i64>,
    effect: Option<&str>,
    lighting: &KbLighting,
) -> Option<LightingValue> {
    let (profile, effect) = (profile?, effect?);
    let data = data(file)?;
    let value = value_from(data.get("profiles")?.get(profile.to_string())?, lighting)?;
    (effect_read(&value.effect) == effect).then_some(value)
}

/// The file after remembering `value` for `profile` (a broken or missing file starts over).
pub fn remember(file: Option<&str>, profile: i64, value: &LightingValue) -> String {
    let mut data = data(file).unwrap_or_else(|| {
        let mut fresh = Map::new();
        fresh.insert("profiles".into(), json!({}));
        fresh
    });
    data.insert("version".into(), json!(KEYBOARD_LIGHT_FILE_VERSION));
    if let Some(profiles) = data.get_mut("profiles").and_then(Value::as_object_mut) {
        profiles.insert(profile.to_string(), json!(value));
    }
    serde_json::to_string_pretty(&Value::Object(data)).unwrap_or_default() + "\n"
}
