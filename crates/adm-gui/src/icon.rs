/// Geometric "A" with negative-space downward download arrow (normalized [0, 1] coords).
/// Six strictly convex polygons with 0.001 internal overlap on y=0.570 / y=0.735 to prevent seams.
const GLYPH_POLYGONS: &[&[(f32, f32)]] = &[
    // Left-Top (triangle)
    &[(0.364, 0.317), (0.445, 0.570), (0.255, 0.570)],
    // Left-Mid (trapezoid)
    &[
        (0.2554, 0.569),
        (0.350, 0.569),
        (0.471, 0.735),
        (0.183, 0.735),
    ],
    // Left-Foot (parallelogram)
    &[
        (0.1834, 0.734),
        (0.345, 0.734),
        (0.317, 0.800),
        (0.155, 0.800),
    ],
    // Right-Top (trapezoid)
    &[
        (0.437, 0.200),
        (0.585, 0.200),
        (0.745, 0.570),
        (0.555, 0.570),
    ],
    // Right-Mid (trapezoid)
    &[
        (0.650, 0.569),
        (0.7446, 0.569),
        (0.817, 0.735),
        (0.529, 0.735),
    ],
    // Right-Foot (parallelogram)
    &[
        (0.655, 0.734),
        (0.8166, 0.734),
        (0.845, 0.800),
        (0.683, 0.800),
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

/// Generates a crisp 4x4 supersampled 64x64 RGBA obsidian squircle + white A-chevron icon
/// (zero external image files required).
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32, u32) {
    const SIZE: usize = 64;
    const SAMPLES: usize = 4;
    const INV_SAMPLES: f32 = 1.0 / ((SAMPLES * SAMPLES) as f32);
    let border_w = (1.0 / SIZE as f32).max(0.008);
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
                // Deep obsidian vertical gradient: #181C24 -> #0B0D12
                let bg_r = 24.0 + (11.0 - 24.0) * t;
                let bg_g = 28.0 + (13.0 - 28.0) * t;
                let bg_b = 36.0 + (18.0 - 36.0) * t;

                for sx in 0..SAMPLES {
                    let nx = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                    let dist = rounded_box_sdf(nx, ny);
                    if dist > 0.0 {
                        continue;
                    }

                    let (sr, sg, sb) = if in_glyph(nx, ny) {
                        (255.0, 255.0, 255.0)
                    } else if dist >= -border_w {
                        let a = 0.14;
                        (
                            bg_r * (1.0 - a) + 255.0 * a,
                            bg_g * (1.0 - a) + 255.0 * a,
                            bg_b * (1.0 - a) + 255.0 * a,
                        )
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
    fn generates_64x64_obsidian_badge_with_white_a_arrow() {
        let (rgba, w, h) = generate_app_icon_rgba();
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);

        // Outer corner is transparent.
        assert_eq!(pixel(&rgba, w, 0, 0)[3], 0);
        // Interior badge background is dark obsidian and opaque.
        let bg = pixel(&rgba, w, 10, 32);
        assert_eq!(bg[3], 255);
        assert!(bg[0] < 40 && bg[1] < 45 && bg[2] < 55);
        // Solid white A body pixels.
        assert_eq!(pixel(&rgba, w, 34, 18), [255, 255, 255, 255]);
        assert_eq!(pixel(&rgba, w, 22, 42), [255, 255, 255, 255]);
        // Negative-space downward arrow cutout interior is dark obsidian.
        let cutout = pixel(&rgba, w, 32, 40);
        assert_eq!(cutout[3], 255);
        assert!(cutout[0] < 40 && cutout[1] < 45 && cutout[2] < 55);
    }
}
