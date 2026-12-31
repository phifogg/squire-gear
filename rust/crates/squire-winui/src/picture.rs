//! The device drawings as PNG: squire-ui's SVG drawn by resvg (WinUI's SVG renderer leaves out the blur filters, so
//! the lights would not glow), the key legends in Windows' own fonts.

use std::sync::OnceLock;

use resvg::tiny_skia::{IntSize, Pixmap, Transform};
use resvg::usvg::{fontdb, FontdbResolver, Options, Resolvers, Tree};

/// Segoe UI for letters, Segoe UI Symbol for the arrows and signs it lacks: two files instead of every installed font.
fn fonts() -> &'static FontdbResolver {
    static FONTS: OnceLock<FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        FontdbResolver::new(|| {
            let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let dir = std::path::PathBuf::from(windows).join("Fonts");
            let mut db = fontdb::Database::new();
            for file in ["segoeui.ttf", "seguisym.ttf"] {
                if let Err(e) = db.load_font_file(dir.join(file)) {
                    eprintln!("squire: {file}: {e}"); // the drawing then lacks those legends
                }
            }
            db.set_sans_serif_family("Segoe UI");
            db
        })
    })
}

/// `svg` as PNG, `scale` pixels per unit. `None` if it cannot be drawn.
pub fn png(svg: &str, scale: f32) -> Option<Vec<u8>> {
    let resolvers = Resolvers {
        font: fonts(),
        ..Resolvers::default()
    };
    let tree = Tree::from_str(svg, &Options::default(), &resolvers).ok()?;
    let size = tree.size();
    let mut pixmap = Pixmap::new(
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    )?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

/// Opaque BGRA rows (a Windows bitmap) as PNG.
pub fn bgra_png(mut data: Vec<u8>, width: u32, height: u32) -> Option<Vec<u8>> {
    for p in data.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    Pixmap::from_vec(data, IntSize::from_wh(width, height)?)?
        .encode_png()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use squire_core::settings::Settings;
    use squire_ui::drawings;
    use squire_ui::pages::keyboard_logic::KbCaps;

    fn pixels(svg: &str) -> Pixmap {
        Pixmap::decode_png(&png(svg, 1.0).expect("our own SVG draws")).unwrap()
    }

    #[test]
    fn both_drawings_draw() {
        let reading = squire_ui::core::read(true);
        for settings in reading.settings.values() {
            let svg = match settings {
                Settings::Mouse(m) => drawings::mouse::mouse_svg(m),
                Settings::Keyboard(k) => {
                    drawings::keyboard::keyboard_svg(&KbCaps::of("falchion-rx-lp").unwrap(), k, None, None)
                }
            };
            assert!(pixels(&svg).pixels().iter().any(|p| p.alpha() == 255));
        }
        // the Harpe II Ace has no demo captures: drawn from empty settings
        let harpe = squire_core::settings::MouseSettings::new("ROG Harpe II Ace", "dongle");
        let svg = drawings::mouse::svg("harpe-ii-ace", &harpe).unwrap();
        assert!(pixels(&svg).pixels().iter().any(|p| p.alpha() == 255));
        // the Raikiri II, its lights unread
        let raikiri = squire_core::settings::KeyboardSettings::new("ROG Raikiri II Xbox Wireless", "dongle");
        let svg = drawings::gamepad::svg("raikiri-ii", &raikiri).unwrap();
        assert!(pixels(&svg).pixels().iter().any(|p| p.alpha() == 255));
    }

    #[test]
    fn every_key_legend_has_a_glyph() {
        // a sign without a glyph would draw nothing: compare each legend with an empty drawing
        for iso in [true, false] {
            for (legend, _) in drawings::keyboard::rows(iso).into_iter().flatten() {
                let text = if legend == "ISO-ENTER" { "↵" } else { legend };
                if text.trim().is_empty() {
                    continue;
                }
                let text = text.replace('&', "&amp;").replace('<', "&lt;");
                let svg = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><text x="40" y="25" style="font: 11px sans-serif; text-anchor: middle" fill="#fff">{text}</text></svg>"##
                );
                assert!(
                    pixels(&svg).pixels().iter().any(|p| p.alpha() > 0),
                    "no glyph for {legend:?}"
                );
            }
        }
    }

    #[test]
    fn a_bitmap_becomes_an_opaque_png() {
        let png = bgra_png(vec![1, 2, 3, 0], 1, 1).unwrap();
        let p = Pixmap::decode_png(&png).unwrap().pixels()[0];
        assert_eq!((p.red(), p.green(), p.blue(), p.alpha()), (3, 2, 1, 255));
    }
}
