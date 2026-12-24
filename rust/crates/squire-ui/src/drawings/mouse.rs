//! Top views of the mice that have a drawing (own neutral artwork, no ASUS marks) and the stage layout around each:
//! hotspots, callouts, connector lines, chips. No GTK. The Keris II Origin's is the Python window's drawing; the
//! Harpe II Ace's is its own (a symmetric shell, the wheel its only light).

use squire_core::settings::{Led, MouseSettings};

/// Stage size in px.
pub const STAGE_W: i32 = 660;
/// Stage height in px.
pub const STAGE_H: i32 = 660;

/// Where a mouse's drawing sits on the stage and what around it can be clicked.
pub struct Layout {
    /// The drawing: x, y, width, height.
    pub drawing: (i32, i32, i32, i32),
    /// Clickable parts (only what is visible from above; the DPI button is on the underside): zone, x, y, w, h.
    pub hotspots: &'static [(&'static str, i32, i32, i32, i32)],
    /// Callout positions: zone, x, y.
    pub callouts: &'static [(&'static str, i32, i32)],
    /// Connector lines: zone, x, y, width.
    pub lines: &'static [(&'static str, i32, i32, i32)],
    /// The settings below the drawing.
    pub chips: &'static [&'static str],
    /// The drawing's alternative text.
    pub alt: &'static str,
}

/// The Keris II Origin: logo, wheel and side light.
pub const KERIS: Layout = Layout {
    drawing: (230, 110, 200, 370),
    hotspots: &[
        ("wheel", 314, 148, 32, 58),
        ("logo", 296, 322, 68, 68),
        ("side", 226, 278, 32, 140),
    ],
    callouts: &[("wheel", 470, 152), ("logo", 470, 332), ("side", 48, 324)],
    lines: &[
        ("wheel", 346, 176, 124),
        ("logo", 364, 356, 106),
        ("side", 198, 348, 28),
    ],
    chips: &["dpi", "sensor", "power"],
    alt: "Top view of the mouse with its three light zones",
};

/// The Harpe II Ace: the wheel is its only light.
pub const HARPE_II_ACE: Layout = Layout {
    drawing: (230, 110, 200, 370),
    hotspots: &[("wheel", 314, 148, 32, 58)],
    callouts: &[("wheel", 470, 152)],
    lines: &[("wheel", 346, 176, 124)],
    chips: &["dpi", "sensor", "power"],
    alt: "Top view of the mouse with its lit scroll wheel",
};

/// The layout of `model` (devices.json id), if it has a drawing.
pub fn layout(model: &str) -> Option<&'static Layout> {
    match model {
        "keris-ii-origin" => Some(&KERIS),
        "harpe-ii-ace" => Some(&HARPE_II_ACE),
        _ => None,
    }
}

/// The drawing of `model` lit as `s` says, if it has one.
pub fn svg(model: &str, s: &MouseSettings) -> Option<String> {
    match model {
        "keris-ii-origin" => Some(mouse_svg(s)),
        "harpe-ii-ace" => Some(harpe_ii_ace_svg(s)),
        _ => None,
    }
}

/// SVG fill and opacity for a zone, as the mouse would roughly look.
fn led_paint(led: Option<&Led>, gradient: &str) -> (String, f64) {
    let Some(led) = led else { return ("none".into(), 0.0) };
    if led.mode == "off" || led.brightness == 0 {
        return ("none".into(), 0.0);
    }
    let opacity = ((0.35 + f64::from(led.brightness) / 100.0 * 0.65) * 100.0).round() / 100.0;
    match led.mode.as_str() {
        "color-cycle" | "rainbow" => (format!("url(#{gradient})"), opacity),
        "battery" => ("#3ccf7a".into(), opacity),
        _ => (led.color.clone(), opacity),
    }
}

/// The Squire shield with a blade (linux/icons/squire-gear-symbolic.svg, 16x16): the logo zone.
pub const SHIELD: &str = "M8 0.8 L14.2 3 V7.8 C14.2 11.4 11.6 13.9 8 15.2 C4.4 13.9 1.8 11.4 1.8 7.8 V3 Z \
M8 3 L7.1 4.4 V9.2 H5.4 V10.4 H7.1 V12.4 H8.9 V10.4 H10.6 V9.2 H8.9 V4.4 Z";

/// The shared definitions: glows, the body gradient, the colour-cycle gradients.
const DEFS: &str = r##"<defs>
<filter id="glow" x="-60%" y="-20%" width="220%" height="140%"><feGaussianBlur stdDeviation="6"/></filter>
<filter id="logo-glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="1.6"/></filter>
<linearGradient id="body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a2f37"/><stop offset="1" stop-color="#1c2026"/></linearGradient>
<linearGradient id="cycle" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ff5a5a"/><stop offset="0.5" stop-color="#3ccf7a"/><stop offset="1" stop-color="#3d8bff"/></linearGradient>
<linearGradient id="cycle-v" x1="0" y1="178" x2="0" y2="300" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#ff5a5a"/><stop offset="0.5" stop-color="#3ccf7a"/><stop offset="1" stop-color="#3d8bff"/></linearGradient>
</defs>"##;

/// Top view of the Keris II Origin with its three light zones lit as `s` says.
pub fn mouse_svg(s: &MouseSettings) -> String {
    let (wheel, wheel_o) = led_paint(s.leds.get("wheel"), "cycle");
    let (logo, logo_o) = led_paint(s.leds.get("logo"), "cycle");
    let (side, side_o) = led_paint(s.leds.get("side"), "cycle-v");
    let logo_glow = (logo_o * 0.7 * 100.0).round() / 100.0;
    let body = "M100 12 C 150 12 182 44 188 114 C 194 184 196 254 186 304 C 176 344 140 358 100 358 \
C 60 358 24 344 14 304 C 4 254 6 184 12 114 C 18 44 50 12 100 12 Z";
    let strip = "M13 178 C 7 220 7 262 15 300";
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="370" viewBox="0 0 200 370">
{DEFS}
<path d="{body}" fill="url(#body)" stroke="#3a404a" stroke-width="1.5"/>
<path d="{strip}" fill="none" stroke="{side}" stroke-width="12" stroke-linecap="round" opacity="{side_o}" filter="url(#glow)"/>
<path d="{strip}" fill="none" stroke="{side}" stroke-width="4" stroke-linecap="round" opacity="{side_o}"/>
<path d="M100 14 V 134" stroke="#0f1115" stroke-width="2"/>
<path d="M14 146 C 60 158 140 158 186 146" fill="none" stroke="#0f1115" stroke-width="2"/>
<rect x="89" y="46" width="22" height="46" rx="11" fill="#14171b" stroke="#3a404a"/>
<rect x="93" y="52" width="14" height="34" rx="7" fill="{wheel}" opacity="{wheel_o}"/>
<g transform="translate(76 222) scale(3)">
<path d="{SHIELD}" fill="{logo}" opacity="{logo_glow}" filter="url(#logo-glow)"/>
<path d="{SHIELD}" fill="#14171b" fill-rule="evenodd" stroke="#3a404a" stroke-width="0.35"/>
<path d="{SHIELD}" fill="{logo}" fill-rule="evenodd" opacity="{logo_o}"/>
</g>
</svg>"##
    )
}

/// The Harpe II Ace's outline: symmetric and slim, nearly straight sides widening a little towards the back.
pub const HARPE_BODY: &str = "M100 10 C 134 10 156 30 162 80 C 168 130 168 170 172 220 C 176 270 180 320 158 344 \
C 142 360 122 362 100 362 C 78 362 58 360 42 344 C 20 320 24 270 28 220 C 32 170 32 130 38 80 C 44 30 66 10 100 10 Z";

/// Top view of the Harpe II Ace with its wheel lit as `s` says; the shield is an imprint (no light there).
pub fn harpe_ii_ace_svg(s: &MouseSettings) -> String {
    let (wheel, wheel_o) = led_paint(s.leds.get("wheel"), "cycle");
    let wheel_glow = (wheel_o * 0.6 * 100.0).round() / 100.0;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="370" viewBox="0 0 200 370">
{DEFS}
<path d="{HARPE_BODY}" fill="url(#body)" stroke="#3a404a" stroke-width="1.5"/>
<path d="M100 12 V 146" stroke="#0f1115" stroke-width="2"/>
<path d="M34 152 C 70 164 130 164 166 152" fill="none" stroke="#0f1115" stroke-width="2"/>
<rect x="32" y="168" width="6" height="30" rx="3" fill="#14171b" stroke="#3a404a"/>
<rect x="31" y="204" width="6" height="30" rx="3" fill="#14171b" stroke="#3a404a"/>
<rect x="89" y="44" width="22" height="48" rx="11" fill="#14171b" stroke="#3a404a"/>
<rect x="91" y="48" width="18" height="40" rx="9" fill="{wheel}" opacity="{wheel_glow}" filter="url(#logo-glow)"/>
<rect x="93" y="50" width="14" height="36" rx="7" fill="{wheel}" opacity="{wheel_o}"/>
<g transform="translate(79 244) scale(2.6)">
<path d="{SHIELD}" fill="#14171b" fill-rule="evenodd" stroke="#3a404a" stroke-width="0.4"/>
</g>
</svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each drawn mouse has its layout and picture; a hotspot sits on the stage and has a callout and a line.
    #[test]
    fn every_drawing_has_a_layout() {
        let mut s = MouseSettings::new("ROG Harpe II Ace", "dongle");
        s.leds.insert(
            "wheel".into(),
            Led {
                mode: "static".into(),
                brightness: 100,
                color: "#ff0000".into(),
            },
        );
        for model in ["keris-ii-origin", "harpe-ii-ace"] {
            assert!(super::super::has_drawing(model), "{model}");
            let layout = layout(model).unwrap();
            let svg = svg(model, &s).unwrap();
            assert!(
                svg.starts_with("<svg") && svg.contains(r##"fill="#ff0000" opacity="1""##),
                "{model}"
            );
            for (zone, x, y, w, h) in layout.hotspots {
                assert!(x + w <= STAGE_W && y + h <= STAGE_H, "{model} {zone}");
                assert!(layout.callouts.iter().any(|c| c.0 == *zone), "{model} {zone}");
                assert!(layout.lines.iter().any(|l| l.0 == *zone), "{model} {zone}");
            }
        }
        assert_eq!(layout("harpe-ii-ace").unwrap().hotspots.len(), 1, "the wheel only");
        assert!(layout("keris-ii-ace").is_none() && svg("keris-ii-ace", &s).is_none());
        assert!(
            !harpe_ii_ace_svg(&s).contains("logo-glow)\"/>\n<path d=\"M8"),
            "the shield is not lit"
        );
    }
}
