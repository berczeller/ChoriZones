use crate::palette::{DARK, Palette, negative};
use eframe::egui::{self, Color32};
use pixel_ui::{self as px, Colors, Pal};

/// The window's colors. Buttons have their own outline, which also fills them while pressed.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Theme {
    pub base: Pal,
    pub buttons: Pal,
}

impl Theme {
    pub fn new(palette: Palette) -> Self {
        let colors = palette.ui_colors();
        if palette == Palette::Windows {
            Self::neutral(colors)
        } else {
            Self::own(colors)
        }
    }

    /// Gray edges, as in Windows, strong enough to outline controls.
    fn neutral(colors: Colors) -> Self {
        let mut base = Pal::new(colors);
        base.control_border = Color32::from_gray(if base.light { 122 } else { 142 });
        let outline = Color32::from_gray(if base.light { 133 } else { 117 });
        Self {
            base,
            buttons: Pal {
                control_border: outline,
                ..base
            },
        }
    }

    fn own(colors: Colors) -> Self {
        let mut base = Pal::new(colors);
        let edge = Color32::from_rgb(157, 134, 140);
        let button_text = Color32::from_rgb(255, 250, 251);
        let (outline, text) = if base.light {
            // Light is Dark's negative, derived shades included.
            let dark = Pal::new(DARK);
            base.card_border = negative(dark.card_border);
            base.control = negative(dark.control);
            base.control_border = negative(edge);
            base.track = negative(dark.track);
            base.off = negative(dark.off);
            base.error = Color32::from_rgb(175, 32, 24);
            (Color32::from_rgb(104, 126, 120), negative(button_text))
        } else {
            base.control_border = edge;
            (Color32::from_rgb(130, 108, 114), button_text)
        };
        Self {
            base,
            buttons: Pal {
                control_border: outline,
                text,
                ..base
            },
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        // egui uses this shade as a hover fill behind normal body text.
        let hover = px::mix(self.base.control, self.base.text, 0.15);
        px::apply_style(
            ctx,
            Pal {
                control_border: hover,
                ..self.base
            },
        );
        let control_height = px::snap_len(ctx, 29.0);
        ctx.style_mut(|s| s.spacing.interact_size.y = control_height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::from_windows;
    use crate::win::WindowsColors;

    #[test]
    fn every_theme_is_readable() {
        // Accents from black to white, including muted and neon ones, in both Windows modes.
        let shades = |rgb: [u8; 3]| -> [[u8; 3]; 7] {
            std::array::from_fn(|i| {
                let t = (i as f32 - 3.0) / 4.0;
                rgb.map(|c| {
                    let c = c as f32;
                    (if t < 0.0 {
                        c + (255.0 - c) * -t
                    } else {
                        c * (1.0 - t)
                    }) as u8
                })
            })
        };
        let picks = [
            [0, 120, 212],
            [0, 0, 0],
            [255, 255, 255],
            [128, 128, 128],
            [255, 255, 0],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [92, 45, 145],
        ];
        let mut themes = vec![
            ("Dark".to_string(), Theme::new(Palette::Dark)),
            ("Light".to_string(), Theme::new(Palette::Light)),
        ];
        for pick in picks {
            for light in [false, true] {
                let colors = from_windows(&WindowsColors {
                    light,
                    accents: shades(pick),
                });
                themes.push((
                    format!("Windows {pick:?} light={light}"),
                    Theme::neutral(colors),
                ));
            }
        }
        for (name, theme) in themes {
            let pal = theme.base;
            let at_least = |a, b, min: f32, what: &str| {
                let got = px::contrast(a, b);
                assert!(got >= min, "{name}: {what} is {got:.2}, needs {min}");
            };
            for surface in [pal.bg, pal.card] {
                at_least(pal.text, surface, 7.0, "text");
                at_least(pal.weak, surface, 4.5, "secondary text");
                at_least(pal.error, surface, 4.5, "error");
                at_least(pal.accent, surface, 4.5, "accent");
            }
            at_least(pal.accent, pal.accent_ink, 4.5, "primary button");
            at_least(pal.accent, pal.track, 3.0, "slider");
            let buttons = theme.buttons;
            for fill in [buttons.bg, buttons.control, buttons.control_border] {
                at_least(buttons.text, fill, 4.5, "button text");
            }
            at_least(buttons.control_border, pal.card, 3.0, "button outline");
            let ctx = egui::Context::default();
            theme.apply(&ctx);
            let hovered = ctx.style().visuals.widgets.hovered;
            at_least(pal.text, hovered.bg_fill, 4.5, "hover text");
        }
    }
}
