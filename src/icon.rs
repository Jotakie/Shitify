//! Deliberately low-res, no-antialiasing icon: green circle with a dark music note.
//! Shared by build.rs (exe/taskbar icon) and main.rs (window icon).

/// RGBA pixels, row-major, top-down.
pub fn rgba(size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    for y in 0..size {
        for x in 0..size {
            // Normalised coords in [-1, 1], sampled at pixel centre.
            let nx = (x as f32 + 0.5) / s * 2.0 - 1.0;
            let ny = (y as f32 + 0.5) / s * 2.0 - 1.0;
            if nx * nx + ny * ny > 0.94 {
                continue;
            }
            // Note head: tilted oval, lower left.
            let (hx, hy) = (nx + 0.12, ny - 0.36);
            let (rx, ry) = (hx * 0.9 + hy * 0.45, hy * 0.9 - hx * 0.45);
            let head = (rx / 0.27).powi(2) + (ry / 0.19).powi(2) < 1.0;
            // Stem rising from the head's right side.
            let stem = (0.05..0.17).contains(&nx) && (-0.58..0.34).contains(&ny);
            // Flag: wedge off the top of the stem.
            let fx = nx - 0.17;
            let flag = (0.0..0.32).contains(&fx) && ny > -0.58 + fx * 0.35 && ny < -0.34 + fx * 0.9;
            let c = if head || stem || flag {
                [0x12, 0x12, 0x12, 0xFF]
            } else {
                [0x1E, 0xB8, 0x55, 0xFF]
            };
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&c);
        }
    }
    px
}
