//! Per-key setups ("key presets"): the keyboard cannot store per-key colours, so Squire keeps them in its own
//! file (keyboard-keys.json; reading and writing it is the caller's). Built-in presets are generated per layout
//! (ISO / ANSI) from the key ids.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::capabilities::per_key::{KeyColours, PerKey};
use crate::capabilities::Refused;
use crate::text;

/// Version of the presets file.
pub const KEY_PRESETS_VERSION: u64 = 1;

/// Key id -> `#rrggbb`.
pub type KeyPreset = BTreeMap<u8, String>;

/// Key groups the built-in presets colour. Key id = column * 8 + row (columns 0..14, rows 1..5).
const WASD: &[u8] = &[0x12, 0x0b, 0x13, 0x1b];
const ARROWS: &[u8] = &[0x6c, 0x65, 0x6d, 0x75];
/// Ins, Del, PgUp, PgDn.
const NAV: &[u8] = &[0x71, 0x72, 0x73, 0x74];
/// F and J.
const HOME: &[u8] = &[0x23, 0x3b];
/// Space, left Shift, left Ctrl.
const GAME_MODS: &[u8] = &[0x35, 0x04, 0x05];
/// Esc, Tab, Caps, Shift, Ctrl, Win, Alt, Space, Alt, Fn, Ctrl, Backspace, Enter, ANSI backslash, right Shift.
const MODIFIERS: &[u8] = &[
    0x01, 0x02, 0x03, 0x04, 0x05, 0x0d, 0x15, 0x35, 0x4d, 0x55, 0x5d, 0x69, 0x6b, 0x6a, 0x64,
];

/// The colour of a hue (0..1) at full saturation and value; halves round up.
fn hue(h: f64) -> String {
    let h = h.rem_euclid(1.0);
    let i = (h * 6.0) as i64;
    let f = h * 6.0 - i as f64;
    let (q, t) = (1.0 - f, f);
    let (r, g, b) = match i % 6 {
        0 => (1.0, t, 0.0),
        1 => (q, 1.0, 0.0),
        2 => (0.0, 1.0, t),
        3 => (0.0, q, 1.0),
        4 => (t, 0.0, 1.0),
        _ => (1.0, 0.0, q),
    };
    let c = |x: f64| (x * 255.0 + 0.5) as u8;
    format!("#{:02x}{:02x}{:02x}", c(r), c(g), c(b))
}

/// `a` blended towards `b` by `t` (0..1); halves round up.
fn blend(a: &str, b: &str, t: f64) -> String {
    let (a, b) = (text::rgb_bytes(a), text::rgb_bytes(b));
    let mix = |i: usize| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t + 0.5) as u8;
    format!("#{:02x}{:02x}{:02x}", mix(0), mix(1), mix(2))
}

/// The built-in presets for the keys of a layout, in the order they are offered. Colours, not brightness: the
/// keyboard has no brightness in per-key mode, so dimmed keys are dark colours.
pub fn builtin_key_presets(per_key: &PerKey, iso: Option<bool>) -> Vec<(String, KeyPreset)> {
    let ids = per_key.key_ids(iso);
    let all = |colour: &str| -> KeyPreset { ids.iter().map(|&k| (k, colour.to_owned())).collect() };
    let on = |group: &[u8], colour: &str, mut base: KeyPreset| {
        for k in &ids {
            if group.contains(k) {
                base.insert(*k, colour.to_owned());
            }
        }
        base
    };
    let each = |f: &dyn Fn(u8) -> String| -> KeyPreset { ids.iter().map(|&k| (k, f(k))).collect() };
    let gaming = on(
        GAME_MODS,
        "#ff8000",
        on(ARROWS, "#ff0000", on(WASD, "#ff0000", all("#202020"))),
    );
    let modifiers = on(
        ARROWS,
        "#0000ff",
        on(NAV, "#0000ff", on(MODIFIERS, "#0000ff", all("#ffffff"))),
    );
    vec![
        ("Fixed rainbow".into(), each(&|k| hue(f64::from(k / 8) / 15.0))),
        ("Gaming".into(), gaming),
        ("Typing".into(), on(HOME, "#0000ff", all("#ff8c00"))),
        ("Modifiers".into(), modifiers),
        (
            "Ocean".into(),
            each(&|k| blend("#0030ff", "#00ffc8", (f64::from(k % 8) - 1.0) / 4.0)),
        ),
        (
            "Fixed sunset".into(),
            each(&|k| blend("#ff7a00", "#8a00ff", f64::from(k / 8) / 14.0)),
        ),
    ]
}

/// The presets in a presets file: name -> keys. Broken or missing entries are skipped, a broken file reads as
/// empty (`None`: no file).
pub fn key_presets(file: Option<&str>, per_key: &PerKey) -> BTreeMap<String, KeyPreset> {
    let mut presets = BTreeMap::new();
    let Some(stored) = file
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| v.get("presets").cloned())
    else {
        return presets;
    };
    for (name, entry) in stored.as_object().into_iter().flatten() {
        let Some(keys) = entry.get("keys").and_then(Value::as_object) else {
            continue;
        };
        let parsed: Option<KeyPreset> = keys
            .iter()
            .map(|(k, v)| {
                let key = u8::try_from(text::hex_int(k)?).ok()?;
                let colour = text::rgb(Some(v.as_str()?), "colour").ok()?;
                Some((key, colour))
            })
            .collect();
        let Some(parsed) = parsed else { continue };
        if !name.trim().is_empty() && parsed.keys().all(|k| per_key.keys().contains(k)) {
            presets.insert(name.clone(), parsed);
        }
    }
    presets
}

/// The presets file for these presets: names in case-insensitive order, keys in id order.
pub fn key_presets_file(presets: &BTreeMap<String, KeyPreset>) -> String {
    let mut names: Vec<&String> = presets.keys().collect();
    names.sort_by_key(|n| n.to_lowercase());
    let mut stored = Map::new();
    for name in names {
        let keys: Map<String, Value> = presets[name]
            .iter()
            .map(|(k, c)| (format!("{k:02x}"), Value::String(c.clone())))
            .collect();
        stored.insert(name.clone(), json!({"keys": keys}));
    }
    let data = json!({"version": KEY_PRESETS_VERSION, "presets": stored});
    serde_json::to_string_pretty(&data).unwrap_or_default() + "\n"
}

/// Store (or replace) a named per-key setup in the presets file `file` (`None`: no file yet); returns the new file
/// text. Only Squire's file changes, never the keyboard.
pub fn save_key_preset(
    file: Option<&str>,
    name: &str,
    keys: &BTreeMap<u8, String>,
    per_key: &PerKey,
) -> Result<String, Refused> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Refused("a preset needs a name".into()));
    }
    let folded = name.to_lowercase();
    if builtin_key_presets(per_key, None)
        .iter()
        .any(|(n, _)| n.to_lowercase() == folded)
    {
        return Err(Refused(format!(
            "{} is a Squire default preset: choose another name",
            text::quote(name)
        )));
    }
    let keys = keys
        .iter()
        .map(|(k, c)| Ok((*k, text::rgb(Some(c), "colour")?)))
        .collect::<Result<KeyPreset, String>>()?;
    if keys.is_empty() || keys.keys().any(|k| !per_key.keys().contains(k)) {
        return Err(Refused("a preset needs at least one key, all within 01..75".into()));
    }
    let mut presets = key_presets(file, per_key);
    presets.insert(name.to_owned(), keys);
    Ok(key_presets_file(&presets))
}

/// Remove a preset; the new file text, or `None` if there was no such preset.
pub fn delete_key_preset(file: Option<&str>, name: &str, per_key: &PerKey) -> Option<String> {
    let mut presets = key_presets(file, per_key);
    presets.remove(name)?;
    Some(key_presets_file(&presets))
}

/// What a preset sends: every key of the layout, keys it does not name black, so the result does not depend on
/// what was lit before.
pub fn key_preset_colours(keys: &KeyPreset, per_key: &PerKey, iso: Option<bool>) -> KeyColours {
    let mut full: KeyColours = per_key.key_ids(iso).into_iter().map(|k| (k, [0, 0, 0])).collect();
    for (k, c) in keys {
        full.insert(*k, text::rgb_bytes(c));
    }
    full
}

/// `--set-kb-keys`: `@NAME` is a stored or built-in preset (all keys, unnamed ones black), anything else
/// `PerKey::keys_value`.
pub fn keyboard_keys_spec(
    spec: &str,
    per_key: &PerKey,
    iso: Option<bool>,
    file: Option<&str>,
) -> Result<KeyColours, Refused> {
    let Some(name) = spec.strip_prefix('@') else {
        return per_key.keys_value(spec);
    };
    let builtin = builtin_key_presets(per_key, iso);
    let preset = builtin
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, k)| k.clone())
        .or_else(|| key_presets(file, per_key).remove(name))
        .ok_or_else(|| Refused(format!("no key preset {} (see --kb-presets)", text::quote(name))))?;
    Ok(key_preset_colours(&preset, per_key, iso))
}
