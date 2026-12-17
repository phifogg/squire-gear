//! Top view of the keyboard (own neutral artwork, no ASUS marks): key rows per layout, the lighting glow, per-key
//! colours and the key under a click. A 65 % low-profile board, 16 units wide; the key ids per row come from the
//! model's per_key capability.

use std::fmt::Write as _;

use squire_core::capabilities::kb_lighting::LightingValue;
use squire_core::settings::KeyboardSettings;

use crate::pages::keyboard_logic::{same_effect, KbCaps, Keys, COLOURLESS, GRADIENT_EFFECTS, OFF};

/// Pixels per key unit, gap between keys, frame around the keys.
pub const KB_UNIT: f64 = 36.0;
const KB_GAP: f64 = 4.0;
/// Frame around the keys.
pub const KB_PAD: f64 = 18.0;
/// Drawing size.
pub const KB_W: i32 = (16.0 * KB_UNIT + 2.0 * KB_PAD) as i32;
/// Drawing height.
pub const KB_H: i32 = (5.0 * KB_UNIT + 2.0 * KB_PAD) as i32;

type Row = Vec<(&'static str, f64)>;

fn ones(chars: &'static str) -> impl Iterator<Item = (&'static str, f64)> {
    // each character its own key, one unit wide
    chars
        .char_indices()
        .map(move |(i, c)| (&chars[i..i + c.len_utf8()], 1.0))
}

fn row0() -> Row {
    let mut r: Row = vec![("Esc", 1.0)];
    r.extend(ones("1234567890'^"));
    r.extend([("⌫", 2.0), ("Ins", 1.0)]);
    r
}

fn row4() -> Row {
    vec![
        ("Ctrl", 1.25),
        ("❖", 1.25),
        ("Alt", 1.25),
        ("", 6.25),
        ("Alt", 1.0),
        ("Fn", 1.0),
        ("Ctrl", 1.0),
        ("←", 1.0),
        ("↓", 1.0),
        ("→", 1.0),
    ]
}

/// Rows as (legend, width in units); "" = a key without a legend. ISO rows follow the CH-DE layout (12 12 id 25);
/// ANSI rows are the US shape. The ISO Enter spans rows 2 and 3.
pub fn rows(iso: bool) -> Vec<Row> {
    if iso {
        let mut r1: Row = vec![("Tab", 1.5)];
        r1.extend(ones("QWERTZUIOPü¨"));
        r1.extend([("ISO-ENTER", 1.5), ("Del", 1.0)]);
        let mut r2: Row = vec![("Caps", 1.75)];
        r2.extend(ones("ASDFGHJKLöä$"));
        r2.extend([("ISO-ENTER-LOW", 1.25), ("PgUp", 1.0)]);
        let mut r3: Row = vec![("⇧", 1.25), ("<", 1.0)];
        r3.extend(ones("YXCVBNM,.-"));
        r3.extend([("⇧", 1.75), ("↑", 1.0), ("PgDn", 1.0)]);
        vec![row0(), r1, r2, r3, row4()]
    } else {
        let mut r0: Row = vec![("Esc", 1.0)];
        r0.extend(ones("1234567890-="));
        r0.extend([("⌫", 2.0), ("Ins", 1.0)]);
        let mut r1: Row = vec![("Tab", 1.5)];
        r1.extend(ones("QWERTYUIOP[]"));
        r1.extend([("\\", 1.5), ("Del", 1.0)]);
        let mut r2: Row = vec![("Caps", 1.75)];
        r2.extend(ones("ASDFGHJKL;'"));
        r2.extend([("Enter", 2.25), ("PgUp", 1.0)]);
        let mut r3: Row = vec![("⇧", 2.25)];
        r3.extend(ones("ZXCVBNM,./"));
        r3.extend([("⇧", 1.75), ("↑", 1.0), ("PgDn", 1.0)]);
        vec![r0, r1, r2, r3, row4()]
    }
}

fn iso(k: &KeyboardSettings) -> bool {
    k.iso != Some(false)
}

fn ids(caps: &KbCaps, k: &KeyboardSettings) -> Vec<Vec<u8>> {
    caps.per_key().map(|p| p.layout(Some(iso(k)))).unwrap_or_default()
}

/// Fill and opacity of the glow under the keys. The keyboard cannot report its colour: with `light` (what Squire
/// saved, or an edit not sent yet) the glow shows it, otherwise a lit effect is a neutral glow.
pub fn glow(k: &KeyboardSettings, light: Option<&LightingValue>) -> (String, f64) {
    if matches!(k.light_mode.as_deref(), None | Some("off")) {
        return ("none".into(), 0.0);
    }
    match light {
        Some(l) if same_effect(Some(l), k.light_mode.as_deref()) => {
            if l.brightness == 0 || l.effect == OFF {
                return ("none".into(), 0.0);
            }
            let opacity = ((0.2 + f64::from(l.brightness) / 100.0 * 0.4) * 100.0).round() / 100.0;
            if COLOURLESS.contains(&l.effect.as_str()) {
                ("url(#kb-cycle)".into(), opacity)
            } else {
                (l.color.clone().unwrap_or_else(|| "#ffffff".into()), opacity)
            }
        }
        _ => ("#cfd6e0".into(), 0.22),
    }
}

/// Colour stops for the glow of an effect without one colour: the gradient sent (rainbow, ripple), quicksand's
/// scale, or a plain spectrum (colour cycle). A leftward direction mirrors the gradient.
pub fn gradient_stops(caps: &KbCaps, light: Option<&LightingValue>) -> Vec<(f64, String)> {
    let lighting = caps.lighting();
    match (light, lighting) {
        (Some(l), Some(lighting)) if GRADIENT_EFFECTS.contains(&l.effect.as_str()) => {
            let gradient = lighting
                .gradient_stops(l.gradient.as_deref())
                .or_else(|_| lighting.gradient_stops(Some("spectrum")))
                .unwrap_or_default();
            let mut stops: Vec<(f64, String)> = gradient
                .into_iter()
                .map(|(pos, rgb)| (f64::from(pos) / 100.0, format!("#{rgb}")))
                .collect();
            let direction = match l.direction.as_deref() {
                Some("left-to-right") => Some("right"),
                Some("right-to-left") => Some("left"),
                other => other,
            };
            if matches!(direction, Some("left" | "up-left" | "down-left")) {
                stops = stops
                    .into_iter()
                    .rev()
                    .map(|(pos, c)| (((1.0 - pos) * 100.0).round() / 100.0, c))
                    .collect();
            }
            stops
        }
        (Some(l), Some(lighting)) if l.effect == "quicksand" => {
            let scale = lighting.quicksand_scale();
            let last = scale.len().saturating_sub(1).max(1) as f64;
            scale
                .iter()
                .enumerate()
                .map(|(i, rgb)| (((i as f64 / last) * 100.0).round() / 100.0, format!("#{rgb}")))
                .collect()
        }
        _ => vec![
            (0.0, "#ff5a5a".into()),
            (0.5, "#3ccf7a".into()),
            (1.0, "#3d8bff".into()),
        ],
    }
}

/// (key attribute, legend class) for a key lit in `color` by per-key colours; black or none is an unlit key.
pub fn key_style(color: Option<&str>) -> (String, &'static str) {
    let Some(rgb) = color.filter(|c| *c != "#000000").and_then(hex_bytes) else {
        return (String::new(), "");
    };
    let luma = 0.299 * f64::from(rgb[0]) + 0.587 * f64::from(rgb[1]) + 0.114 * f64::from(rgb[2]);
    let class = if luma > 140.0 { " on-light" } else { " on-color" };
    (format!(r#" style="fill:{}""#, color.unwrap_or_default()), class)
}

fn hex_bytes(color: &str) -> Option<Vec<u8>> {
    let c = color.trim_start_matches('#');
    (c.len() == 6)
        .then(|| {
            (0..3)
                .map(|i| u8::from_str_radix(&c[2 * i..2 * i + 2], 16).ok())
                .collect()
        })
        .flatten()
}

/// The key id under (x, y) in drawing coordinates, or `None` between keys.
pub fn key_at(caps: &KbCaps, k: &KeyboardSettings, x: f64, y: f64) -> Option<u8> {
    let (rows, ids) = (rows(iso(k)), ids(caps, k));
    let r = ((y - KB_PAD) / KB_UNIT).floor();
    if r < 0.0 || r as usize >= rows.len() || (y - KB_PAD) - r * KB_UNIT > KB_UNIT - KB_GAP {
        return None;
    }
    let r = r as usize;
    let mut left = KB_PAD;
    for (i, (_, width)) in rows[r].iter().enumerate() {
        if left <= x && x < left + width * KB_UNIT - KB_GAP {
            return ids.get(r)?.get(i).copied();
        }
        left += width * KB_UNIT;
    }
    None
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Top view of the keyboard, glowing in the lighting colour when Squire knows it, or with each key in its own
/// colour (`keys`: per-key colours).
pub fn keyboard_svg(caps: &KbCaps, k: &KeyboardSettings, light: Option<&LightingValue>, keys: Option<&Keys>) -> String {
    let (rows, ids) = (rows(iso(k)), ids(caps, k));
    let (fill, opacity) = if keys.is_none() {
        glow(k, light)
    } else {
        ("none".into(), 0.0)
    };
    let mut stops = String::new();
    for (pos, color) in gradient_stops(caps, light) {
        let _ = write!(stops, r#"<stop offset="{pos}" stop-color="{color}"/>"#);
    }
    let (u, g, pad) = (KB_UNIT, KB_GAP, KB_PAD);
    let mut shapes = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut x = pad;
        for (i, (legend, width)) in row.iter().enumerate() {
            let (y, w, h) = (pad + r as f64 * u, width * u - g, u - g);
            let id = ids.get(r).and_then(|row| row.get(i));
            let (style, on) = match keys {
                Some(keys) => key_style(id.and_then(|id| keys.get(id)).map(String::as_str)),
                None => (String::new(), ""),
            };
            if *legend == "ISO-ENTER" {
                // one key over two rows: 1.5 units on top, 1.25 below (right-aligned)
                let x2 = x + 0.25 * u;
                let bottom = y + 2.0 * u - g;
                let d = format!(
                    "M{} {y} H{} Q{} {y} {} {} V{} Q{} {bottom} {} {bottom} H{} Q{x2} {bottom} {x2} {} V{} H{} Q{x} {} {x} {} V{} Q{x} {y} {} {y} Z",
                    x + 3.0,
                    x + w - 3.0,
                    x + w,
                    x + w,
                    y + 3.0,
                    bottom - 3.0,
                    x + w,
                    x + w - 3.0,
                    x2 + 3.0,
                    bottom - 3.0,
                    y + h,
                    x + 3.0,
                    y + h,
                    y + h - 3.0,
                    y + 3.0,
                    x + 3.0,
                );
                shapes.push(format!(r#"<path d="{d}" class="key"{style}/>"#));
                shapes.push(format!(
                    r#"<text x="{}" y="{}" class="legend{on}">↵</text>"#,
                    x + w / 2.0 + 4.0,
                    y + u - 2.0
                ));
            } else if *legend != "ISO-ENTER-LOW" {
                shapes.push(format!(
                    r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="4" class="key"{style}/>"#
                ));
                if !legend.is_empty() {
                    let size = if legend.chars().count() > 2 { " small" } else { "" };
                    shapes.push(format!(
                        r#"<text x="{}" y="{}" class="legend{size}{on}">{}</text>"#,
                        x + w / 2.0,
                        y + h / 2.0 + 4.0,
                        escape(legend)
                    ));
                }
            }
            x += width * u;
        }
    }
    let glow = if opacity > 0.0 {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="8" fill="{fill}" opacity="{opacity}" filter="url(#kb-glow)"/>"#,
            pad - 4.0,
            pad - 4.0,
            16.0 * u - g + 8.0,
            5.0 * u - g + 8.0
        )
    } else {
        String::new()
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{KB_W}" height="{KB_H}" viewBox="0 0 {KB_W} {KB_H}">
<defs>
<filter id="kb-glow" x="-10%" y="-20%" width="120%" height="140%"><feGaussianBlur stdDeviation="7"/></filter>
<linearGradient id="kb-cycle" x1="0" y1="0" x2="1" y2="0">{stops}</linearGradient>
<linearGradient id="kb-body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a2f37"/><stop offset="1" stop-color="#1c2026"/></linearGradient>
<style>
.key {{ fill: #14171b; stroke: #3a404a; stroke-width: 1; }}
.legend {{ fill: #9aa3ae; font: 11px sans-serif; text-anchor: middle; }}
.legend.small {{ font-size: 8px; }}
.legend.on-light {{ fill: #1c2026; }}
.legend.on-color {{ fill: #ffffff; }}
</style>
</defs>
<rect x="1" y="1" width="{}" height="{}" rx="12" fill="url(#kb-body)" stroke="#3a404a" stroke-width="1.5"/>
<rect x="5" y="{}" width="4" height="{}" rx="2" fill="#3a404a"/>
{glow}
{}
</svg>"##,
        KB_W - 2,
        KB_H - 2,
        pad + u,
        3.0 * u,
        shapes.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::keyboard_logic::full_keys;

    fn caps() -> KbCaps {
        KbCaps::of("falchion-rx-lp").unwrap()
    }

    fn iso_kb() -> KeyboardSettings {
        let mut k = KeyboardSettings::new("k", "omni");
        k.layout_id = Some(25);
        k.layout = Some("CH-DE".into());
        k.iso = Some(true);
        k.light_mode = Some("starry-night".into());
        k
    }

    #[test]
    fn rows_are_16_units_and_match_the_key_ids() {
        let c = caps();
        for iso in [true, false] {
            let mut k = iso_kb();
            k.iso = Some(iso);
            let ids = ids(&c, &k);
            for (r, row) in rows(iso).iter().enumerate() {
                let units: f64 = row.iter().map(|(_, w)| w).sum();
                assert!((units - 16.0).abs() < 1e-9, "{iso} row {r}: {units}");
                assert_eq!(row.len(), ids[r].len(), "{iso} row {r}");
            }
        }
    }

    #[test]
    fn key_at_matches_the_drawing() {
        let (c, k) = (caps(), iso_kb());
        let at = |col: f64, row: f64| key_at(&c, &k, KB_PAD + col * KB_UNIT + 5.0, KB_PAD + row * KB_UNIT + 5.0);
        assert_eq!(at(0.0, 0.0), Some(0x01)); // Esc
        assert_eq!(at(15.0, 0.0), Some(0x71)); // Insert, top right
        assert_eq!(at(15.0, 4.0), Some(0x75)); // bottom right
        assert_eq!(at(0.0, 4.0), Some(0x05)); // left Ctrl
        assert_eq!(
            key_at(&c, &k, KB_PAD + 13.6 * KB_UNIT, KB_PAD + 1.5 * KB_UNIT),
            Some(0x6B)
        ); // ISO Enter
        assert_eq!(
            key_at(&c, &k, KB_PAD + 14.2 * KB_UNIT, KB_PAD + 2.5 * KB_UNIT),
            Some(0x6B)
        ); // lower half
        assert_eq!(key_at(&c, &k, 2.0, 2.0), None); // frame
        assert_eq!(key_at(&c, &k, KB_PAD + KB_UNIT - 2.0, KB_PAD + 5.0), None); // gap
    }

    #[test]
    fn legends_layouts_and_glow() {
        let c = caps();
        let svg = keyboard_svg(&c, &iso_kb(), None, None);
        for legend in [">Esc<", ">Ins<", ">Del<", ">PgUp<", ">PgDn<", ">&lt;<", ">Z<", ">↵<"] {
            assert!(svg.contains(legend), "{legend}");
        }
        assert!(svg.contains("kb-glow)")); // lit: a neutral glow
        let mut ansi = iso_kb();
        ansi.iso = Some(false);
        let svg = keyboard_svg(&c, &ansi, None, None);
        assert!(svg.contains(">Enter<") && !svg.contains(">&lt;<"));
        let mut dark = iso_kb();
        dark.light_mode = None;
        assert!(!keyboard_svg(&c, &dark, None, None).contains("kb-glow)"));
    }

    #[test]
    fn drawing_with_key_colours() {
        let (c, k) = (caps(), iso_kb());
        let keys = full_keys(
            &c,
            &k,
            &Keys::from([(0x01, "#ff0000".into()), (0x71, "#ffff00".into())]),
        );
        let svg = keyboard_svg(&c, &k, None, Some(&keys));
        assert!(svg.contains(r#"style="fill:#ff0000""#));
        assert!(svg.contains("on-light")); // yellow key: dark legend
        assert!(svg.contains("on-color")); // red key: white legend
        assert!(!svg.contains("kb-glow)")); // no effect glow over per-key colours
        assert_eq!(key_style(Some("#000000")), (String::new(), ""));
    }

    #[test]
    fn glow_shows_a_known_colour_only_for_its_effect() {
        let c = caps();
        let lighting = c.lighting().unwrap();
        let red = squire_core::capabilities::kb_lighting::LightingOptions {
            color: Some("#ff0000".into()),
            ..Default::default()
        };
        let light = lighting.value("static", 100, &red).unwrap();
        let mut k = iso_kb();
        k.light_mode = Some("static".into());
        assert_eq!(glow(&k, Some(&light)), ("#ff0000".into(), 0.6));
        k.light_mode = Some("raindrop".into());
        assert_eq!(glow(&k, Some(&light)), ("#cfd6e0".into(), 0.22)); // stale: neutral
        let sunset = lighting
            .value(
                "rainbow",
                100,
                &squire_core::capabilities::kb_lighting::LightingOptions {
                    gradient: Some("sunset".into()),
                    direction: Some("left".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            gradient_stops(&c, Some(&sunset)),
            [
                (0.0, "#f91d1d".into()),
                (0.43, "#fe3f7d".into()),
                (0.86, "#febe3f".into())
            ]
        );
    }
}
