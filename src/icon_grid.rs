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

/// Renders the grid in its own colors into a `size` x `size` RGBA buffer.
pub fn render(size: usize) -> Vec<u8> {
    render_themed(size, FILL, STEAM)
}

/// Full-color sausage with the filling and steam in a palette's colors, so the steam
/// stays visible on light title bars too.
pub fn render_themed(size: usize, fill: [u8; 4], steam: [u8; 4]) -> Vec<u8> {
    render_with(size, |cell| match cell {
        b'o' => Some(OUTLINE),
        b'f' => Some(fill),
        b's' => Some(steam),
        _ => None,
    })
}

/// Tray version: only the outline and steam, in one color, so the shape reads at 16 px.
pub fn render_tray(size: usize, line: [u8; 4]) -> Vec<u8> {
    render_with(size, |cell| match cell {
        b'o' | b's' => Some(line),
        _ => None,
    })
}

/// Renders the grid with nearest-neighbour scaling, asking `color` for each cell's color.
fn render_with(size: usize, color: impl Fn(u8) -> Option<[u8; 4]>) -> Vec<u8> {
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
            if let Some(c) = color(GRID[cy].as_bytes()[cx]) {
                let i = (y * size + x) * 4;
                px[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    // At 11 px each grid cell is one pixel; row 7, column 4 is filling, column 0 outline.
    fn at(px: &[u8], x: usize, y: usize) -> [u8; 4] {
        px[(y * 11 + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn tray_sausage_is_hollow() {
        let line = [255, 255, 255, 255];
        let px = render_tray(11, line);
        assert_eq!(at(&px, 0, 7), line);
        assert_eq!(at(&px, 4, 7), [0, 0, 0, 0]);
    }

    #[test]
    fn themed_sausage_uses_the_given_filling_and_steam() {
        let (fill, steam) = ([1, 2, 3, 255], [4, 5, 6, 255]);
        let px = render_themed(11, fill, steam);
        assert_eq!(at(&px, 4, 7), fill);
        assert_eq!(at(&px, 2, 1), steam);
        assert_eq!(at(&px, 0, 7), OUTLINE);
    }
}
