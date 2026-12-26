/// Exact measured "A" with negative-space downward download arrow (normalized [0, 1] coords).
/// Seven strictly convex polygons with 0.001 internal overlap on cutlines to prevent seams.
const GLYPH_POLYGONS: &[&[(f32, f32)]] = &[
    // Left-Top (triangle)
    &[(0.353, 0.314), (0.445, 0.506), (0.260, 0.506)],
    // Left-Bevel (parallelogram)
    &[
        (0.2605, 0.505),
        (0.4445, 0.505),
        (0.419, 0.559),
        (0.234, 0.559),
    ],
    // Left-Mid (trapezoid)
    &[
        (0.2345, 0.558),
        (0.333, 0.558),
        (0.466, 0.736),
        (0.149, 0.736),
    ],
    // Left-Foot (parallelogram)
    &[
        (0.1495, 0.735),
        (0.334, 0.735),
        (0.306, 0.795),
        (0.120, 0.795),
    ],
    // Right-Top (parallelogram)
    &[
        (0.405, 0.205),
        (0.595, 0.205),
        (0.766, 0.559),
        (0.576, 0.559),
    ],
    // Right-Mid (trapezoid)
    &[
        (0.667, 0.558),
        (0.7655, 0.558),
        (0.851, 0.736),
        (0.534, 0.736),
    ],
    // Right-Foot (parallelogram)
    &[
        (0.666, 0.735),
        (0.8505, 0.735),
        (0.880, 0.795),
        (0.694, 0.795),
    ],
];

fn point_in_convex_polygon(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    let mut pos = false;
    let mut neg = false;
    for i in 0..poly.len() {
        let (x1, y1) = poly[i];
        let (x2, y2) = poly[(i + 1) % poly.len()];
        let cross = (x2 - x1) * (py - y1) - (y2 - y1) * (px - x1);
        if cross > 0.0 {
            pos = true;
        } else if cross < 0.0 {
            neg = true;
        }
        if pos && neg {
            return false;
        }
    }
    true
}

fn in_glyph(nx: f32, ny: f32) -> bool {
    GLYPH_POLYGONS
        .iter()
        .any(|poly| point_in_convex_polygon(nx, ny, poly))
}

fn rounded_box_sdf(nx: f32, ny: f32) -> f32 {
    const HALF_BOX: f32 = 0.26; // 0.46 - 0.20
    const CORNER_R: f32 = 0.20;
    let dx = ((nx - 0.5).abs() - HALF_BOX).max(0.0);
    let dy = ((ny - 0.5).abs() - HALF_BOX).max(0.0);
    (dx * dx + dy * dy).sqrt() - CORNER_R
}

/// Generates a crisp 4x4 supersampled 64x64 RGBA off-white squircle + jet-black A-arrow icon
/// (zero external image files required).
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32, u32) {
    const SIZE: usize = 64;
    const SAMPLES: usize = 4;
    const INV_SAMPLES: f32 = 1.0 / ((SAMPLES * SAMPLES) as f32);
    let border_w = (1.0 / SIZE as f32).max(0.010);
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum_r = 0.0_f32;
            let mut sum_g = 0.0_f32;
            let mut sum_b = 0.0_f32;
            let mut sum_a = 0.0_f32;

            for sy in 0..SAMPLES {
                let ny = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                let t = ((ny - 0.04) / 0.92).clamp(0.0, 1.0);
                // Crisp light off-white vertical gradient: #F8FAFC -> #E9EEF4
                let bg_r = 248.0 + (233.0 - 248.0) * t;
                let bg_g = 250.0 + (238.0 - 250.0) * t;
                let bg_b = 252.0 + (244.0 - 252.0) * t;

                for sx in 0..SAMPLES {
                    let nx = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                    let dist = rounded_box_sdf(nx, ny);
                    if dist > 0.0 {
                        continue;
                    }

                    let (sr, sg, sb) = if in_glyph(nx, ny) {
                        // Jet-black mark: #0B0D12
                        (11.0, 13.0, 18.0)
                    } else if dist >= -border_w {
                        // Subtle border: #CBD5E1
                        (203.0, 213.0, 225.0)
                    } else {
                        (bg_r, bg_g, bg_b)
                    };

                    sum_r += sr;
                    sum_g += sg;
                    sum_b += sb;
                    sum_a += 1.0;
                }
            }

            if sum_a > 0.0 {
                let idx = (y * SIZE + x) * 4;
                rgba[idx] = (sum_r / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (sum_g / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (sum_b / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (sum_a * INV_SAMPLES * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (rgba, SIZE as u32, SIZE as u32)
}

#[cfg(test)]
mod tests {
    use super::generate_app_icon_rgba;

    fn pixel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * w + x) * 4) as usize;
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    }

    #[test]
    fn generates_64x64_light_badge_with_black_a_arrow() {
        let (rgba, w, h) = generate_app_icon_rgba();
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);

        // Outer corner is transparent.
        assert_eq!(pixel(&rgba, w, 0, 0)[3], 0);
        // Interior badge background is crisp off-white and opaque.
        let bg = pixel(&rgba, w, 10, 32);
        assert_eq!(bg[3], 255);
        assert!(bg[0] > 220 && bg[1] > 225 && bg[2] > 230);
        // Solid jet-black A body pixels.
        let top = pixel(&rgba, w, 34, 18);
        assert_eq!(top[3], 255);
        assert!(top[0] < 20 && top[1] < 20 && top[2] < 25);
        let left = pixel(&rgba, w, 18, 42);
        assert_eq!(left[3], 255);
        assert!(left[0] < 20 && left[1] < 20 && left[2] < 25);
        // Negative-space downward arrow cutout interior is light off-white.
        let cutout = pixel(&rgba, w, 32, 41);
        assert_eq!(cutout[3], 255);
        assert!(cutout[0] > 220 && cutout[1] > 225 && cutout[2] > 230);
    }
}
