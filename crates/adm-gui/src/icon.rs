/// Generates a crisp 32x32 RGBA downward-arrow app/tray icon programmatically
/// (zero external image files required).
pub fn generate_app_icon_rgba() -> (Vec<u8>, u32, u32) {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];

    let set_px = |buf: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: u8| {
        if x < size && y < size {
            let idx = (y * size + x) * 4;
            buf[idx] = r;
            buf[idx + 1] = g;
            buf[idx + 2] = b;
            buf[idx + 3] = a;
        }
    };

    // Rounded square cyan-to-blue gradient badge.
    for y in 0..size {
        for x in 0..size {
            let cx = x as f32 - 15.5;
            let cy = y as f32 - 15.5;
            let dx = (cx.abs() - 10.0).max(0.0);
            let dy = (cy.abs() - 10.0).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 5.5 {
                let t = y as f32 / (size - 1) as f32;
                let r = (14.0 + (2.0 - 14.0) * t) as u8;
                let g = (165.0 + (100.0 - 165.0) * t) as u8;
                let b = (233.0 + (199.0 - 233.0) * t) as u8;
                let alpha = if dist > 4.5 {
                    ((5.5 - dist) * 255.0).clamp(0.0, 255.0) as u8
                } else {
                    255
                };
                set_px(&mut rgba, x, y, r, g, b, alpha);
            }
        }
    }

    // White downward arrow shaft.
    for y in 6..18 {
        for x in 13..19 {
            set_px(&mut rgba, x, y, 255, 255, 255, 255);
        }
    }
    // Arrow head triangle.
    for row in 0..7 {
        let y = 16 + row;
        let half = 7 - row;
        for x in (16 - half)..(16 + half) {
            set_px(&mut rgba, x, y, 255, 255, 255, 255);
        }
    }
    // Bottom tray bar.
    for y in 24..27 {
        for x in 8..24 {
            set_px(&mut rgba, x, y, 255, 255, 255, 255);
        }
    }

    (rgba, size as u32, size as u32)
}
