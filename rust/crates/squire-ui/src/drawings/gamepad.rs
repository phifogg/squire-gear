//! Top view of the game controllers that have a drawing (own neutral artwork, no ASUS or Xbox marks: plain buttons,
//! the Squire shield in the middle). No GTK. Squire changes no light or button of a controller yet, so the drawing
//! is a still picture with the settings as cards below it; the Mac draws the same shapes (ControllerDrawing.swift).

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

/// The drawing of `model` (devices.json id), if it has one.
pub fn svg(model: &str) -> Option<String> {
    (model == "raikiri-ii").then(controller_svg)
}

/// A stick: ring and cap.
fn stick(cx: i32, cy: i32, r: i32) -> String {
    format!(
        r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="#14171b" stroke="#3a404a" stroke-width="1.5"/>
<circle cx="{cx}" cy="{cy}" r="{}" fill="#262b33" stroke="#0f1115" stroke-width="1"/>"##,
        r - 8
    )
}

/// The controller: bumpers, body, two sticks, a cross pad, four face buttons, two small buttons, the shield.
fn controller_svg() -> String {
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
<defs><linearGradient id="body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a2f37"/><stop offset="1" stop-color="#1c2026"/></linearGradient></defs>
<rect x="92" y="30" width="86" height="22" rx="10" fill="#1c2026" stroke="#3a404a" stroke-width="1.2"/>
<rect x="242" y="30" width="86" height="22" rx="10" fill="#1c2026" stroke="#3a404a" stroke-width="1.2"/>
<path d="{BODY}" fill="url(#body)" stroke="#3a404a" stroke-width="1.5"/>
{left}
{right}
<rect x="146" y="152" width="44" height="16" rx="4" fill="#14171b" stroke="#3a404a" stroke-width="1.2"/>
<rect x="160" y="138" width="16" height="44" rx="4" fill="#14171b" stroke="#3a404a" stroke-width="1.2"/>
<rect x="161" y="153" width="14" height="14" fill="#14171b"/>
{face}
<rect x="182" y="104" width="16" height="9" rx="4.5" fill="#14171b" stroke="#3a404a" stroke-width="1"/>
<rect x="222" y="104" width="16" height="9" rx="4.5" fill="#14171b" stroke="#3a404a" stroke-width="1"/>
<g transform="translate(198 56) scale(1.5)">
<path d="{SHIELD}" fill="#14171b" fill-rule="evenodd" stroke="#3a404a" stroke-width="0.5"/>
</g>
</svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Raikiri II has a drawing, other models none; it is an SVG of the stated size.
    #[test]
    fn the_raikiri_has_a_drawing() {
        let drawing = svg("raikiri-ii").expect("a drawing");
        assert!(drawing.starts_with("<svg") && drawing.contains(r#"width="420" height="280""#));
        assert!(svg("falchion-rx-lp").is_none());
        assert!(super::super::has_drawing("raikiri-ii"));
    }
}
