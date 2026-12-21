use super::*;

impl App {
    pub(super) fn tick_resize(&self, d: &mut DragState, x: i32, y: i32) {
        let s = self.settings();
        let Some(r) = win::visible_rect(d.hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
            return;
        };
        let stepped = self.wants_steps(d.hwnd) && !win::mod_down(s.free_resize_key);
        let input = (r, stepped, x, y);
        if d.last_resize == Some(input) {
            return;
        }
        d.last_resize = Some(input);
        let (shown, guides) = if stepped {
            self.step_resize_guides(d.hwnd, d.start_rect, r, mi)
        } else {
            (r, Vec::new())
        };
        // The edge highlight shows where the edge will land when you let go.
        let marked = !guides.is_empty();
        if guides.is_empty() {
            overlay::hide();
        } else {
            let m = &self.monitors[mi];
            let (zone_color, highlight_color) = self.colors();
            overlay::show(OverlayModel {
                monitor: m.rect,
                dpi: m.dpi,
                zones: Vec::new(),
                highlight: Vec::new(),
                numbers: false,
                label: None,
                banner: None,
                guides,
                zone_color,
                highlight_color,
                alpha: s.overlay_opacity.max(60),
                animate: s.animations,
            });
        }
        if marked {
            overlay::hide_indicator();
        } else if s.show_aspect_indicator {
            let mut text = geom::aspect_label(shown.w(), shown.h(), &self.visuals.ratios);
            if stepped && shown != r {
                text = format!("→ {text}");
            }
            overlay::show_indicator(x, y, &text, self.monitors[mi].dpi, self.colors().0);
        }
    }

    pub(super) fn wants_steps(&self, hwnd: HWND) -> bool {
        let s = self.settings();
        s.ratio_steps_all_windows || (s.linked_resize && self.snapped.contains_key(&hwnd_key(hwnd)))
    }

    pub(super) fn step_resize(&self, hwnd: HWND, start: Rect, now: Rect, mi: usize) -> Rect {
        self.step_resize_guides(hwnd, start, now, mi).0
    }

    /// Where a resized window's moving edges land in ratio steps, plus guide lines for
    /// the nearby steps (the chosen one marked active).
    pub(super) fn step_resize_guides(
        &self,
        hwnd: HWND,
        start: Rect,
        now: Rect,
        mi: usize,
    ) -> (Rect, Vec<Guide>) {
        let m = &self.monitors[mi];
        let spacing = self.spacing_px(m);

        let k = hwnd_key(hwnd);
        let mut edges_x = Vec::new();
        let mut edges_y = Vec::new();
        for z in self.zones_px(mi) {
            edges_x.extend([z.l, z.r, z.l - spacing, z.r + spacing]);
            edges_y.extend([z.t, z.b, z.t - spacing, z.b + spacing]);
        }
        for (other, info) in &self.snapped {
            if *other != k && info.monitor_key == m.key {
                let r = info.rect;
                edges_x.extend([r.l - spacing, r.r + spacing]);
                edges_y.extend([r.t - spacing, r.b + spacing]);
            }
        }
        let mut out = now;
        let min = m.scale(120);
        let step = |horizontal: bool, moving_is_max: bool, v: i32, opposite: i32, cross: i32| {
            let cands = geom::step_candidates_labeled(&StepInput {
                horizontal,
                work: m.work,
                opposite,
                cross,
                moving_is_max,
                fractions: &self.visuals.fractions,
                ratios: &self.visuals.ratios,
                other_edges: if horizontal { &edges_x } else { &edges_y },
                min_size: min,
                gap: spacing,
            });
            cands
                .iter()
                .map(|c| c.0)
                .min_by_key(|c| (c - v).abs())
                .unwrap_or(v)
        };
        if (now.l - start.l).abs() > 1 {
            out.l = step(true, false, now.l, now.r, now.h());
        } else if (now.r - start.r).abs() > 1 {
            out.r = step(true, true, now.r, now.l, now.h());
        }
        if (now.t - start.t).abs() > 1 {
            out.t = step(false, false, now.t, now.b, out.w());
        } else if (now.b - start.b).abs() > 1 {
            out.b = step(false, true, now.b, now.t, out.w());
        }
        // Highlight the edge being dragged where it will land, labelled with the ratio.
        let label = geom::aspect_label(out.w(), out.h(), &self.visuals.ratios)
            .split(" · ")
            .next()
            .unwrap_or_default()
            .to_string();
        let mut guides = Vec::new();
        let mut mark = |pos: i32, vertical: bool| {
            let span = if vertical {
                (out.t, out.b)
            } else {
                (out.l, out.r)
            };
            let label = if guides.is_empty() {
                label.clone()
            } else {
                String::new()
            };
            guides.push(Guide {
                pos,
                vertical,
                span,
                label,
            });
        };
        if (now.l - start.l).abs() > 1 {
            mark(out.l, true);
        } else if (now.r - start.r).abs() > 1 {
            mark(out.r, true);
        }
        if (now.t - start.t).abs() > 1 {
            mark(out.t, false);
        } else if (now.b - start.b).abs() > 1 {
            mark(out.b, false);
        }
        (out, guides)
    }

    pub(super) fn resize_end(&mut self, d: &DragState) {
        let k = hwnd_key(d.hwnd);
        let Some(now) = win::visible_rect(d.hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, now) else {
            return;
        };
        let stepped = self.wants_steps(d.hwnd) && !win::mod_down(self.settings().free_resize_key);
        let new = if stepped {
            self.step_resize(d.hwnd, d.start_rect, now, mi)
        } else {
            now
        };
        if new != now {
            win::set_visible_rect(d.hwnd, new);
        }
        if stepped && self.snapped.contains_key(&k) {
            self.pulse(mi, new);
        }
        let mut moved = vec![d.hwnd];
        if let Some(info) = self.snapped.get(&k).cloned() {
            if self.settings().linked_resize {
                moved.extend(self.resize_neighbors(k, &info, d.start_rect, new, mi));
            }
            if let Some(i) = self.snapped.get_mut(&k) {
                i.rect = new;
            }
        }
        for h in moved {
            self.record(h);
        }
    }

    /// Moves the shared edge of neighbouring snapped windows along with the resized one.
    pub(super) fn resize_neighbors(
        &mut self,
        k: isize,
        info: &SnapInfo,
        old: Rect,
        new: Rect,
        mi: usize,
    ) -> Vec<HWND> {
        let m = &self.monitors[mi];
        let spacing = self.spacing_px(m);
        let tol = m.scale(4) + 2;
        let min = m.scale(120);
        let mut out = Vec::new();
        let others: Vec<(isize, SnapInfo)> = self
            .snapped
            .iter()
            .filter(|(o, i)| **o != k && i.monitor_key == info.monitor_key)
            .map(|(o, i)| (*o, i.clone()))
            .collect();
        for (o, oi) in others {
            let mut r = oi.rect;
            let v_overlap = r.b > old.t && r.t < old.b;
            let h_overlap = r.r > old.l && r.l < old.r;
            let mut changed = false;
            if new.r != old.r
                && v_overlap
                && (r.l - (old.r + spacing)).abs() <= tol
                && r.r - (new.r + spacing) >= min
            {
                r.l = new.r + spacing;
                changed = true;
            }
            if new.l != old.l
                && v_overlap
                && (r.r - (old.l - spacing)).abs() <= tol
                && (new.l - spacing) - r.l >= min
            {
                r.r = new.l - spacing;
                changed = true;
            }
            if new.b != old.b
                && h_overlap
                && (r.t - (old.b + spacing)).abs() <= tol
                && r.b - (new.b + spacing) >= min
            {
                r.t = new.b + spacing;
                changed = true;
            }
            if new.t != old.t
                && h_overlap
                && (r.b - (old.t - spacing)).abs() <= tol
                && (new.t - spacing) - r.t >= min
            {
                r.b = new.t - spacing;
                changed = true;
            }
            let h = hwnd_from(o);
            if changed && win::is_window(h) {
                win::set_visible_rect(h, r);
                if let Some(i) = self.snapped.get_mut(&o) {
                    i.rect = r;
                }
                out.push(h);
            }
        }
        out
    }
}
