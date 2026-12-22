// The settings window's pixel look: fonts, palette and hand-drawn widgets.
//
// Jersey 15 marks headings. Departure Mono carries labels, descriptions and values.

use crate::palette::Palette;
use eframe::egui::{
    self, Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, Rect, Response,
    Sense, Shape, Stroke, TextStyle, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

const BORDER: f32 = 1.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Pal {
    pub bg: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub control: Color32,
    pub control_border: Color32,
    pub track: Color32,
    pub off: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub error: Color32,
    pub light: bool,
}

impl Pal {
    pub fn new(theme: Palette) -> Self {
        let c = theme.colors();
        let rgb = |(r, g, b)| Color32::from_rgb(r, g, b);
        let shade = |t| rgb(crate::gdi::mix(c.bg, c.text, t));
        // Light backgrounds need stronger borders to separate cards and controls.
        let light = theme.is_light();
        Self {
            bg: rgb(c.bg),
            card: rgb(c.card),
            card_border: shade(if light { 0.19 } else { 0.12 }),
            control: shade(if light { 0.08 } else { 0.09 }),
            control_border: shade(if light { 0.29 } else { 0.20 }),
            track: shade(0.23),
            off: shade(0.39),
            text: rgb(c.text),
            weak: rgb(c.weak),
            accent: rgb(c.accent),
            accent_ink: rgb(crate::gdi::ink_for(c.accent)),
            error: if light {
                Color32::from_rgb(196, 43, 28)
            } else {
                Color32::from_rgb(232, 110, 90)
            },
            light,
        }
    }
}

pub fn palette_picker(ui: &mut Ui, pal: Pal, selected: &mut Palette) {
    ui.horizontal(|ui| {
        let count = Palette::ALL.len() as f32;
        let width = (ui.available_width() - (count - 1.) * ui.spacing().item_spacing.x) / count;
        for (theme, name) in Palette::ALL {
            let sample = Pal::new(theme);
            let (rect, response) = ui.allocate_exact_size(vec2(width, 60.), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::RadioButton,
                    true,
                    *selected == theme,
                    name,
                )
            });
            if response.clicked() {
                *selected = theme;
                ui.ctx().request_repaint();
            }
            let paint = ui.painter();
            paint.rect_filled(rect, 0., sample.bg);
            let selected = *selected == theme;
            let edge = if selected {
                sample.accent
            } else if response.hovered() || response.has_focus() {
                pal.text
            } else {
                pal.control_border
            };
            paint.rect_stroke(
                rect,
                0.,
                Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, edge),
                egui::StrokeKind::Inside,
            );
            let strip = Rect::from_min_size(rect.min + vec2(9., 10.), vec2(width - 18., 13.));
            for (i, color) in [sample.control_border, sample.weak, sample.accent]
                .into_iter()
                .enumerate()
            {
                let w = (strip.width() - 4.) / 3.;
                paint.rect_filled(
                    Rect::from_min_size(
                        strip.min + vec2((w + 2.) * i as f32, 0.),
                        vec2(w, strip.height()),
                    ),
                    0.,
                    color,
                );
            }
            paint.text(
                rect.center() + vec2(0., 10.),
                egui::Align2::CENTER_CENTER,
                name,
                TextStyle::Small.resolve(ui.style()),
                sample.text,
            );
            if selected {
                paint.rect_filled(
                    Rect::from_center_size(rect.center_bottom() - vec2(0., 2.), vec2(18., 4.)),
                    0.,
                    sample.accent,
                );
            }
        }
    });
    ui.add_space(4.);
}

fn title_family() -> FontFamily {
    FontFamily::Name("Jersey 15".into())
}

pub fn title(size: f32) -> FontId {
    FontId::new(size, title_family())
}

/// Keep egui fonts available for glyphs missing from the pixel fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        ("Jersey 15", crate::fonts::TITLE),
        ("Departure Mono", crate::fonts::BODY),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "Departure Mono".into());
    }
    let mut titles = fonts.families[&FontFamily::Proportional].clone();
    titles.insert(0, "Jersey 15".into());
    fonts.families.insert(title_family(), titles);
    ctx.set_fonts(fonts);
}

/// Sets egui's theme from the palette, never from Windows' light or dark mode.
pub fn apply_style(ctx: &egui::Context, pal: Pal) {
    let (theme, mut v) = if pal.light {
        (egui::Theme::Light, egui::Visuals::light())
    } else {
        (egui::Theme::Dark, egui::Visuals::dark())
    };
    ctx.set_theme(theme);
    v.panel_fill = pal.bg;
    v.window_fill = pal.card;
    v.window_stroke = Stroke::new(BORDER, pal.card_border);
    v.window_corner_radius = 0.into();
    v.menu_corner_radius = 0.into();
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    v.extreme_bg_color = pal.control;
    v.faint_bg_color = pal.card;
    v.selection.bg_fill = pal.bg.lerp_to_gamma(pal.accent, 0.32);
    v.selection.stroke = Stroke::new(1.0_f32, pal.accent_ink);
    v.hyperlink_color = pal.accent;
    v.override_text_color = Some(pal.text);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = 0.into();
        w.fg_stroke.color = pal.text;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(BORDER, pal.card_border);
    v.widgets.inactive.weak_bg_fill = pal.control;
    v.widgets.inactive.bg_fill = pal.control;
    v.widgets.hovered.weak_bg_fill = pal.control_border;
    v.widgets.hovered.bg_fill = pal.control_border;
    v.widgets.active.weak_bg_fill = pal.accent;
    v.widgets.active.bg_fill = pal.accent;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, title(30.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
    });
}

fn panel(r: Rect, border: Color32, fill: Color32) -> Shape {
    egui::epaint::RectShape::new(
        r,
        0,
        fill,
        Stroke::new(BORDER, border),
        egui::StrokeKind::Inside,
    )
    .into()
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.heading(text);
    ui.add_space(8.0);
}

/// Small heading above a group of cards.
pub fn section(ui: &mut Ui, pal: Pal, text: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(text).font(title(20.0)).color(pal.weak));
    ui.add_space(2.0);
}

/// A card around some content, full width.
pub fn card<R>(ui: &mut Ui, pal: Pal, add: impl FnOnce(&mut Ui) -> R) -> R {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(16, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.painter()
        .set(bg, panel(inner.response.rect, pal.card_border, pal.card));
    ui.add_space(4.0);
    inner.inner
}

/// A setting as a card: title and optional description on the left, control on the right.
pub fn row(ui: &mut Ui, pal: Pal, title: &str, desc: Option<&str>, control: impl FnOnce(&mut Ui)) {
    card(ui, pal, |ui| {
        let full_w = ui.available_width();
        let text_w = (full_w - 260.0).max(180.0);
        let enabled = ui.is_enabled();
        let body = TextStyle::Body.resolve(ui.style());
        let small = TextStyle::Small.resolve(ui.style());
        let (title_c, desc_c) = if enabled {
            (pal.text, pal.weak)
        } else {
            (pal.off, pal.off)
        };
        // Measure the text first so text and control can both be centred in the row.
        let title_g = ui
            .painter()
            .layout(title.to_string(), body, title_c, text_w);
        let desc_g = desc.map(|d| ui.painter().layout(d.to_string(), small, desc_c, text_w));
        let text_h = title_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 2.0);
        let row_h = text_h.max(28.0);
        let (rect, _) = ui.allocate_exact_size(vec2(full_w, row_h), Sense::hover());
        let mut y = rect.center().y - text_h / 2.0;
        let title_h = title_g.size().y;
        ui.painter().galley(pos2(rect.min.x, y), title_g, title_c);
        y += title_h + 2.0;
        if let Some(g) = desc_g {
            ui.painter().galley(pos2(rect.min.x, y), g, desc_c);
        }
        let ctrl = Rect::from_min_max(pos2(rect.min.x + text_w + 12.0, rect.min.y), rect.max);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(ctrl)
                .layout(Layout::right_to_left(Align::Center)),
            control,
        );
    });
}

/// Accent for a solid control: lighter while hovered, text-colored while held.
fn solid(pal: Pal, resp: &Response, enabled: bool) -> Color32 {
    if !enabled {
        pal.track
    } else if resp.is_pointer_button_down_on() || resp.dragged() {
        pal.text
    } else if resp.hovered() {
        pal.accent.lerp_to_gamma(pal.text, 0.3)
    } else {
        pal.accent
    }
}

/// Moves a point onto the physical pixel grid, so square shapes keep crisp edges at
/// fractional display scales.
fn snap(ui: &Ui, p: egui::Pos2) -> egui::Pos2 {
    let ppp = ui.ctx().pixels_per_point();
    pos2((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp)
}

/// Checkbox: an empty square when off, a solid accent square when on.
pub fn check(ui: &mut Ui, pal: Pal, value: &mut bool) -> Response {
    let size = 20.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let rect = Rect::from_min_size(snap(ui, rect.min), rect.size());
        if *value {
            ui.painter()
                .rect_filled(rect, 0., solid(pal, &resp, enabled));
        } else {
            let edge = if !enabled {
                pal.track
            } else if resp.hovered() {
                pal.text
            } else {
                pal.off
            };
            ui.painter().add(panel(rect, edge, pal.card));
        }
    }
    resp
}

/// Checkbox followed by its label, for inline lists.
pub fn check_label(ui: &mut Ui, pal: Pal, value: &mut bool, text: &str) -> Response {
    ui.horizontal(|ui| {
        let r = check(ui, pal, value);
        let l = ui.add(egui::Label::new(text).sense(Sense::click()));
        if l.clicked() {
            *value = !*value;
            let mut r = r.clone();
            r.mark_changed();
            return r;
        }
        r
    })
    .inner
}

/// Left-aligned label in a fixed-width column, so controls after it line up.
pub fn field_label(ui: &mut Ui, pal: Pal, text: &str, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    ui.painter().text(
        pos2(rect.min.x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        TextStyle::Body.resolve(ui.style()),
        pal.text,
    );
    resp
}

/// Pixel slider: track, accent fill and a plain square knob. Shows the value with
/// a suffix to its right.
pub fn slider(
    ui: &mut Ui,
    pal: Pal,
    value: &mut i32,
    min: i32,
    max: i32,
    suffix: &str,
) -> Response {
    let label = format!("{value} {suffix}");
    ui.add_sized(
        [52.0, 20.0],
        egui::Label::new(egui::RichText::new(label).color(pal.text)),
    );
    let (rect, mut resp) = ui.allocate_exact_size(vec2(170.0, 22.0), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos() {
        let t = ((p.x - rect.min.x - 8.0) / (rect.width() - 16.0)).clamp(0.0, 1.0);
        let v = min + ((max - min) as f32 * t).round() as i32;
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let t = (*value - min) as f32 / (max - min).max(1) as f32;
        let track = Rect::from_min_max(
            pos2(rect.min.x, rect.center().y - 3.0),
            pos2(rect.max.x, rect.center().y + 3.0),
        );
        let kx = rect.min.x + 8.0 + (rect.width() - 16.0) * t;
        let fill = if enabled { pal.accent } else { pal.off };
        ui.painter().rect_filled(track, 0., pal.track);
        ui.painter().rect_filled(
            Rect::from_min_max(track.min, pos2(kx, track.max.y)),
            0.,
            fill,
        );
        // Hover and drag change the knob's own color instead of drawing an outline,
        // which landed half a pixel off at fractional display scales.
        let knob = Rect::from_min_size(
            snap(ui, pos2(kx - 8.0, rect.center().y - 8.0)),
            Vec2::splat(16.0),
        );
        let knob_color = if enabled {
            solid(pal, &resp, true)
        } else {
            fill
        };
        ui.painter().rect_filled(knob, 0.0, knob_color);
    }
    resp
}

/// Button with a square outline.
pub fn button(ui: &mut Ui, pal: Pal, text: &str) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.into(), font, pal.text);
    let size = galley.size() + vec2(24.0, 12.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let fill = if resp.is_pointer_button_down_on() && enabled {
            pal.control_border
        } else if resp.hovered() && enabled {
            pal.control
        } else {
            pal.bg
        };
        let border = if resp.hovered() && enabled {
            pal.accent
        } else {
            pal.control_border
        };
        ui.painter().add(panel(rect, border, fill));
        let color = if enabled { pal.text } else { pal.off };
        let pos = rect.center() - galley.size() * 0.5;
        ui.painter().galley(pos, galley, color);
    }
    resp
}

/// Wraps a widget in a control box drawn behind it.
fn boxed(ui: &mut Ui, pal: Pal, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    let bg = ui.painter().add(Shape::Noop);
    let resp = ui
        .scope(|ui| {
            let w = &mut ui.style_mut().visuals.widgets;
            for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                s.bg_fill = Color32::TRANSPARENT;
                s.weak_bg_fill = Color32::TRANSPARENT;
                s.bg_stroke = Stroke::NONE;
            }
            add(ui)
        })
        .inner;
    let border = if resp.hovered() || resp.has_focus() {
        pal.accent
    } else {
        pal.control_border
    };
    ui.painter()
        .set(bg, panel(resp.rect.expand(2.0), border, pal.control));
    resp
}

/// dropdown.
pub fn combo<T: PartialEq + Copy>(
    ui: &mut Ui,
    pal: Pal,
    id: impl std::hash::Hash,
    value: &mut T,
    options: &[(T, &str)],
) -> Response {
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, l)| *l)
        .unwrap_or("");
    let mut changed = false;
    let mut resp = boxed(ui, pal, |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(current)
            .width(130.0)
            .show_ui(ui, |ui| {
                for (v, label) in options {
                    if ui.selectable_value(value, *v, *label).changed() {
                        changed = true;
                    }
                }
            })
            .response
    });
    if changed {
        resp.mark_changed();
    }
    resp
}

/// single-line text field.
pub fn text_field(ui: &mut Ui, pal: Pal, text: &mut String, width: f32) -> Response {
    boxed(ui, pal, |ui| {
        ui.add(
            egui::TextEdit::singleline(text)
                .frame(false)
                .margin(vec2(8.0, 5.0))
                .desired_width(width),
        )
    })
}

/// multi-line text field.
pub fn text_area(ui: &mut Ui, pal: Pal, text: &mut String, width: f32, rows: usize) -> Response {
    boxed(ui, pal, |ui| {
        ui.add(
            egui::TextEdit::multiline(text)
                .frame(false)
                .margin(vec2(8.0, 6.0))
                .desired_rows(rows)
                .desired_width(width),
        )
    })
}

/// Sidebar tab: full-width, fully square accent block when selected.
pub fn tab(ui: &mut Ui, pal: Pal, selected: bool, text: &str) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (fill, color) = if selected {
            (Some(pal.bg.lerp_to_gamma(pal.accent, 0.16)), pal.text)
        } else if resp.hovered() {
            (Some(pal.card), pal.text)
        } else {
            (None, pal.weak)
        };
        if let Some(f) = fill {
            ui.painter().rect_filled(rect, 0.0, f);
            if selected {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(3., rect.height())),
                    0.,
                    pal.accent,
                );
            }
        }
        ui.painter().text(
            pos2(rect.min.x + 12.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            color,
        );
    }
    resp
}

pub const TITLE_BAR_HEIGHT: f32 = 38.0;
const CAPTION_BUTTON_WIDTH: f32 = 44.0;

pub fn title_bar(ctx: &egui::Context, pal: Pal) {
    egui::TopBottomPanel::top("title_bar")
        .exact_height(TITLE_BAR_HEIGHT)
        .frame(egui::Frame::NONE.fill(pal.card))
        .show_separator_line(false)
        .show(ctx, |ui| {
            let bar = ui.max_rect();
            let mut drag = bar;
            drag.max.x -= 2.0 * CAPTION_BUTTON_WIDTH;
            let response = ui.interact(drag, ui.id().with("move"), Sense::drag());
            if response.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            logo(ui, pal, drag);
            let minimize =
                Rect::from_min_size(drag.right_top(), vec2(CAPTION_BUTTON_WIDTH, bar.height()));
            let close = minimize.translate(vec2(CAPTION_BUTTON_WIDTH, 0.0));
            if caption_button(ui, pal, minimize, false).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if caption_button(ui, pal, close, true).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                Stroke::new(1.0_f32, pal.control_border),
            );
        });

    let border = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("window_border"),
    ));
    border.rect_stroke(
        ctx.content_rect(),
        0.0,
        Stroke::new(1.0 / ctx.pixels_per_point(), pal.control_border),
        egui::StrokeKind::Inside,
    );
}

fn caption_button(ui: &mut Ui, pal: Pal, rect: Rect, close: bool) -> Response {
    let label = if close { "Close" } else { "Minimize" };
    let response = ui.interact(rect, ui.id().with(label), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let painter = ui.painter();
    let mut ink = pal.text;
    if response.hovered() || response.has_focus() {
        let fill = if close {
            ink = Color32::WHITE;
            Color32::from_rgb(193, 62, 52)
        } else {
            pal.control_border
        };
        painter.rect_filled(rect, 0.0, fill);
    }
    painter.vline(
        rect.left() + 0.5,
        rect.y_range(),
        Stroke::new(1.0_f32, pal.control_border),
    );

    // Snap the seven-cell glyph to physical pixels at fractional display scales.
    let scale = ui.ctx().pixels_per_point();
    let cell = (1.75 * scale).round().max(1.0) / scale;
    let origin = ((rect.center().to_vec2() - Vec2::splat(3.5 * cell)) * scale).round() / scale;
    let origin = origin.to_pos2();
    if close {
        for i in 0..7 {
            for x in [i, 6 - i] {
                let pos = origin + vec2(x as f32, i as f32) * cell;
                painter.rect_filled(Rect::from_min_size(pos, Vec2::splat(cell)), 0.0, ink);
            }
        }
    } else {
        let pos = origin + vec2(0.0, 5.0 * cell);
        painter.rect_filled(Rect::from_min_size(pos, vec2(7.0 * cell, cell)), 0.0, ink);
    }
    response
}

fn logo(ui: &Ui, pal: Pal, drag: Rect) {
    // One texture per palette look, so switching palettes recolors the sausage.
    let (accent, steam) = (pal.accent.to_array(), pal.weak.to_array());
    let key = egui::Id::new(("cz_logo", accent, steam));
    let tex = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(key));
    let tex = match tex {
        Some(t) => t,
        None => {
            let px = 44;
            let rgba = crate::icon::app_icon_rgba_themed(px, accent, steam);
            let img = egui::ColorImage::from_rgba_unmultiplied([px, px], &rgba);
            let t = ui
                .ctx()
                .load_texture("cz_logo", img, egui::TextureOptions::NEAREST);
            ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
            t
        }
    };
    let icon = Rect::from_center_size(drag.left_center() + vec2(25.0, 0.0), Vec2::splat(22.0));
    ui.painter().image(
        tex.id(),
        icon,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    ui.painter().text(
        icon.right_center() + vec2(9.0, 0.0),
        egui::Align2::LEFT_CENTER,
        "ChoriZones",
        title(22.0),
        pal.text,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput, ViewportCommand, ViewportId};

    #[test]
    fn windows_theme_changes_do_not_replace_the_selected_palette() {
        let ctx = egui::Context::default();
        for (palette, system) in [
            (Palette::Chorizo, egui::Theme::Light),
            (Palette::Garlic, egui::Theme::Dark),
        ] {
            let pal = Pal::new(palette);
            apply_style(&ctx, pal);
            let input = RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                assert_eq!(ctx.style().visuals.panel_fill, pal.bg)
            });
        }
    }

    #[test]
    fn caption_buttons_do_not_start_a_window_drag() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let draw = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(960., 696.))),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| title_bar(ctx, Pal::new(Palette::Chorizo)));
            output.viewport_output[&ViewportId::ROOT].commands.clone()
        };
        draw(vec![]);
        for (x, expected) in [
            (938., ViewportCommand::Close),
            (894., ViewportCommand::Minimized(true)),
            (100., ViewportCommand::StartDrag),
        ] {
            let pos = pos2(x, 18.);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mut commands = draw(vec![Event::PointerMoved(pos), button(true)]);
            commands.extend(draw(vec![button(false)]));
            assert!(commands.contains(&expected), "{commands:?}");
            assert_eq!(commands.contains(&ViewportCommand::StartDrag), x == 100.);
        }
    }
}
