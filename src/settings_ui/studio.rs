use super::*;
use crate::config::Zone;
use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, Ui, vec2};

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
        Stroke::new(1.5_f32, p.weak),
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
                    Stroke::new(1_f32, p.accent.gamma_multiply(0.13)),
                );
            }
        }
        paint.rect_stroke(
            bounds,
            0.,
            if active {
                Stroke::new(2_f32, p.accent)
            } else {
                Stroke::new(1_f32, p.weak)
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
    let paint = ui.painter_at(r);
    let fill = if active {
        p.bg.lerp_to_gamma(p.accent, 0.15)
    } else if resp.hovered() {
        p.control
    } else {
        p.card
    };
    paint.rect_filled(r, 0., fill);
    if active || resp.has_focus() {
        paint.rect_stroke(r, 0., Stroke::new(1.5_f32, p.accent), StrokeKind::Inside);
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

    pub(super) fn layouts(&mut self, ui: &mut Ui) {
        let p = self.pal;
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
        ui.horizontal(|ui| {
            px::heading(ui, "Layouts");
            ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
                if px::button(ui, p, "Edit zones").clicked() {
                    if self.dirty() {
                        self.save();
                    }
                    if !self.dirty() {
                        crate::app::notify_main(crate::app::command::EDIT);
                    }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            for monitor in &self.monitors {
                if ui
                    .selectable_label(monitor.key == m.key, &monitor.name)
                    .clicked()
                {
                    self.studio.display = monitor.key.clone();
                    self.studio.selected = 0;
                    self.studio.confirm = None;
                }
            }
        });
        ui.add_space(6.);
        let active = self.edit.monitor_layouts.get(&m.key).copied();
        let width = ui.available_width();
        let side = (width * 0.325).max(208.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(width - side - 16.);
                if let Some(l) = self.edit.layouts.iter_mut().find(|l| Some(l.id) == active) {
                    ui.add(
                        egui::Label::new(RichText::new(&l.name).font(px::title(24.))).truncate(),
                    );
                    preview(ui, p, &m, l, &self.edit.settings, &mut self.studio.selected);
                    if let Some((x, min, max)) = cut(&l.zones, self.studio.selected) {
                        let mut percent = ((100. * x).round() as i32).clamp(min, max);
                        ui.horizontal(|ui| {
                            px::field_label(ui, p, "Column split", LABEL_W);
                            if px::slider(ui, p, &mut percent, min, max, "%").changed() {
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
                    px::slider(
                        ui,
                        p,
                        &mut self.edit.settings.spacing,
                        0,
                        crate::config::MAX_SPACING,
                        "px",
                    );
                });
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.set_width(side);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Saved layouts").font(px::title(20.)));
                    ui.menu_button("+ New", |ui| {
                        for name in ["Focus", "Columns", "Halves", "Quarters"] {
                            if ui.button(name).clicked() {
                                let id = self
                                    .edit
                                    .next_layout_id()
                                    .max(self.original.next_layout_id())
                                    .max(self.saved.next_layout_id());
                                self.edit.layouts.push(preset(id, name));
                                self.assign(&m.key, id);
                                ui.close();
                            }
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("library")
                    .max_height(316.)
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
        ui.add_space(8.);
        if let Some(index) = self.edit.layouts.iter().position(|l| Some(l.id) == active) {
            let count = self.edit.layouts.len();
            let id = self.edit.layouts[index].id;
            ui.horizontal_wrapped(|ui| {
                ui.label("Name");
                ui.push_id(id, |ui| {
                    px::text_field(ui, p, &mut self.edit.layouts[index].name, 195.)
                });
                if ui.add_enabled(index > 0, egui::Button::new("Up")).clicked() {
                    self.edit.layouts.swap(index, index - 1);
                }
                if ui
                    .add_enabled(index + 1 < count, egui::Button::new("Down"))
                    .clicked()
                {
                    self.edit.layouts.swap(index, index + 1);
                }
                if self.studio.confirm == Some(id) {
                    if ui
                        .button(RichText::new("Confirm delete").color(p.error))
                        .clicked()
                        && count > 1
                    {
                        self.edit.layouts.remove(index);
                        let fallback = self.edit.layouts[0].id;
                        for value in self.edit.monitor_layouts.values_mut() {
                            if *value == id {
                                *value = fallback;
                            }
                        }
                        self.studio.confirm = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.studio.confirm = None;
                    }
                } else if ui
                    .add_enabled(count > 1, egui::Button::new("Delete"))
                    .clicked()
                {
                    self.studio.confirm = Some(id);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            for other in &self.monitors {
                if other.key == m.key {
                    continue;
                }
                if ui.button(format!("Swap with {}", other.name)).clicked()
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
