//! A controller's light zones on its page (the Raikiri II's left, right and logo), no GTK: the zone being edited,
//! the edits not sent yet, what Apply writes, the card's summary. The model's pad_lighting capability builds every
//! write and says which effect has a colour, a speed or a direction.
//!
//! The shared zone (`all`) sets every zone at once and has no read of its own: it shows the first zone read. An edit
//! of it replaces the edits of single zones; an edit of a single zone after it is written after it. An edit back to
//! what the zone shows already is dropped.

use squire_core::capabilities::pad_lighting::{PadEffect, PadLighting};
use squire_core::edit::Edit;
use squire_core::settings::{KeyboardSettings, PadLight};

use super::keyboard_logic::capitalize;

/// The card of the lights.
pub const CARD: &str = "pad_light";

/// Light edits not sent yet: (zone, value), in the model's zone order.
pub type Lights = Vec<(String, PadLight)>;

/// The page's key of a zone's change.
pub fn key(zone: &str) -> String {
    format!("light:{zone}")
}

/// The zone of a change's key.
pub fn zone_of(key: &str) -> Option<&str> {
    key.strip_prefix("light:")
}

/// A zone for people.
pub fn zone_name(zone: &str) -> String {
    match zone {
        "all" => "All zones".into(),
        other => capitalize(other),
    }
}

/// A change's title in the apply bar and the failure dialog.
pub fn change_title(zone: &str) -> String {
    format!("Lights: {}", zone_name(zone))
}

/// An effect for people.
pub fn effect_name(effect: &str) -> String {
    match effect {
        "color-cycle" => "Color cycle".into(),
        "battery" => "Battery level".into(),
        e if e.starts_with("0x") => format!("Unknown ({e})"),
        other => capitalize(&other.replace('-', " ")),
    }
}

/// A speed or direction for people.
pub fn choice_name(name: &str) -> String {
    match name {
        "counter-clockwise" => "Counter-clockwise".into(),
        other => capitalize(other),
    }
}

/// The effect named `name`, if the model knows it.
pub fn effect(l: &PadLighting, name: &str) -> Option<PadEffect> {
    l.effects().into_iter().find(|e| e.name == name)
}

/// The effects offered for `zone`: the ones Squire writes (rainbow and comet only for every zone at once); the one
/// shown first if Squire does not write it (it stays shown until another is picked).
pub fn effect_choices(l: &PadLighting, zone: &str, shown: Option<&str>) -> Vec<String> {
    let shared = zone == l.shared_zone();
    let mut out: Vec<String> = l
        .effects()
        .into_iter()
        .filter(|e| e.writable && (shared || !e.all_only))
        .map(|e| e.name)
        .collect();
    if let Some(s) = shown {
        if !out.iter().any(|e| e == s) {
            out.insert(0, s.to_owned());
        }
    }
    out
}

/// Whether Squire can write the effect shown (else only another effect can be picked).
pub fn writable(l: &PadLighting, zone: &str, effect_name: &str) -> bool {
    effect_choices(l, zone, None).iter().any(|e| e == effect_name)
}

/// The zones read, in the model's order.
fn read_zones<'a>(l: &'a PadLighting, k: &KeyboardSettings) -> Vec<&'a str> {
    l.read_zones()
        .into_iter()
        .filter(|z| k.lights.contains_key(*z))
        .collect()
}

/// Whether every zone read shows the same light.
pub fn alike(l: &PadLighting, k: &KeyboardSettings) -> bool {
    let zones = read_zones(l, k);
    let mut lights = zones.iter().filter_map(|z| k.lights.get(*z));
    match lights.next() {
        Some(first) => lights.all(|other| same(l, first, other)),
        None => false,
    }
}

/// The zone the editor shows first: every zone at once while they show the same, else the first zone.
pub fn first_zone(l: &PadLighting, k: &KeyboardSettings) -> String {
    if alike(l, k) || k.lights.is_empty() {
        l.shared_zone().to_owned()
    } else {
        read_zones(l, k)
            .first()
            .map_or_else(|| l.shared_zone().to_owned(), |z| (*z).to_owned())
    }
}

/// Whether two lights look the same: the effect, and what that effect shows (brightness, colour, speed,
/// direction); off shows nothing else.
pub fn same(l: &PadLighting, a: &PadLight, b: &PadLight) -> bool {
    if a.effect != b.effect {
        return false;
    }
    if a.effect == "off" {
        return true;
    }
    let e = effect(l, &a.effect);
    let has = |f: fn(&PadEffect) -> bool| e.as_ref().is_some_and(f);
    a.brightness == b.brightness
        && (!has(|e| e.color) || a.color == b.color)
        && (!has(|e| e.speed) || a.speed == b.speed)
        && (!has(|e| e.direction) || a.direction == b.direction)
}

/// What `zone` shows: its edit, else the edit of every zone at once, else what was read. The shared zone shows the
/// first zone read. `None`: not read.
pub fn shown(l: &PadLighting, k: &KeyboardSettings, pending: &Lights, zone: &str) -> Option<PadLight> {
    let edited = |z: &str| pending.iter().find(|(p, _)| p == z).map(|(_, v)| v.clone());
    let shared = l.shared_zone();
    if let Some(v) = edited(zone) {
        return Some(v);
    }
    if zone == shared {
        return read_zones(l, k).first().and_then(|z| k.lights.get(*z).cloned());
    }
    edited(shared).or_else(|| k.lights.get(zone).cloned())
}

/// The lights as they will be after Apply.
pub fn preview(l: &PadLighting, k: &mut KeyboardSettings, pending: &Lights) {
    for zone in l.read_zones() {
        if let Some(v) = shown(l, k, pending, zone) {
            k.lights.insert(zone.to_owned(), v);
        }
    }
}

/// An edit of `zone`. A new effect keeps brightness and colour (full brightness after off), gets the first
/// direction if it has one and the shown direction is none of the model's, and the default speed if the shown
/// speed is none of the model's. `Err`: not read, or the core refuses the value.
pub fn edit(
    l: &PadLighting,
    k: &KeyboardSettings,
    pending: &mut Lights,
    zone: &str,
    change: impl FnOnce(&mut PadLight),
) -> Result<(), String> {
    let mut v = shown(l, k, pending, zone).ok_or("the lights were not read")?;
    let before = v.effect.clone();
    change(&mut v);
    if v.effect != before {
        if before == "off" && v.brightness == 0 {
            v.brightness = 100;
        }
        if !l.directions().contains(&v.direction.as_str()) {
            v.direction = l.directions().first().map_or_else(String::new, |d| (*d).to_owned());
        }
        if !l.speeds().contains(&v.speed.as_str()) {
            v.speed = l.default_speed().to_owned();
        }
    }
    v.random = false; // never written
    if let Edit::PadLight {
        zone,
        effect,
        brightness,
        color,
        speed,
        direction,
    } = edit_of(l, zone, &v)
    {
        l.command(
            &zone,
            &effect,
            brightness,
            &color,
            speed.as_deref(),
            direction.as_deref(),
        )
        .map_err(|e| e.0)?;
    }
    let shared = l.shared_zone();
    if zone == shared {
        pending.clear();
        let zones = read_zones(l, k);
        let unchanged = !zones.is_empty() && zones.iter().all(|z| k.lights.get(*z).is_some_and(|r| same(l, r, &v)));
        if !unchanged {
            pending.push((zone.to_owned(), v));
        }
        return Ok(());
    }
    pending.retain(|(z, _)| z != zone);
    let base = shown(l, k, pending, zone);
    if !base.is_some_and(|b| same(l, &b, &v)) {
        pending.push((zone.to_owned(), v));
    }
    let order = l.zones();
    pending.sort_by_key(|(z, _)| order.iter().position(|o| o == z));
    Ok(())
}

/// The edit the core writes for `zone`: the speed if it is one of the model's, the direction only for an effect
/// with one.
pub fn edit_of(l: &PadLighting, zone: &str, v: &PadLight) -> Edit {
    let directed = effect(l, &v.effect).is_some_and(|e| e.direction);
    Edit::PadLight {
        zone: zone.to_owned(),
        effect: v.effect.clone(),
        brightness: v.brightness.into(),
        color: v.color.clone(),
        speed: l.speeds().contains(&v.speed.as_str()).then(|| v.speed.clone()),
        direction: directed.then(|| v.direction.clone()),
    }
}

/// A written change becomes the value read: every zone for the shared one.
pub fn accept(l: &PadLighting, k: &mut KeyboardSettings, zone: &str, v: &PadLight) {
    let zones: Vec<&str> = if zone == l.shared_zone() {
        l.read_zones()
    } else {
        vec![zone]
    };
    for z in zones {
        k.lights.insert(z.to_owned(), v.clone());
    }
}

/// One light for people: "Static · 100 %", "Off".
pub fn light_text(v: &PadLight) -> String {
    if v.effect == "off" {
        "Off".into()
    } else {
        format!("{} · {} %", effect_name(&v.effect), v.brightness)
    }
}

/// The card's value: the light every zone shows, or that they differ.
pub fn summary(l: &PadLighting, k: &KeyboardSettings) -> String {
    let zones = read_zones(l, k);
    match zones.first().and_then(|z| k.lights.get(*z)) {
        None => "not read".into(),
        Some(first) if alike(l, k) => light_text(first),
        Some(_) => "Different per zone".into(),
    }
}

/// The text below the zone row.
pub fn zone_note(l: &PadLighting, k: &KeyboardSettings, zone: &str) -> String {
    let all_only: Vec<String> = l
        .effects()
        .into_iter()
        .filter(|e| e.writable && e.all_only)
        .map(|e| effect_name(&e.name))
        .collect();
    let only = if all_only.is_empty() {
        String::new()
    } else {
        format!(" {} only for all zones.", all_only.join(" and "))
    };
    if zone == l.shared_zone() && !alike(l, k) && !k.lights.is_empty() {
        format!("The zones differ now: Apply sets all of them alike.{only}")
    } else {
        only.trim_start().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core;

    /// The Raikiri II's lights as #101 read them before his first write: every zone static blue at 50 %.
    fn pad() -> (&'static PadLighting, KeyboardSettings) {
        let l = core::sessions()
            .allowlist()
            .capabilities("raikiri-ii")
            .and_then(|c| c.pad_lighting())
            .expect("the Raikiri's lights");
        let sessions = core::sessions();
        let device = sessions.registry().by_id("raikiri-ii").unwrap();
        let mut s = squire_core::settings::Settings::new(device.kind(), device.name(), "dongle");
        let caps = sessions.allowlist().capabilities("raikiri-ii").unwrap();
        for (read, zone) in [("lighting_left", 1u8), ("lighting_right", 2), ("lighting_logo", 3)] {
            let mut reply = vec![0x12, 0x03, zone, 0x00, 0x00, 50, 0, 0, 0xff, 0, 0, 0x2d];
            reply.resize(63, 0);
            caps.parse(&mut s, read, &reply);
        }
        (l, s.keyboard().unwrap().clone())
    }

    /// Every zone alike: the editor starts on all zones, the card names the light.
    #[test]
    fn alike_zones_start_on_all_zones() {
        let (l, k) = pad();
        assert!(alike(l, &k));
        assert_eq!(first_zone(l, &k), "all");
        assert_eq!(summary(l, &k), "Static · 50 %");
        let shown = shown(l, &k, &Lights::new(), "all").unwrap();
        assert_eq!((shown.effect.as_str(), shown.color.as_str()), ("static", "#0000ff"));
        assert_eq!(zone_note(l, &k, "all"), "Rainbow and Comet only for all zones.");
    }

    /// Rainbow and comet only for all zones; battery (not writable) is shown first when a zone shows it.
    #[test]
    fn effects_per_zone() {
        let (l, _) = pad();
        assert_eq!(
            effect_choices(l, "all", Some("static")),
            [
                "static",
                "breathing",
                "color-cycle",
                "rainbow",
                "reactive",
                "comet",
                "off"
            ]
        );
        assert_eq!(
            effect_choices(l, "left", Some("battery")),
            ["battery", "static", "breathing", "color-cycle", "reactive", "off"]
        );
        assert!(!writable(l, "left", "battery") && !writable(l, "left", "rainbow"));
        assert_eq!(effect_name("color-cycle"), "Color cycle");
        assert_eq!(effect_name("0x07"), "Unknown (0x07)");
    }

    /// #101's three writes as the window makes them: the logo alone, then every zone breathing, then a rainbow.
    #[test]
    fn edits_build_the_writes_101_confirmed() {
        let (l, mut k) = pad();
        let mut p = Lights::new();
        edit(l, &k, &mut p, "logo", |v| {
            v.brightness = 100;
            v.color = "#ff0000".into();
        })
        .unwrap();
        assert_eq!(p.len(), 1);
        let packet = |p: &Lights, i: usize| {
            let Edit::PadLight {
                zone,
                effect,
                brightness,
                color,
                speed,
                direction,
            } = edit_of(l, &p[i].0, &p[i].1)
            else {
                unreachable!()
            };
            squire_core::hex::format(
                &l.command(
                    &zone,
                    &effect,
                    brightness,
                    &color,
                    speed.as_deref(),
                    direction.as_deref(),
                )
                .unwrap(),
            )
        };
        assert_eq!(packet(&p, 0), "51 04 03 00 00 64 ff 00 00 00 00 2d");
        accept(l, &mut k, "logo", &p[0].1);
        p.clear();
        assert!(!alike(l, &k));
        assert_eq!(summary(l, &k), "Different per zone");
        assert_eq!(first_zone(l, &k), "left");

        edit(l, &k, &mut p, "all", |v| {
            v.effect = "breathing".into();
            v.color = "#0000ff".into();
            v.speed = "fast".into();
        })
        .unwrap();
        assert_eq!(packet(&p, 0), "51 04 00 00 01 32 00 00 ff 00 00 14");
        edit(l, &k, &mut p, "all", |v| {
            v.effect = "rainbow".into();
            v.brightness = 100;
            v.color = "#ffffff".into();
            v.direction = "counter-clockwise".into();
            v.speed = "normal".into();
        })
        .unwrap();
        assert_eq!(p.len(), 1, "one edit of all zones");
        assert_eq!(packet(&p, 0), "51 04 00 00 03 64 ff ff ff 01 00 2d");
        let mut after = k.clone();
        preview(l, &mut after, &p);
        assert_eq!(summary(l, &after), "Rainbow · 100 %");
    }

    /// A zone edited after all zones is written after it; an edit back to what a zone shows is dropped; rainbow is
    /// refused for one zone; editing all zones drops the single zones' edits.
    #[test]
    fn pending_order_and_drops() {
        let (l, k) = pad();
        let mut p = Lights::new();
        edit(l, &k, &mut p, "right", |v| v.effect = "reactive".into()).unwrap();
        edit(l, &k, &mut p, "all", |v| v.color = "#00ff00".into()).unwrap();
        assert_eq!(p.len(), 1, "all zones replace the single zone's edit");
        edit(l, &k, &mut p, "left", |v| v.effect = "off".into()).unwrap();
        let zones: Vec<&str> = p.iter().map(|(z, _)| z.as_str()).collect();
        assert_eq!(zones, ["all", "left"]);
        assert_eq!(
            shown(l, &k, &p, "right").unwrap().color,
            "#00ff00",
            "all zones cover the right one"
        );
        edit(l, &k, &mut p, "left", |v| v.effect = "static".into()).unwrap();
        assert_eq!(p.len(), 1, "left back to what all zones set");
        assert!(edit(l, &k, &mut p, "left", |v| v.effect = "rainbow".into()).is_err());
        edit(l, &k, &mut p, "all", |v| v.color = "#0000ff".into()).unwrap();
        assert!(p.is_empty(), "back to what every zone shows");
        assert_eq!(key("left"), "light:left");
        assert_eq!(zone_of("light:left"), Some("left"));
        assert_eq!(change_title("all"), "Lights: All zones");
    }
}
