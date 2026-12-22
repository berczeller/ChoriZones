//! Shared colors for Settings, Quick Switch and the zone overlays.
use serde::{Deserialize, Serialize};

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Palette {
    /// Removed palettes load as Chorizo; renamed ones keep loading under their old names.
    #[default]
    #[serde(alias = "Dark", alias = "White", alias = "Lagoon", alias = "Midnight")]
    #[serde(alias = "Orchid", alias = "Forest")]
    Chorizo,
    #[serde(alias = "Pimenton")]
    Jamonada,
    #[serde(alias = "Curry", alias = "Honey")]
    Arrollado,
    Garlic,
    Pebre,
    Italiano,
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
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Chorizo, "Chorizo"),
        (Self::Jamonada, "Jamonada"),
        (Self::Arrollado, "Arrollado"),
        (Self::Garlic, "Garlic"),
        (Self::Pebre, "Pebre"),
        (Self::Italiano, "Italiano"),
    ];

    /// Light background with dark text. The others are dark.
    pub fn is_light(self) -> bool {
        matches!(self, Self::Garlic | Self::Pebre | Self::Italiano)
    }

    pub fn colors(self) -> Colors {
        fn rgb(n: u32) -> Rgb {
            ((n >> 16) as u8, (n >> 8) as u8, n as u8)
        }
        let [bg, card, text, weak, accent] = match self {
            Self::Chorizo => [0x1a1614, 0x241e1b, 0xf6eee8, 0xb9a79b, 0xe5533d],
            // Table ham pink: rosy, never as orange as Chorizo.
            Self::Jamonada => [0x1f1618, 0x2c2023, 0xfcf0f1, 0xcbacb2, 0xec8fa0],
            Self::Arrollado => [0x2a201a, 0x382b21, 0xfff6e7, 0xd8bc9e, 0xffc459],
            Self::Garlic => [0xe3d9c8, 0xd9cebb, 0x2a231c, 0x5b4f43, 0x863d74],
            // Tomato-blush onion, cilantro text and a crimson tomato red, away from Chorizo's orange.
            Self::Pebre => [0xe7d6d2, 0xdcc9c4, 0x1c2318, 0x3f5a32, 0xb51f33],
            // The completo's three toppings: mayo background, avocado cards and accent,
            // tomato secondary text.
            Self::Italiano => [0xefe8c9, 0xd8e0b4, 0x1e2615, 0x8e2f22, 0x346a1f],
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
