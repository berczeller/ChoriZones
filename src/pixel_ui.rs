// The settings window's pixel look: fonts, palette and hand-drawn widgets.
//
// Cards, buttons, fields and checkboxes have a one-step pixel notch on each corner,
// drawn as two overlapping rectangles. The selected tab is fully square and the slider
// knob is a plain square. Titles use Silkscreen, everything else Pixelify Sans.

use eframe::egui::{
    self, Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, Rect, Response,
    Sense, Shape, Stroke, TextStyle, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

/// Corner notch size and border width, in points.
const NOTCH: f32 = 4.0;
const BORDER: f32 = 2.0;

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
}

impl Pal {
    pub fn new(accent: (u8, u8, u8), light: bool) -> Self {
        let rgb = |c: (u8, u8, u8)| Color32::from_rgb(c.0, c.1, c.2);
        let accent_ink = rgb(crate::gdi::ink_for(accent));
        if light {
            Self {
                bg: rgb((243, 243, 243)),
                card: rgb((255, 255, 255)),
                card_border: rgb((214, 214, 214)),
                control: rgb((247, 247, 247)),
                control_border: rgb((196, 196, 196)),
                track: rgb((200, 200, 200)),
                off: rgb((138, 138, 138)),
                text: rgb((27, 27, 27)),
                weak: rgb((97, 97, 97)),
                accent: rgb(accent),
                accent_ink,
                error: rgb((196, 43, 28)),
            }
        } else {
            Self {
                bg: rgb((27, 27, 27)),
                card: rgb((35, 35, 35)),
                card_border: rgb((52, 52, 52)),
                control: rgb((46, 46, 46)),
                control_border: rgb((68, 68, 68)),
                track: rgb((74, 74, 74)),
                off: rgb((106, 106, 106)),
                text: rgb((242, 242, 242)),
                weak: rgb((156, 156, 156)),
                accent: rgb(accent),
                accent_ink,
                error: rgb((232, 110, 90)),
            }
        }
    }
}

pub fn silk() -> FontFamily {
    FontFamily::Name("silk".into())
}

/// Loads Pixelify Sans (body) and Silkscreen (titles), keeping egui's fonts as fallbacks.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "pixelify".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../res/fonts/PixelifySans.ttf"
        ))),
    );
    fonts.font_data.insert(
        "silkscreen".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../res/fonts/Silkscreen-Regular.ttf"
        ))),
    );
    let mut fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "pixelify".into());
    let mut silk_list = vec!["silkscreen".to_string(), "pixelify".to_string()];
    silk_list.append(&mut fallback);
    fonts.families.insert(silk(), silk_list);
    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context, pal: Pal, light: bool) {
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = pal.bg;
    v.window_fill = pal.card;
    v.window_stroke = Stroke::new(BORDER, pal.card_border);
    v.window_corner_radius = 0.into();
    v.menu_corner_radius = 0.into();
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    v.extreme_bg_color = pal.control;
    v.faint_bg_color = pal.card;
    v.selection.bg_fill = pal.accent;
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
            (TextStyle::Heading, FontId::new(22.0, silk())),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(13.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
    });
}

/// A rectangle with one-step pixel notches on its corners.
fn notched(r: Rect, n: f32, color: Color32) -> [Shape; 2] {
    [
        Shape::rect_filled(
            Rect::from_min_max(pos2(r.min.x + n, r.min.y), pos2(r.max.x - n, r.max.y)),
            0.0,
            color,
        ),
        Shape::rect_filled(
            Rect::from_min_max(pos2(r.min.x, r.min.y + n), pos2(r.max.x, r.max.y - n)),
            0.0,
            color,
        ),
    ]
}

/// A notched box with a border: the border shape, then the fill shape inside it.
fn notched_box(r: Rect, n: f32, border: Color32, fill: Color32) -> Shape {
    let mut v: Vec<Shape> = notched(r, n, border).into();
    v.extend(notched(r.shrink(BORDER), (n - BORDER * 0.5).max(1.0), fill));
    Shape::Vec(v)
}

/// Section title in Silkscreen.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(text.to_uppercase()).font(FontId::new(22.0, silk())));
    ui.add_space(8.0);
}

/// Small Silkscreen label above a group of cards.
pub fn section(ui: &mut Ui, pal: Pal, text: &str) {
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(FontId::new(11.0, silk()))
            .color(pal.weak),
    );
    ui.add_space(2.0);
}

/// A notched card around some content, full width.
pub fn card<R>(ui: &mut Ui, pal: Pal, add: impl FnOnce(&mut Ui) -> R) -> R {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(16, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.painter().set(
        bg,
        notched_box(inner.response.rect, NOTCH, pal.card_border, pal.card),
    );
    ui.add_space(4.0);
    inner.inner
}

/// A setting as a card: title and optional description on the left, control on the right.
pub fn row(ui: &mut Ui, pal: Pal, title: &str, desc: Option<&str>, control: impl FnOnce(&mut Ui)) {
    card(ui, pal, |ui| {
        let full_w = ui.available_width();
        let text_w = (full_w - 260.0).max(180.0);
        let enabled = ui.is_enabled();
        let body = FontId::new(15.0, FontFamily::Proportional);
        let small = FontId::new(13.0, FontFamily::Proportional);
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

/// Checkbox: notched square, filled with an accent square when on.
pub fn check(ui: &mut Ui, pal: Pal, value: &mut bool) -> Response {
    let size = 20.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let edge = match (*value, enabled) {
            (true, true) => pal.accent,
            (_, false) => pal.track,
            _ if resp.hovered() => pal.text,
            _ => pal.off,
        };
        ui.painter().add(notched_box(rect, 2.0, edge, pal.card));
        if *value {
            let c = if enabled { pal.accent } else { pal.track };
            ui.painter().extend(notched(rect.shrink(5.0), 1.0, c));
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

/// Pixel slider: notched track, accent fill and a plain square knob. Shows the value with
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
        ui.painter().extend(notched(track, 2.0, pal.track));
        ui.painter().extend(notched(
            Rect::from_min_max(track.min, pos2(kx, track.max.y)),
            2.0,
            fill,
        ));
        let knob = Rect::from_center_size(pos2(kx, rect.center().y), Vec2::splat(16.0));
        ui.painter().rect_filled(knob, 0.0, fill);
        if resp.hovered() || resp.dragged() {
            ui.painter().rect_stroke(
                knob.expand(1.0),
                0.0,
                Stroke::new(2.0_f32, pal.text),
                egui::StrokeKind::Outside,
            );
        }
    }
    resp
}

/// Notched button with a Silkscreen label.
pub fn button(ui: &mut Ui, pal: Pal, text: &str) -> Response {
    let font = FontId::new(11.0, silk());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_uppercase(), font, pal.text);
    let size = galley.size() + vec2(28.0, 16.0);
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
        ui.painter().add(notched_box(rect, NOTCH, border, fill));
        let color = if enabled { pal.text } else { pal.off };
        let pos = rect.center() - galley.size() * 0.5;
        ui.painter().galley(pos, galley, color);
    }
    resp
}

/// Wraps a widget in a notched control box drawn behind it.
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
    ui.painter().set(
        bg,
        notched_box(resp.rect.expand(2.0), NOTCH, border, pal.control),
    );
    resp
}

/// Notched dropdown.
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

/// Notched single-line text field.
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

/// Notched multi-line text field.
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
    let font = FontId::new(12.0, silk());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (fill, color) = if selected {
            (Some(pal.accent), pal.accent_ink)
        } else if resp.hovered() {
            (Some(pal.card), pal.text)
        } else {
            (None, pal.weak)
        };
        if let Some(f) = fill {
            ui.painter().rect_filled(rect, 0.0, f);
        }
        ui.painter().text(
            pos2(rect.min.x + 12.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text.to_uppercase(),
            font,
            color,
        );
    }
    resp
}

/// The pixel sausage and the name, for the top of the sidebar.
pub fn logo(ui: &mut Ui, pal: Pal) {
    let tex = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("cz_logo")));
    let tex = match tex {
        Some(t) => t,
        None => {
            let px = 44;
            let rgba = crate::icon::app_icon_rgba(px);
            let img = egui::ColorImage::from_rgba_unmultiplied([px, px], &rgba);
            let t = ui
                .ctx()
                .load_texture("cz_logo", img, egui::TextureOptions::NEAREST);
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("cz_logo"), t.clone()));
            t
        }
    };
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.add(egui::Image::new((tex.id(), Vec2::splat(22.0))));
        ui.label(
            egui::RichText::new("CHORIZONES")
                .font(FontId::new(12.0, silk()))
                .color(pal.text),
        );
    });
}
