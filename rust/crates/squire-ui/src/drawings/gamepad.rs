//! Top view of the game controllers that have a drawing (own neutral artwork, no ASUS or Xbox marks: plain buttons,
//! the Squire shield in the middle). No GTK. The light zones are lit as the settings say (left and right: a strip
//! along each grip, logo: the shield); the settings are cards below the drawing, which has no hotspots. The Mac
//! draws the same shapes (ControllerDrawing.swift).

use squire_core::settings::{KeyboardSettings, PadLight};

use super::mouse::SHIELD;

/// Drawing width in px.
pub const GP_W: i32 = 420;
/// Drawing height in px.
pub const GP_H: i32 = 280;
/// Where the drawing's top edge sits on the stage.
pub const GP_Y: i32 = 150;
/// The drawing's alternative text.
pub const ALT: &str = "Top view of the controller";

/// The outline: a symmetric body with two grips.
pub const BODY: &str = "M120 46 C 160 34 260 34 300 46 C 345 52 372 70 384 110 C 396 150 408 210 400 240 \
C 392 268 362 276 344 258 C 326 240 314 212 296 200 C 270 190 150 190 124 200 C 106 212 94 240 76 258 \
C 58 276 28 268 20 240 C 12 210 24 150 36 110 C 48 70 75 52 120 46 Z";

/// The light strip along the left grip; the right one is its mirror image (`x` -> `GP_W - x`).
pub const LEFT_STRIP: &str = "M46 122 C 38 160 34 198 36 230";
/// The light strip along the right grip.
pub const RIGHT_STRIP: &str = "M374 122 C 382 160 386 198 384 230";

/// Whether `model` (devices.json id) has a drawing.
pub fn has(model: &str) -> bool {
    model == "raikiri-ii"
}

/// The drawing of `model` lit as `k` says (its `lights`: the zones as read, or as they will be after Apply), if it
/// has one.
pub fn svg(model: &str, k: &KeyboardSettings) -> Option<String> {
    has(model).then(|| controller_svg(k))
}

/// SVG paint and opacity of a light zone, as the controller would roughly look: off or unread draws nothing, the
/// colour effects their colour, colour cycle and rainbow a gradient, battery green.
pub fn paint(light: Option<&PadLight>, gradient: &str) -> (String, f64) {
    let Some(light) = light else {
        return ("none".into(), 0.0);
    };
    if light.effect == "off" || light.brightness == 0 {
        return ("none".into(), 0.0);
    }
    let opacity = ((0.35 + f64::from(light.brightness.min(100)) / 100.0 * 0.65) * 100.0).round() / 100.0;
    match light.effect.as_str() {
        "color-cycle" | "rainbow" => (format!("url(#{gradient})"), opacity),
        "battery" => ("#3ccf7a".into(), opacity),
        _ => (light.color.clone(), opacity),
    }
}

/// A light strip: a wide blurred glow and the strip itself.
fn strip(path: &str, (paint, opacity): &(String, f64)) -> String {
    format!(
        r##"<path d="{path}" fill="none" stroke="{paint}" stroke-width="12" stroke-linecap="round" opacity="{opacity}" filter="url(#glow)"/>
<path d="{path}" fill="none" stroke="{paint}" stroke-width="4" stroke-linecap="round" opacity="{opacity}"/>"##
    )
}

/// A stick: ring and cap.
fn stick(cx: i32, cy: i32, r: i32) -> String {
    format!(
        r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="#14171b" stroke="#3a404a" stroke-width="1.5"/>
<circle cx="{cx}" cy="{cy}" r="{}" fill="#262b33" stroke="#0f1115" stroke-width="1"/>"##,
        r - 8
    )
}

/// The controller: bumpers, body, the light strips, two sticks, a cross pad, four face buttons, two small buttons,
/// the shield (the logo light).
fn controller_svg(k: &KeyboardSettings) -> String {
    let left_strip = strip(LEFT_STRIP, &paint(k.lights.get("left"), "cycle-v"));
    let right_strip = strip(RIGHT_STRIP, &paint(k.lights.get("right"), "cycle-v"));
    let (logo, logo_o) = paint(k.lights.get("logo"), "cycle");
    let logo_glow = (logo_o * 0.7 * 100.0).round() / 100.0;
    let left = stick(130, 108, 26);
    let right = stick(258, 160, 24);
    let face: String = [(290, 86), (270, 106), (310, 106), (290, 126)]
        .iter()
        .map(|(x, y)| {
            format!(r##"<circle cx="{x}" cy="{y}" r="10" fill="#14171b" stroke="#3a404a" stroke-width="1.2"/>"##)
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{GP_W}" height="{GP_H}" viewBox="0 0 {GP_W} {GP_H}">
<defs>
<filter id="glow" x="-400%" y="-25%" width="900%" height="150%"><feGaussianBlur stdDeviation="6"/></filter>
<filter id="logo-glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="1.6"/></filter>
<linearGradient id="body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a2f37"/><stop offset="1" stop-color="#1c2026"/></linearGradient>
<linearGradient id="cycle" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ff5a5a"/><stop offset="0.5" stop-color="#3ccf7a"/><stop offset="1" stop-color="#3d8bff"/></linearGradient>
<linearGradient id="cycle-v" x1="0" y1="122" x2="0" y2="230" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#ff5a5a"/><stop offset="0.5" stop-color="#3ccf7a"/><stop offset="1" stop-color="#3d8bff"/></linearGradient>
</defs>
<rect x="92" y="30" width="86" height="22" rx="10" fill="#1c2026" stroke="#3a404a" stroke-width="1.2"/>
<rect x="242" y="30" width="86" height="22" rx="10" fill="#1c2026" stroke="#3a404a" stroke-width="1.2"/>
<path d="{BODY}" fill="url(#body)" stroke="#3a404a" stroke-width="1.5"/>
{left_strip}
{right_strip}
{left}
{right}
<rect x="146" y="152" width="44" height="16" rx="4" fill="#14171b" stroke="#3a404a" stroke-width="1.2"/>
<rect x="160" y="138" width="16" height="44" rx="4" fill="#14171b" stroke="#3a404a" stroke-width="1.2"/>
<rect x="161" y="153" width="14" height="14" fill="#14171b"/>
{face}
<rect x="182" y="104" width="16" height="9" rx="4.5" fill="#14171b" stroke="#3a404a" stroke-width="1"/>
<rect x="222" y="104" width="16" height="9" rx="4.5" fill="#14171b" stroke="#3a404a" stroke-width="1"/>
<g transform="translate(198 56) scale(1.5)">
<path d="{SHIELD}" fill="{logo}" opacity="{logo_glow}" filter="url(#logo-glow)"/>
<path d="{SHIELD}" fill="#14171b" fill-rule="evenodd" stroke="#3a404a" stroke-width="0.5"/>
<path d="{SHIELD}" fill="{logo}" fill-rule="evenodd" opacity="{logo_o}"/>
</g>
</svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(effect: &str, brightness: u8, color: &str) -> PadLight {
        PadLight {
            effect: effect.into(),
            brightness,
            color: color.into(),
            direction: "clockwise".into(),
            random: false,
            speed: "normal".into(),
        }
    }

    /// The Raikiri II has a drawing, other models none; it is an SVG of the stated size, its zones lit as the
    /// settings say: left red, right a rainbow, the logo off (nothing drawn in its colour).
    #[test]
    fn the_raikiri_has_a_drawing_lit_by_zone() {
        let mut k = KeyboardSettings::new("ROG Raikiri II Xbox Wireless", "dongle");
        k.lights.insert("left".into(), light("static", 100, "#ff0000"));
        k.lights.insert("right".into(), light("rainbow", 50, "#ffffff"));
        k.lights.insert("logo".into(), light("off", 0, "#0000ff"));
        let drawing = svg("raikiri-ii", &k).expect("a drawing");
        assert!(drawing.starts_with("<svg") && drawing.contains(r#"width="420" height="280""#));
        assert!(drawing.contains(&format!(r##"<path d="{LEFT_STRIP}" fill="none" stroke="#ff0000" stroke-width="4" stroke-linecap="round" opacity="1"/>"##)));
        assert!(drawing.contains(&format!(r##"<path d="{RIGHT_STRIP}" fill="none" stroke="url(#cycle-v)" stroke-width="4" stroke-linecap="round" opacity="0.68"/>"##)));
        assert!(!drawing.contains("#0000ff"), "the logo is off");
        assert!(svg("falchion-rx-lp", &k).is_none());
        assert!(super::super::has_drawing("raikiri-ii"));
        // unread: nothing lit
        let unread = svg(
            "raikiri-ii",
            &KeyboardSettings::new("ROG Raikiri II Xbox Wireless", "dongle"),
        )
        .unwrap();
        assert!(!unread.contains("#ff0000") && !unread.contains("url(#cycle"));
    }

    /// Each strip is the other's mirror image.
    #[test]
    fn the_strips_are_mirrored() {
        let numbers = |p: &str| -> Vec<i32> {
            p.split(|c: char| !c.is_ascii_digit())
                .filter(|n| !n.is_empty())
                .map(|n| n.parse().unwrap())
                .collect()
        };
        let (l, r) = (numbers(LEFT_STRIP), numbers(RIGHT_STRIP));
        for (i, (a, b)) in l.iter().zip(&r).enumerate() {
            if i % 2 == 0 {
                assert_eq!(a + b, GP_W, "x {i}");
            } else {
                assert_eq!(a, b, "y {i}");
            }
        }
    }
}
