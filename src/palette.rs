//! Shared colors for Settings, Quick Switch and the zone overlays.
use crate::win::{self, WindowsColors};
use eframe::egui::Color32;
use pixel_ui::{Colors as UiColors, Pal, contrast, ink_for, mix};
use serde::{Deserialize, Serialize};

pub type Rgb = (u8, u8, u8);

/// Palettes from older versions load as Dark or Light, whichever they were closer to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Palette {
    #[default]
    #[serde(alias = "Chorizo", alias = "Jamonada", alias = "Pimenton")]
    #[serde(alias = "Arrollado", alias = "Curry", alias = "Honey")]
    #[serde(
        alias = "Lagoon",
        alias = "Midnight",
        alias = "Orchid",
        alias = "Forest"
    )]
    Dark,
    #[serde(alias = "White", alias = "Garlic", alias = "Pebre", alias = "Italiano")]
    Light,
    /// Windows' own light or dark surfaces and the user's accent.
    Windows,
}

/// A palette for the native painter.
#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Rgb,
    pub card: Rgb,
    pub text: Rgb,
    pub weak: Rgb,
    pub accent: Rgb,
}

pub const DARK: UiColors =
    UiColors::from_hex(false, [0x1f1618, 0x2c2023, 0xfcf0f1, 0xcbacb2, 0xec8fa0]);

pub fn negative(c: Color32) -> Color32 {
    Color32::from_rgb(255 - c.r(), 255 - c.g(), 255 - c.b())
}

impl Palette {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Dark, "Dark"),
        (Self::Light, "Light"),
        (Self::Windows, "Use Windows colours"),
    ];

    /// The palette for pixel-ui. Windows colors are read again on every call.
    pub fn ui_colors(self) -> UiColors {
        match self {
            Self::Dark => DARK,
            Self::Light => UiColors {
                light: true,
                bg: negative(DARK.bg),
                card: negative(DARK.card),
                text: negative(DARK.text),
                secondary: negative(DARK.secondary),
                // The exact negative, #13705f, is a touch too light for links on cards.
                accent: Color32::from_rgb(0x12, 0x6c, 0x5c),
            },
            Self::Windows => from_windows(&win::windows_colors()),
        }
    }

    pub fn colors(self) -> Colors {
        let c = self.ui_colors();
        let rgb = |c: Color32| (c.r(), c.g(), c.b());
        Colors {
            bg: rgb(c.bg),
            card: rgb(c.card),
            text: rgb(c.text),
            weak: rgb(c.secondary),
            accent: rgb(c.accent),
        }
    }
}

/// Windows draws its controls with the second lightest accent shade in dark mode and a
/// darker one in light mode. If that shade is hard to read here, use the closest one that
/// isn't, and as a last resort move it toward the text color.
pub fn from_windows(w: &WindowsColors) -> UiColors {
    let base = if w.light {
        UiColors::from_hex(true, [0xf3f3f3, 0xfbfbfb, 0x1b1b1b, 0x5d5d5d, 0])
    } else {
        UiColors::from_hex(false, [0x202020, 0x2b2b2b, 0xffffff, 0xc5c5c5, 0])
    };
    let track = Pal::new(base).track;
    let readable = |c: Color32| {
        contrast(c, base.card) >= 4.5
            && contrast(c, base.bg) >= 4.5
            && contrast(c, track) >= 3.0
            && contrast(c, ink_for(c)) >= 4.5
    };
    let shade = |i: usize| {
        let [r, g, b] = w.accents[i];
        Color32::from_rgb(r, g, b)
    };
    let order: &[usize] = if w.light { &[4, 5, 6] } else { &[1, 0] };
    let accent = order
        .iter()
        .map(|&i| shade(i))
        .chain((1..=20).map(|i| mix(shade(order[0]), base.text, i as f32 / 20.0)))
        .find(|c| readable(*c))
        .unwrap_or(base.text);
    UiColors { accent, ..base }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_is_the_negative_of_dark() {
        let (dark, light) = (Palette::Dark.ui_colors(), Palette::Light.ui_colors());
        assert!(!dark.light && light.light);
        assert_eq!(dark.accent, Color32::from_rgb(0xec, 0x8f, 0xa0));
        for (d, l) in [
            (dark.bg, light.bg),
            (dark.card, light.card),
            (dark.text, light.text),
            (dark.secondary, light.secondary),
        ] {
            assert_eq!(negative(d), l);
        }
        // The accent is allowed a small nudge for contrast.
        let exact = negative(dark.accent).to_array();
        for (a, b) in exact.into_iter().zip(light.accent.to_array()) {
            assert!(a.abs_diff(b) <= 4);
        }
    }

    #[test]
    fn windows_accent_is_used_as_is_when_readable() {
        let accents = win::DEFAULT_ACCENTS;
        for (light, shade) in [(false, 1), (true, 4)] {
            let [r, g, b] = accents[shade];
            let colors = from_windows(&WindowsColors { light, accents });
            assert_eq!(colors.light, light);
            assert_eq!(colors.accent, Color32::from_rgb(r, g, b));
        }
    }
}
