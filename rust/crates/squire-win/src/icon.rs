//! The tray icon: the shield with a blade of linux/icons/squire-gear-symbolic.svg (16 x 16 units), filled in one
//! colour at any pixel size, so it is sharp at every display scale. White on a dark taskbar, black on a light one.

/// The outline (shield, then the blade cut out of it, even-odd) in the SVG's 16-unit space. Cubic curves are
/// `(control 1, control 2, end)` after the point before them.
enum Step {
    Line(f32, f32),
    Cubic([(f32, f32); 3]),
}

const SHIELD: (f32, f32, &[Step]) = (
    8.0,
    0.8,
    &[
        Step::Line(14.2, 3.0),
        Step::Line(14.2, 7.8),
        Step::Cubic([(14.2, 11.4), (11.6, 13.9), (8.0, 15.2)]),
        Step::Cubic([(4.4, 13.9), (1.8, 11.4), (1.8, 7.8)]),
        Step::Line(1.8, 3.0),
    ],
);

const BLADE: (f32, f32, &[Step]) = (
    8.0,
    3.0,
    &[
        Step::Line(7.1, 4.4),
        Step::Line(7.1, 9.2),
        Step::Line(5.4, 9.2),
        Step::Line(5.4, 10.4),
        Step::Line(7.1, 10.4),
        Step::Line(7.1, 12.4),
        Step::Line(8.9, 12.4),
        Step::Line(8.9, 10.4),
        Step::Line(10.6, 10.4),
        Step::Line(10.6, 9.2),
        Step::Line(8.9, 9.2),
        Step::Line(8.9, 4.4),
    ],
);

/// One closed outline as a polygon (curves in 16 straight pieces).
fn polygon((x0, y0, steps): (f32, f32, &[Step])) -> Vec<(f32, f32)> {
    let mut points = vec![(x0, y0)];
    for step in steps {
        match step {
            Step::Line(x, y) => points.push((*x, *y)),
            Step::Cubic([c1, c2, end]) => {
                let start = *points.last().expect("starts with a point");
                for i in 1..=16 {
                    let t = i as f32 / 16.0;
                    let u = 1.0 - t;
                    let at = |a: f32, b: f32, c: f32, d: f32| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    points.push((at(start.0, c1.0, c2.0, end.0), at(start.1, c1.1, c2.1, end.1)));
                }
            }
        }
    }
    points
}

/// Even-odd: how many edges a ray to the right of (x, y) crosses.
fn crossings(poly: &[(f32, f32)], x: f32, y: f32) -> usize {
    let mut n = 0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            n += 1;
        }
    }
    n
}

/// The icon at `size` x `size` pixels as RGBA, in `rgb` with anti-aliased edges (4 x 4 samples per pixel).
pub fn rgba(size: u32, rgb: [u8; 3]) -> Vec<u8> {
    let (shield, blade) = (polygon(SHIELD), polygon(BLADE));
    let scale = 16.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut covered = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) / 4.0) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / 4.0) * scale;
                    if (crossings(&shield, x, y) + crossings(&blade, x, y)) % 2 == 1 {
                        covered += 1;
                    }
                }
            }
            out.extend_from_slice(&rgb);
            out.push((covered * 255 / 16) as u8);
        }
    }
    out
}

/// The icon's colour for the taskbar: white on a dark one, black on a light one.
pub fn colour(light_taskbar: bool) -> [u8; 3] {
    if light_taskbar {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(img: &[u8], size: u32, x: u32, y: u32) -> u8 {
        img[((y * size + x) * 4 + 3) as usize]
    }

    #[test]
    fn shield_filled_blade_cut_out_corners_clear() {
        // 32 px: two pixels per unit
        let img = rgba(32, [255, 255, 255]);
        assert_eq!(img.len(), 32 * 32 * 4);
        assert_eq!(alpha(&img, 32, 0, 0), 0, "corner outside the shield");
        assert_eq!(alpha(&img, 32, 31, 31), 0);
        assert_eq!(alpha(&img, 32, 6, 12), 255, "shield body left of the blade (3, 6)");
        assert_eq!(
            alpha(&img, 32, 16, 14),
            0,
            "blade cut out (8, 7): x 7.1..8.9, y 4.4..12.4"
        );
        assert_eq!(&img[..3], &[255, 255, 255]);
    }

    #[test]
    fn any_size_and_colour() {
        for size in [16, 20, 24, 32, 48] {
            let img = rgba(size, colour(true));
            assert_eq!(img.len(), (size * size * 4) as usize);
            let opaque = img.chunks(4).filter(|p| p[3] == 255).count();
            // the shield covers roughly half of the square at every size
            assert!(opaque * 100 / (size * size) as usize > 35, "{size}: {opaque}");
            assert_eq!(&img[..3], &[0, 0, 0]);
        }
    }
}
