//! Shared colors for Settings, Quick Switch and the zone overlays.
use serde::{Deserialize, Serialize};

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Palette {
    #[default]
    Dark,
    White,
    Lagoon,
    Midnight,
    Orchid,
    Forest,
    Honey,
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Rgb,
    pub card: Rgb,
    pub text: Rgb,
    pub weak: Rgb,
    pub accent: Rgb,
}

impl Palette {
    pub const ALL: [(Self, &'static str); 7] = [
        (Self::Dark, "Dark"),
        (Self::White, "White"),
        (Self::Lagoon, "Lagoon"),
        (Self::Midnight, "Midnight"),
        (Self::Orchid, "Orchid"),
        (Self::Forest, "Forest"),
        (Self::Honey, "Honey"),
    ];

    pub fn colors(self) -> Colors {
        fn rgb(n: u32) -> Rgb {
            ((n >> 16) as u8, (n >> 8) as u8, n as u8)
        }
        let [bg, card, text, weak, accent] = match self {
            Self::Dark => [0x1b1b1b, 0x232323, 0xf2f2f2, 0xaaaaaa, 0xed7548],
            Self::White => [0xffffff, 0xf3f3f3, 0x191919, 0x595959, 0xbc431b],
            Self::Lagoon => [0x192327, 0x222e32, 0xf1f7f6, 0xb1c4c3, 0x5ed3ba],
            Self::Midnight => [0x10182b, 0x1b263e, 0xeaf2ff, 0xa5b9db, 0x73b6ff],
            Self::Orchid => [0x211a2d, 0x30253f, 0xf6efff, 0xc4adcf, 0xd69dff],
            Self::Forest => [0x16241b, 0x22342a, 0xf2f8eb, 0xb1c7ac, 0xa5da72],
            Self::Honey => [0x2a201a, 0x382b21, 0xfff6e7, 0xd8bc9e, 0xffc459],
        }
        .map(rgb);
        Colors {
            bg,
            card,
            text,
            weak,
            accent,
        }
    }
}
