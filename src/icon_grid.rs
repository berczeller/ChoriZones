// Sausage icon from Pixicons by POC studio (MIT), drawn on an 11x11 grid.
// Shared by build.rs (exe icon) and the app (tray icon).

pub const GRID: [&str; 11] = [
    "...........",
    "..s..s..s..",
    "...s..s..s.",
    "..s..s..s..",
    "...........",
    ".ooo...ooo.",
    "offfooofffo",
    "offfffffffo",
    ".oofffffoo.",
    "...ooooo...",
    "...........",
];

pub const OUTLINE: [u8; 4] = [0x4a, 0x23, 0x18, 0xff];
pub const FILL: [u8; 4] = [0xd9, 0x57, 0x3b, 0xff];
pub const STEAM: [u8; 4] = [0xb4, 0xb4, 0xb4, 0xff];

/// Renders the grid into a `size` x `size` RGBA buffer with nearest-neighbour scaling.
/// `mono` draws every lit cell in that single color (used for the tray icon).
pub fn render(size: usize, mono: Option<[u8; 4]>) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let int_scale = size / 11;
    let use_int = int_scale > 0 && (int_scale * 11) as f64 >= size as f64 * 0.8;
    for y in 0..size {
        for x in 0..size {
            let cell = if use_int {
                let off = (size - int_scale * 11) / 2;
                if x < off || y < off || x >= off + int_scale * 11 || y >= off + int_scale * 11 {
                    None
                } else {
                    Some(((x - off) / int_scale, (y - off) / int_scale))
                }
            } else {
                let cx = ((x as f64 + 0.5) * 11.0 / size as f64) as usize;
                let cy = ((y as f64 + 0.5) * 11.0 / size as f64) as usize;
                Some((cx.min(10), cy.min(10)))
            };
            let Some((cx, cy)) = cell else { continue };
            let color = match GRID[cy].as_bytes()[cx] {
                b'o' => Some(OUTLINE),
                b'f' => Some(FILL),
                b's' => Some(STEAM),
                _ => None,
            };
            let color = match (color, mono) {
                (Some(_), Some(m)) => {
                    // The tray version keeps only the outline and steam so the shape reads at 16 px.
                    if GRID[cy].as_bytes()[cx] == b'f' {
                        None
                    } else {
                        Some(m)
                    }
                }
                (c, None) => c,
                (None, _) => None,
            };
            if let Some(c) = color {
                let i = (y * size + x) * 4;
                px[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    px
}
