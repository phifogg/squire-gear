//! A controller's vibration card, no toolkit: the strength of each motor (0-100 %), the motors changed kept
//! pending together and written as one `Edit::PadVibration` (one write per motor, read back, saved with the
//! controller's other changes).

use std::collections::BTreeMap;

use squire_core::capabilities::pad_vibration::PadVibration;
use squire_core::edit::Edit;
use squire_core::settings::KeyboardSettings;

use super::keyboard_logic::capitalize;

/// The card's zone name.
pub const CARD: &str = "pad_vibration";
/// The change's key in Apply's list.
pub const KEY: &str = "vibration";
/// Motor name -> strength in %: the motors changed.
pub type Levels = BTreeMap<String, u8>;

/// The motors as the editor lists them: left before right, top before bottom (as Gear Link groups them), any
/// other motor after them in devices.json's order.
pub fn motors(v: &PadVibration) -> Vec<&str> {
    let all = v.motors();
    let mut out: Vec<&str> = ["top-left", "bottom-left", "top-right", "bottom-right"]
        .into_iter()
        .filter(|m| all.contains(m))
        .collect();
    let rest: Vec<&str> = all.iter().copied().filter(|m| !out.contains(m)).collect();
    out.extend(rest);
    out
}

/// A motor for people: `top-left` -> "Top left".
pub fn motor_name(motor: &str) -> String {
    capitalize(&motor.replace('-', " "))
}

/// What motor `motor` shows: its edit, else what was read.
pub fn level(k: &KeyboardSettings, pending: Option<&Levels>, motor: &str) -> Option<u8> {
    pending
        .and_then(|p| p.get(motor).copied())
        .or_else(|| k.vibration.get(motor).copied())
}

/// An edit of one motor; it is dropped when it is back to what was read, and the pending levels with it when none
/// is left. `Err`: not read, or the core refuses the value.
pub fn edit(
    v: &PadVibration,
    k: &KeyboardSettings,
    pending: &mut Option<Levels>,
    motor: &str,
    percent: u8,
) -> Result<(), String> {
    let read = *k.vibration.get(motor).ok_or("the vibration was not read")?;
    v.command(motor, i64::from(percent)).map_err(|e| e.to_string())?;
    let mut levels = pending.take().unwrap_or_default();
    if percent == read {
        levels.remove(motor);
    } else {
        levels.insert(motor.to_owned(), percent);
    }
    *pending = (!levels.is_empty()).then_some(levels);
    Ok(())
}

/// The settings with the pending levels, as they will be after Apply.
pub fn preview(k: &mut KeyboardSettings, pending: Option<&Levels>) {
    for (motor, percent) in pending.into_iter().flatten() {
        k.vibration.insert(motor.clone(), *percent);
    }
}

/// The card's text: one strength for every motor, or that they differ.
pub fn summary(k: &KeyboardSettings) -> String {
    let mut levels = k.vibration.values();
    match levels.next() {
        None => "not read".into(),
        Some(first) if levels.all(|l| l == first) => format!("{first} % each motor"),
        Some(_) => "Different per motor".into(),
    }
}

/// The edit the core writes.
pub fn edit_of(levels: &Levels) -> Edit {
    Edit::PadVibration {
        levels: levels.iter().map(|(m, l)| (m.clone(), i64::from(*l))).collect(),
    }
}

/// Written: the levels become the values read.
pub fn accept(k: &mut KeyboardSettings, levels: &Levels) {
    preview(k, Some(levels));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::keyboard_logic::KbCaps;

    fn read() -> KeyboardSettings {
        let mut k = KeyboardSettings::new("ROG Raikiri II Xbox Wireless", "dongle");
        k.status = "ok".into();
        for (m, l) in [
            ("bottom-left", 80),
            ("bottom-right", 80),
            ("top-left", 80),
            ("top-right", 80),
        ] {
            k.vibration.insert(m.into(), l);
        }
        k
    }

    /// The editor's order (left first, top before bottom), the names, the card's text.
    #[test]
    fn motors_names_and_summary() {
        let v = KbCaps::of("raikiri-ii").unwrap().pad_vibration().unwrap();
        assert_eq!(motors(v), ["top-left", "bottom-left", "top-right", "bottom-right"]);
        assert_eq!(motor_name("bottom-right"), "Bottom right");
        let mut k = read();
        assert_eq!(summary(&k), "80 % each motor");
        k.vibration.insert("top-left".into(), 50);
        assert_eq!(summary(&k), "Different per motor");
        assert_eq!(summary(&KeyboardSettings::new("x", "dongle")), "not read");
    }

    /// Edits keep only the motors changed, drop one set back, refuse more than 100 %; the edit the core writes
    /// sends one packet per motor changed (the bytes #101 confirmed).
    #[test]
    fn edits_keep_the_motors_changed() {
        let caps = KbCaps::of("raikiri-ii").unwrap();
        let v = caps.pad_vibration().unwrap();
        let k = read();
        let mut pending = None;
        edit(v, &k, &mut pending, "bottom-left", 20).unwrap();
        edit(v, &k, &mut pending, "top-right", 50).unwrap();
        assert!(edit(v, &k, &mut pending, "top-right", 101).is_err());
        assert_eq!(level(&k, pending.as_ref(), "top-right"), Some(50));
        assert_eq!(level(&k, pending.as_ref(), "top-left"), Some(80));
        let all = crate::core::sessions().allowlist().capabilities("raikiri-ii").unwrap();
        let change = edit_of(pending.as_ref().unwrap()).change(all).unwrap();
        let bytes: Vec<String> = change
            .fixed_commands()
            .unwrap()
            .iter()
            .map(|c| squire_core::hex::format(c))
            .collect();
        assert_eq!(bytes, ["51 03 00 00 14", "51 03 03 00 32"]);
        edit(v, &k, &mut pending, "bottom-left", 80).unwrap();
        edit(v, &k, &mut pending, "top-right", 80).unwrap();
        assert_eq!(pending, None, "both back to what was read");
        let mut unread = KeyboardSettings::new("x", "dongle");
        assert!(edit(v, &unread, &mut pending, "top-left", 50).is_err());
        let mut levels = Levels::new();
        levels.insert("top-left".into(), 30);
        accept(&mut unread, &levels);
        assert_eq!(unread.vibration["top-left"], 30);
    }

    /// Apply's order: power, the lights, then the vibration; all of them saved (the last carries the save); the
    /// card and the preview show the edit.
    #[test]
    fn vibration_comes_after_power_and_lights() {
        use crate::pages::keyboard_logic::{change_title, preview, zone_summary, Pending};
        let mut pending = Pending {
            power: Some((Some(5), 30)),
            vibration: Some(Levels::from([("top-left".to_owned(), 50)])),
            ..Pending::default()
        };
        pending.lights.push((
            "logo".into(),
            squire_core::settings::PadLight {
                effect: "static".into(),
                brightness: 100,
                color: "#ff0000".into(),
                direction: "clockwise".into(),
                random: false,
                speed: "normal".into(),
            },
        ));
        assert_eq!(pending.changes(), ["power", "light:logo", KEY]);
        assert_eq!(pending.saved_changes(), pending.changes());
        assert_eq!(change_title(KEY), "Vibration");
        let caps = KbCaps::of("raikiri-ii").unwrap();
        assert!(matches!(pending.edit_of(&caps, KEY), Some(Edit::PadVibration { .. })));
        let (p, _) = preview(&read(), &pending, None);
        assert_eq!(p.vibration["top-left"], 50);
        assert_eq!(zone_summary(&p, CARD, None), "Different per motor");
    }
}
