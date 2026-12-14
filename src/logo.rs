// The Vigil logo: a teal ring on a dark disc, the same everywhere (tray,
// window, taskbar, exe icon, top bar). Plain Rust with no dependencies so
// build.rs can `include!` it to make the .ico file.

/// Ring color (theme accent #2D9C88).
pub const RING: [u8; 4] = [45, 156, 136, 255];
/// Disc color (theme chrome #1B1D20).
pub const FILL: [u8; 4] = [27, 29, 32, 255];
/// Radii as a fraction of the icon size (tray at 32 px: 14 and 9).
pub const OUTER: f32 = 14.0 / 32.0;
pub const INNER: f32 = 9.0 / 32.0;

/// RGBA pixels, row-major from the top, with 4x4 supersampled edges.
#[allow(dead_code)]
pub fn rgba(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let s = size as f32;
    let center = s / 2.0;
    let (outer, inner) = (OUTER * s, INNER * s);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut ring, mut fill) = (0_u32, 0_u32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let d = (px - center).hypot(py - center);
                    if d <= inner {
                        fill += 1;
                    } else if d <= outer {
                        ring += 1;
                    }
                }
            }
            let total = SAMPLES * SAMPLES;
            let covered = ring + fill;
            if covered == 0 {
                out.extend([0, 0, 0, 0]);
                continue;
            }
            for c in 0..3 {
                let v = (RING[c] as u32 * ring + FILL[c] as u32 * fill) / covered;
                out.push(v as u8);
            }
            out.push((255 * covered / total) as u8);
        }
    }
    out
}
