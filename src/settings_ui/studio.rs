use super::*;
use crate::config::Zone;
use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Default)]
pub(super) struct Studio {
    display: String,
    selected: usize,
    confirm: Option<u32>,
}

fn preset(id: u32, name: &str) -> Layout {
    let zones = match name {
        "Focus" => vec![
            Zone::new(0., 0., 0.6, 1.),
            Zone::new(0.6, 0., 0.4, 0.5),
            Zone::new(0.6, 0.5, 0.4, 0.5),
        ],
        "Columns" => (0..3)
            .map(|i| Zone::new(i as f64 / 3., 0., 1. / 3., 1.))
            .collect(),
        "Quarters" => (0..4)
            .map(|i| Zone::new((i % 2) as f64 / 2., (i / 2) as f64 / 2., 0.5, 0.5))
            .collect(),
        _ => vec![Zone::new(0., 0., 0.5, 1.), Zone::new(0.5, 0., 0.5, 1.)],
    };
    Layout {
        id,
        name: name.into(),
        zones,
    }
}

const EPS: f64 = 1e-6;
/// Width of the label column in front of the studio sliders.
const LABEL_W: f32 = 104.;

// Only move full vertical cuts. The editor handles partial edges and overlapping zones.
fn cut(zones: &[Zone], index: usize) -> Option<(f64, i32, i32)> {
    let z = zones.get(index)?;
    let x = if z.right() < 1. - EPS { z.right() } else { z.x };
    let mut lo: f64 = 0.;
    let mut hi: f64 = 1.;
    let mut left = false;
    let mut right = false;
    for z in zones {
        if z.right() <= x + EPS {
            left |= (z.right() - x).abs() < EPS;
            lo = lo.max(if (z.right() - x).abs() < EPS {
                z.x + 0.05
            } else {
                z.right()
            });
        } else if z.x >= x - EPS {
            right |= (z.x - x).abs() < EPS;
            hi = hi.min(if (z.x - x).abs() < EPS {
                z.right() - 0.05
            } else {
                z.x
            });
        } else {
            return None;
        }
    }
    let (min, max) = (
        (lo * 100. - EPS).ceil() as i32,
        (hi * 100. + EPS).floor() as i32,
    );
    (left && right && min < max && lo <= x + EPS && x <= hi + EPS).then_some((x, min, max))
}

fn move_cut(zones: &mut [Zone], x: f64, to: f64) {
    for z in zones {
        if (z.right() - x).abs() < EPS {
            z.w = to - z.x;
        } else if (z.x - x).abs() < EPS {
            z.w = z.right() - to;
            z.x = to;
        }
    }
}

fn preview(
    ui: &mut Ui,
    p: Pal,
    m: &Monitor,
    layout: &Layout,
    settings: &Settings,
    selected: &mut usize,
) {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 232.), Sense::click());
    let area = px::snap_rect(ui.ctx(), area);
    let line = px::hairline(ui.ctx());
    let paint = ui.painter_at(area);
    paint.rect_filled(area, 0., p.card);
    for i in (6..area.width() as i32).step_by(12) {
        for j in (6..area.height() as i32).step_by(12) {
            paint.circle_filled(area.min + vec2(i as f32, j as f32), 0.8, p.control_border);
        }
    }
    let size = vec2(m.work.w().max(1) as f32, m.work.h().max(1) as f32);
    let scale = ((area.width() - 32.) / size.x).min((area.height() - 32.) / size.y);
    let screen = Rect::from_center_size(area.center(), size * scale);
    paint.rect_filled(screen.expand(4.), 0., p.bg);
    paint.rect_stroke(
        screen.expand(4.),
        0.,
        Stroke::new(line, p.weak),
        StrokeKind::Inside,
    );
    let rects = m.zone_rects(layout, settings);
    let hovered = response.hover_pos().and_then(|pos| {
        let q = (pos - screen.min) / scale;
        crate::geom::pick_zone(
            &rects,
            m.work.l + q.x.floor() as i32,
            m.work.t + q.y.floor() as i32,
            0,
        )
    });
    if response.clicked()
        && let Some(i) = hovered
    {
        *selected = i;
    }
    if *selected >= rects.len() {
        *selected = 0;
    }
    let point = |x, y| screen.min + vec2((x - m.work.l) as f32, (y - m.work.t) as f32) * scale;
    for (i, r) in rects.iter().enumerate() {
        let bounds = Rect::from_min_max(point(r.l, r.t), point(r.r, r.b))
            .intersect(screen)
            .shrink(1.);
        if !bounds.is_positive() {
            continue;
        }
        let bounds = px::snap_rect(ui.ctx(), bounds);
        let active = i == *selected;
        let tint = if active {
            0.19
        } else if Some(i) == hovered {
            0.09
        } else {
            0.
        };
        paint.rect_filled(bounds, 0., p.control.lerp_to_gamma(p.accent, tint));
        if active {
            let clipped = paint.with_clip_rect(bounds);
            for x in (0..(bounds.width() + bounds.height()) as i32).step_by(9) {
                let a = bounds.left_top() + vec2(x as f32, 0.);
                clipped.line_segment(
                    [a, a + vec2(-bounds.height(), bounds.height())],
                    Stroke::new(line, p.accent.gamma_multiply(0.13)),
                );
            }
        }
        paint.rect_stroke(
            bounds,
            0.,
            if active {
                Stroke::new(2. * line, p.accent)
            } else {
                Stroke::new(line, p.weak)
            },
            StrokeKind::Inside,
        );
        let dims = format!("{} × {}", r.w(), r.h());
        let show = bounds.width() > 100. && bounds.height() > 56.;
        if bounds.width() > 30. && bounds.height() > 28. {
            paint.text(
                bounds.center() - vec2(0., if show { 9. } else { 0. }),
                Align2::CENTER_CENTER,
                i + 1,
                FontId::proportional(23.),
                p.text,
            );
        }
        if show {
            paint.text(
                bounds.center() + vec2(0., 14.),
                Align2::CENTER_CENTER,
                &dims,
                egui::TextStyle::Small.resolve(ui.style()),
                p.text,
            );
        }
    }
    if let Some(r) = rects.get(*selected) {
        ui.label(
            RichText::new(format!(
                "Zone {}    {} × {} px",
                *selected + 1,
                r.w(),
                r.h()
            ))
            .color(p.text),
        );
    }
}

/// A layout name on one line: the button font when it fits, the small font when that
/// fits, and only then cut with an ellipsis.
fn fit_name(ui: &Ui, name: &str, width: f32, color: egui::Color32) -> std::sync::Arc<egui::Galley> {
    let style = ui.style();
    let mut font = egui::TextStyle::Button.resolve(style);
    if ui
        .painter()
        .layout_no_wrap(name.into(), font.clone(), color)
        .size()
        .x
        > width
    {
        font = egui::TextStyle::Small.resolve(style);
    }
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

fn tile(ui: &mut Ui, p: Pal, l: &Layout, active: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 55.), Sense::click());
    let r = px::snap_rect(ui.ctx(), r);
    let paint = ui.painter_at(r);
    let fill = if active {
        p.bg.lerp_to_gamma(p.accent, 0.16)
    } else if resp.hovered() {
        p.control
    } else {
        p.card
    };
    paint.rect_filled(r, 0., fill);
    if active {
        let bar = vec2(px::snap_len(ui.ctx(), 3.), r.height());
        paint.rect_filled(Rect::from_min_size(r.min, bar), 0., p.accent);
    }
    if resp.has_focus() {
        let line = Stroke::new(px::hairline(ui.ctx()), p.text);
        paint.rect_stroke(r, 0., line, StrokeKind::Inside);
    }
    let mini = Rect::from_min_size(pos2(r.left() + 10., r.center().y - 15.), vec2(50., 30.));
    for z in &l.zones {
        let a = mini.min + vec2(z.x as f32, z.y as f32) * mini.size();
        let rect = Rect::from_min_size(a, vec2(z.w as f32, z.h as f32) * mini.size()).shrink(1.);
        if rect.is_positive() {
            paint.with_clip_rect(mini).rect_filled(
                rect,
                0.,
                if active { p.accent } else { p.weak },
            );
        }
    }
    let x = r.left() + 72.;
    let text = paint.with_clip_rect(Rect::from_min_max(pos2(x, r.top()), r.max - vec2(8., 0.)));
    let name = fit_name(ui, &l.name, r.right() - 8. - x, p.text);
    text.galley(
        pos2(x, r.center().y - 9. - name.size().y / 2.),
        name,
        p.text,
    );
    text.text(
        pos2(x, r.center().y + 10.),
        Align2::LEFT_CENTER,
        format!(
            "{} zone{}",
            l.zones.len(),
            if l.zones.len() == 1 { "" } else { "s" }
        ),
        egui::TextStyle::Small.resolve(ui.style()),
        p.weak,
    );
    resp.on_hover_text(&l.name).clicked()
}

impl SettingsApp {
    fn assign(&mut self, key: &str, id: u32) {
        self.edit.monitor_layouts.insert(key.into(), id);
        self.changed_monitors.insert(key.into());
        self.studio.selected = 0;
        self.studio.confirm = None;
    }

    /// The first section of the General page.
    pub(super) fn layouts(&mut self, ui: &mut Ui) {
        let p = self.theme.base;
        let buttons = self.theme.buttons;
        px::section(ui, p, "Layouts");
        let Some(m) = self
            .monitors
            .iter()
            .find(|m| m.key == self.studio.display)
            .or_else(|| self.monitors.iter().find(|m| m.primary))
            .or(self.monitors.first())
            .cloned()
        else {
            ui.label("No connected displays.");
            return;
        };
        self.studio.display = m.key.clone();
        px::card(ui, p, |ui| self.display_bar(ui, &m));
        ui.add_space(4.);
        let active = self.edit.monitor_layouts.get(&m.key).copied();
        let width = ui.available_width();
        let side = (width * 0.325).max(208.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(width - side - 16.);
                if let Some(l) = self.edit.layouts.iter_mut().find(|l| Some(l.id) == active) {
                    ui.add(
                        egui::Label::new(RichText::new(&l.name).font(px::title_font(24.)))
                            .truncate(),
                    );
                    preview(ui, p, &m, l, &self.edit.settings, &mut self.studio.selected);
                    if let Some((x, min, max)) = cut(&l.zones, self.studio.selected) {
                        let mut percent = ((100. * x).round() as i32).clamp(min, max);
                        ui.horizontal(|ui| {
                            px::field_label(ui, p, "Column split", LABEL_W);
                            if px::slider(ui, p, &mut percent, min..=max, 0, "%").changed() {
                                move_cut(&mut l.zones, x, percent as f64 / 100.);
                            }
                        });
                    }
                } else {
                    ui.label("Choose a layout for this display.");
                }
                ui.horizontal(|ui| {
                    px::field_label(ui, p, "Zone gap", LABEL_W)
                        .on_hover_text("Applies to all displays at their own DPI.");
                    let spacing = &mut self.edit.settings.spacing;
                    px::slider(ui, p, spacing, 0..=config::MAX_SPACING, 0, "px");
                });
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.set_width(side);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Saved layouts")
                            .font(px::title_font(20.))
                            .color(p.weak),
                    );
                    ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
                        px::combo_with(ui, p, "new_layout", "New", 84., |ui| {
                            for name in ["Focus", "Columns", "Halves", "Quarters"] {
                                if ui.selectable_label(false, name).clicked() {
                                    let id = self
                                        .edit
                                        .next_layout_id()
                                        .max(self.original.next_layout_id())
                                        .max(self.saved.next_layout_id());
                                    self.edit.layouts.push(preset(id, name));
                                    self.assign(&m.key, id);
                                }
                            }
                        });
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("library")
                    .max_height(300.)
                    .show(ui, |ui| {
                        let mut choice = None;
                        for l in &self.edit.layouts {
                            if tile(ui, p, l, active == Some(l.id)) {
                                choice = Some(l.id);
                            }
                        }
                        if let Some(id) = choice {
                            self.assign(&m.key, id);
                        }
                    });
            });
        });
        ui.add_space(4.);
        let Some(index) = self.edit.layouts.iter().position(|l| Some(l.id) == active) else {
            return;
        };
        let count = self.edit.layouts.len();
        let id = self.edit.layouts[index].id;
        px::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                px::field_label(ui, p, "Name", 44.);
                ui.push_id(id, |ui| {
                    px::text_field(ui, p, &mut self.edit.layouts[index].name, 195.)
                });
                let button = |ui: &mut Ui, enabled: bool, text: &str| {
                    ui.add_enabled_ui(enabled, |ui| px::button(ui, buttons, text))
                        .inner
                        .clicked()
                };
                if button(ui, index > 0, "Up") {
                    self.edit.layouts.swap(index, index - 1);
                }
                if button(ui, index + 1 < count, "Down") {
                    self.edit.layouts.swap(index, index + 1);
                }
                if self.studio.confirm == Some(id) {
                    let danger = Pal {
                        text: p.error,
                        ..buttons
                    };
                    if px::button(ui, danger, "Confirm delete").clicked() && count > 1 {
                        self.edit.layouts.remove(index);
                        let fallback = self.edit.layouts[0].id;
                        for value in self.edit.monitor_layouts.values_mut() {
                            if *value == id {
                                *value = fallback;
                            }
                        }
                        self.studio.confirm = None;
                    }
                    if button(ui, true, "Cancel") {
                        self.studio.confirm = None;
                    }
                } else if button(ui, count > 1, "Delete") {
                    self.studio.confirm = Some(id);
                }
            });
        });
    }

    /// Which display is being edited, plus the actions for it.
    fn display_bar(&mut self, ui: &mut Ui, m: &Monitor) {
        let p = self.theme.base;
        let buttons = self.theme.buttons;
        ui.horizontal(|ui| {
            px::field_label(ui, p, "Display", 60.);
            let mut key = m.key.clone();
            let options: Vec<(String, &str)> = self
                .monitors
                .iter()
                .map(|m| (m.key.clone(), m.name.as_str()))
                .collect();
            if px::combo(ui, p, "display", &mut key, &options, COMBO_W).changed() {
                self.studio.display = key;
                self.studio.selected = 0;
                self.studio.confirm = None;
            }
            ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
                if px::button(ui, buttons, "Edit zones").clicked() {
                    if self.dirty() {
                        self.save();
                    }
                    if !self.dirty() {
                        crate::app::notify_main(crate::app::command::EDIT);
                    }
                }
            });
        });
        if self.monitors.len() < 2 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for other in self.monitors.iter().filter(|other| other.key != m.key) {
                if px::button(ui, buttons, &format!("Swap with {}", other.name)).clicked()
                    && self.edit.swap_layouts(&m.key, &other.key)
                {
                    self.changed_monitors
                        .extend([m.key.clone(), other.key.clone()]);
                    self.studio.selected = 0;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_fill_the_display_without_overlap() {
        for name in ["Focus", "Columns", "Quarters", "Halves"] {
            let zones = preset(1, name).zones;
            let area: f64 = zones.iter().map(|z| z.w * z.h).sum();
            assert!((area - 1.).abs() < EPS);
            for (i, z) in zones.iter().enumerate() {
                assert!(z.x >= 0. && z.y >= 0. && z.right() <= 1. + EPS && z.bottom() <= 1. + EPS);
                for b in &zones[..i] {
                    assert!(
                        b.right() <= z.x + EPS
                            || z.right() <= b.x + EPS
                            || b.bottom() <= z.y + EPS
                            || z.bottom() <= b.y + EPS
                    );
                }
            }
        }
    }

    #[test]
    fn focus_cut_moves_both_neighbors_and_keeps_outer_edges() {
        let mut zones = preset(1, "Focus").zones;
        let (x, min, max) = cut(&zones, 2).unwrap();
        assert_eq!((min, max), (5, 95));
        move_cut(&mut zones, x, 0.7);
        assert_eq!(zones[0].right(), 0.7);
        for z in &zones[1..] {
            assert_eq!(z.x, 0.7);
            assert_eq!(z.right(), 1.);
        }
        assert_eq!(zones[2].y, 0.5);
    }

    #[test]
    fn partial_cut_cannot_move_through_another_zone() {
        let zones = [
            Zone::new(0., 0., 0.5, 0.5),
            Zone::new(0.5, 0., 0.5, 0.5),
            Zone::new(0., 0.5, 1., 0.5),
        ];
        assert!(cut(&zones, 0).is_none());
        assert!(cut(&[], 0).is_none());
    }

    #[test]
    fn studio_rename_keeps_editor_geometry_and_conflicting_edits_are_rejected() {
        let old = preset(4, "Focus");
        let mut renamed = old.clone();
        renamed.name = "Work".into();
        let mut disk = old.clone();
        move_cut(&mut disk.zones, 0.6, 0.65);
        let merged = merge_layout(&renamed, Some(&old), Some(&disk))
            .unwrap()
            .unwrap();
        assert_eq!(merged.name, "Work");
        assert_eq!(merged.zones, disk.zones);
        move_cut(&mut renamed.zones, 0.6, 0.4);
        assert!(merge_layout(&renamed, Some(&old), Some(&disk)).is_err());
        assert_eq!(
            merge_layout(&renamed, Some(&old), Some(&old)).unwrap(),
            Some(renamed)
        );
    }

    #[test]
    fn new_layout_survives_save_but_never_overwrites_a_concurrent_addition() {
        let added = preset(9, "Quarters");
        assert_eq!(
            merge_layout(&added, None, None).unwrap(),
            Some(added.clone())
        );
        assert!(merge_layout(&added, None, Some(&preset(9, "Focus"))).is_err());
        assert_eq!(merge_layout(&added, Some(&added), None).unwrap(), None);
    }
}
