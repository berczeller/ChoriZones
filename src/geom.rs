// Pure geometry: zone math, picking, spanning and step snapping. No Windows calls,
// so everything here is covered by unit tests.

use crate::config::Zone;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub const fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        Self { l, t, r, b }
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn area(&self) -> i64 {
        self.w().max(0) as i64 * self.h().max(0) as i64
    }
    pub fn center(&self) -> (i32, i32) {
        ((self.l + self.r) / 2, (self.t + self.b) / 2)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    /// Distance from a point to the rectangle (0 when inside).
    pub fn distance_to(&self, x: i32, y: i32) -> i32 {
        let dx = (self.l - x).max(0).max(x - self.r);
        let dy = (self.t - y).max(0).max(y - self.b);
        (((dx as i64).pow(2) + (dy as i64).pow(2)) as f64).sqrt() as i32
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect::new(
            self.l.min(o.l),
            self.t.min(o.t),
            self.r.max(o.r),
            self.b.max(o.b),
        )
    }
    pub fn intersection(&self, o: &Rect) -> Rect {
        let r = Rect::new(
            self.l.max(o.l),
            self.t.max(o.t),
            self.r.min(o.r),
            self.b.min(o.b),
        );
        if r.w() <= 0 || r.h() <= 0 {
            Rect::default()
        } else {
            r
        }
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
}

/// Whether two rectangles match within `tol` pixels on every edge.
pub fn rects_close(a: Rect, b: Rect, tol: i32) -> bool {
    (a.l - b.l).abs() <= tol
        && (a.t - b.t).abs() <= tol
        && (a.r - b.r).abs() <= tol
        && (a.b - b.b).abs() <= tol
}

/// The spacing around a snapped window as up to four strips (top, bottom, left, right).
/// Sides facing another zone get the window's share of the gap, so two neighbours'
/// strips meet in the middle without overlapping; sides on the screen edge reach it.
/// The inverse of the insets in `zone_to_px`.
///
/// The strips also reach `under` pixels inside the window. The window covers that part,
/// except at rounded corners, which then show the gap color instead of the desktop.
pub fn gap_frame(r: Rect, work: Rect, spacing: i32, under: i32) -> Vec<Rect> {
    if spacing <= 0 || r.intersection(&work).area() == 0 {
        return Vec::new();
    }
    let half = spacing / 2;
    let near = |a: i32, b: i32| (a - b).abs() <= spacing + 1;
    let cell = Rect::new(
        if near(r.l, work.l) {
            work.l.min(r.l)
        } else {
            r.l - half
        },
        if near(r.t, work.t) {
            work.t.min(r.t)
        } else {
            r.t - half
        },
        if near(r.r, work.r) {
            work.r.max(r.r)
        } else {
            r.r + spacing - half
        },
        if near(r.b, work.b) {
            work.b.max(r.b)
        } else {
            r.b + spacing - half
        },
    );
    let u = under.clamp(0, (r.w().min(r.h()) / 2).max(0));
    [
        Rect::new(cell.l, cell.t, cell.r, r.t + u),
        Rect::new(cell.l, r.b - u, cell.r, cell.b),
        Rect::new(cell.l, r.t + u, r.l + u, r.b - u),
        Rect::new(r.r - u, r.t + u, cell.r, r.b - u),
    ]
    .into_iter()
    .map(|strip| strip.intersection(&work))
    .filter(|s| s.w() > 0 && s.h() > 0)
    .collect()
}

/// Converts a normalized zone to screen pixels inside `work`, applying spacing:
/// a full gap at the work-area edges and half a gap on each side between zones.
pub fn zone_to_px(z: &Zone, work: Rect, spacing: i32) -> Rect {
    let raw = zone_to_px_raw(z, work);
    let half = spacing / 2;
    let edge = |v: i32, w: i32| (v - w).abs() <= 1;
    let mut r = Rect::new(
        raw.l + if edge(raw.l, work.l) { spacing } else { half },
        raw.t + if edge(raw.t, work.t) { spacing } else { half },
        raw.r
            - if edge(raw.r, work.r) {
                spacing
            } else {
                spacing - half
            },
        raw.b
            - if edge(raw.b, work.b) {
                spacing
            } else {
                spacing - half
            },
    );
    if r.w() < 20 {
        r.r = r.l + 20;
    }
    if r.h() < 20 {
        r.b = r.t + 20;
    }
    r
}

/// Zone in pixels without spacing.
pub fn zone_to_px_raw(z: &Zone, work: Rect) -> Rect {
    let w = work.w() as f64;
    let h = work.h() as f64;
    Rect::new(
        work.l + (z.x * w).round() as i32,
        work.t + (z.y * h).round() as i32,
        work.l + (z.right() * w).round() as i32,
        work.t + (z.bottom() * h).round() as i32,
    )
}

pub fn px_to_zone(r: Rect, work: Rect) -> Zone {
    let w = work.w().max(1) as f64;
    let h = work.h().max(1) as f64;
    Zone::new(
        (r.l - work.l) as f64 / w,
        (r.t - work.t) as f64 / h,
        r.w() as f64 / w,
        r.h() as f64 / h,
    )
}

/// The zone under the cursor: the smallest zone containing it, or else the nearest
/// zone within `max_dist` pixels.
pub fn pick_zone(zones: &[Rect], x: i32, y: i32, max_dist: i32) -> Option<usize> {
    let inside = zones
        .iter()
        .enumerate()
        .filter(|(_, z)| z.contains(x, y))
        .min_by_key(|(_, z)| z.area())
        .map(|(i, _)| i);
    if inside.is_some() {
        return inside;
    }
    zones
        .iter()
        .enumerate()
        .map(|(i, z)| (i, z.distance_to(x, y)))
        .filter(|&(_, d)| d <= max_dist)
        .min_by_key(|&(_, d)| d)
        .map(|(i, _)| i)
}

/// Zones covered when spanning from zone `a` to zone `b`: every zone that has at
/// least half its area inside the bounding box of the two.
pub fn span_selection(zones: &[Rect], a: usize, b: usize) -> Vec<usize> {
    let bbox = zones[a].union(&zones[b]);
    let mut sel: Vec<usize> = zones
        .iter()
        .enumerate()
        .filter(|(_, z)| z.area() > 0 && z.intersection(&bbox).area() * 2 >= z.area())
        .map(|(i, _)| i)
        .collect();
    for i in [a, b] {
        if !sel.contains(&i) {
            sel.push(i);
        }
    }
    sel.sort_unstable();
    sel
}

/// Bounding box of the selected zones. None when the selection is empty or refers to
/// a zone that no longer exists (for example after zones were deleted).
pub fn union_of(zones: &[Rect], sel: &[usize]) -> Option<Rect> {
    let mut acc: Option<Rect> = None;
    for &i in sel {
        let z = zones.get(i)?;
        acc = Some(acc.map_or(*z, |a| a.union(z)));
    }
    acc
}

/// Zones that best describe where a window at `r` sits: every zone with at least half
/// its area under the window, or else the single zone it overlaps most. Used to keep
/// windows in place when the layout's zones are edited and renumbered.
pub fn zones_under(zones: &[Rect], r: Rect, slack: i32) -> Vec<usize> {
    let grown = Rect::new(r.l - slack, r.t - slack, r.r + slack, r.b + slack);
    let covered: Vec<usize> = zones
        .iter()
        .enumerate()
        .filter(|(_, z)| z.area() > 0 && z.intersection(&grown).area() * 2 >= z.area())
        .map(|(i, _)| i)
        .collect();
    if !covered.is_empty() {
        return covered;
    }
    zones
        .iter()
        .enumerate()
        .map(|(i, z)| (i, z.intersection(&r).area()))
        .filter(|&(_, a)| a > 0)
        .max_by_key(|&(_, a)| a)
        .map(|(i, _)| vec![i])
        .unwrap_or_default()
}

/// Nearest candidate to `v`, or `v` itself when the list is empty.
pub fn nearest(cands: &[i32], v: i32) -> i32 {
    cands
        .iter()
        .copied()
        .min_by_key(|c| (c - v).abs())
        .unwrap_or(v)
}

/// Nearest candidate within `threshold`, otherwise `v` unchanged (magnet behaviour).
pub fn magnet(cands: &[i32], v: i32, threshold: i32) -> i32 {
    let n = nearest(cands, v);
    if (n - v).abs() <= threshold { n } else { v }
}

/// Step positions for a moving vertical edge (`horizontal == true` means the edge
/// moves along x). `opposite` is the zone's fixed edge on the same axis and `cross`
/// its size on the other axis, used to turn aspect ratios into positions.
pub struct StepInput<'a> {
    pub horizontal: bool,
    pub work: Rect,
    pub opposite: i32,
    pub cross: i32,
    pub moving_is_max: bool,
    pub fractions: &'a [f64],
    /// Aspect ratios with their names, like ("16:9", 1.777).
    pub ratios: &'a [(String, f64)],
    pub other_edges: &'a [i32],
    pub min_size: i32,
    /// Zone spacing: work edges move in by a full gap, fraction lines by half a gap.
    pub gap: i32,
}

#[cfg(test)]
pub fn step_candidates(s: &StepInput) -> Vec<i32> {
    step_candidates_labeled(s)
        .into_iter()
        .map(|(v, _)| v)
        .collect()
}

/// "1/2", "2/3" and so on for a screen fraction.
pub fn fraction_label(f: f64) -> String {
    for d in 2..=12u32 {
        let n = (f * d as f64).round();
        if (n / d as f64 - f).abs() < 1e-6 {
            return format!("{}/{}", n as u32, d);
        }
    }
    format!("{:.2}", f)
}

/// Step positions with a label each: a fraction ("1/2"), a ratio ("16:9"), "edge" for
/// the screen edge, or empty for another zone's edge. Sorted, one entry per position.
pub fn step_candidates_labeled(s: &StepInput) -> Vec<(i32, String)> {
    let (lo, hi) = if s.horizontal {
        (s.work.l, s.work.r)
    } else {
        (s.work.t, s.work.b)
    };
    let len = (hi - lo) as f64;
    let half = if s.moving_is_max {
        -(s.gap / 2)
    } else {
        s.gap - s.gap / 2
    };
    // Lower rank wins when two steps land on the same pixel.
    let mut c: Vec<(i32, u8, String)> = vec![
        (lo + s.gap, 3, "edge".into()),
        (hi - s.gap, 3, "edge".into()),
    ];
    c.extend(
        s.fractions
            .iter()
            .map(|f| (lo + (f * len).round() as i32 + half, 1, fraction_label(*f))),
    );
    for (name, r) in s.ratios {
        // Width = r * height for x edges, height = width / r for y edges.
        let size = if s.horizontal {
            s.cross as f64 * r
        } else {
            s.cross as f64 / r
        };
        let size = size.round() as i32;
        let v = if s.moving_is_max {
            s.opposite + size
        } else {
            s.opposite - size
        };
        c.push((v, 0, name.clone()));
    }
    c.extend(s.other_edges.iter().map(|&v| (v, 4, String::new())));
    c.retain(|&(v, _, _)| {
        v >= lo
            && v <= hi
            && if s.moving_is_max {
                v - s.opposite >= s.min_size
            } else {
                s.opposite - v >= s.min_size
            }
    });
    c.sort_by_key(|(v, rank, _)| (*v, *rank));
    c.dedup_by_key(|(v, _, _)| *v);
    c.into_iter().map(|(v, _, l)| (v, l)).collect()
}

/// Text for the aspect indicator, like "16:9 · 1920×1080", "≈16:10 · 1700×1080"
/// or "1.57:1 · 1700×1080" when nothing named is close.
pub fn aspect_label(w: i32, h: i32, ratios: &[(String, f64)]) -> String {
    if w <= 0 || h <= 0 {
        return format!("{w}×{h}");
    }
    let r = w as f64 / h as f64;
    let best = ratios
        .iter()
        .map(|(name, v)| (name, ((r - v) / v).abs()))
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    let name = match best {
        Some((n, d)) if d < 0.01 => n.clone(),
        Some((n, d)) if d < 0.03 => format!("≈{n}"),
        _ if r >= 1.0 => format!("{:.2}:1", r),
        _ => format!("1:{:.2}", 1.0 / r),
    };
    format!("{name} · {w}×{h}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn gap_frames_of_neighbours_meet_and_reach_the_screen_edge() {
        let work = Rect::new(0, 0, 1000, 500);
        for spacing in [9, 10] {
            let left = zone_to_px(&Zone::new(0., 0., 0.5, 1.), work, spacing);
            let right = zone_to_px(&Zone::new(0.5, 0., 0.5, 1.), work, spacing);
            let a = gap_frame(left, work, spacing, 0);
            let b = gap_frame(right, work, spacing, 0);
            let outer = |f: &[Rect]| {
                f.iter().fold(f[0], |u, s| {
                    Rect::new(u.l.min(s.l), u.t.min(s.t), u.r.max(s.r), u.b.max(s.b))
                })
            };
            assert_eq!(outer(&a), Rect::new(0, 0, 500, 500));
            assert_eq!(outer(&b), Rect::new(500, 0, 1000, 500));
            let area: i32 = a.iter().chain(&b).map(|s| s.w() * s.h()).sum();
            let windows = left.w() * left.h() + right.w() * right.h();
            assert_eq!(area + windows, work.w() * work.h(), "spacing {spacing}");
        }
        assert!(gap_frame(work, work, 0, 8).is_empty());
    }

    #[test]
    fn gap_frames_never_spill_into_a_taskbar_or_another_display() {
        let work = Rect::new(-1920, 0, 0, 1040);
        for spacing in [1, 2, 9, 25, 50] {
            for r in [Rect::new(-1921, 12, 2, 1042), Rect::new(-30, 1010, 5, 1050)] {
                let strips = gap_frame(r, work, spacing, 9);
                assert!(!strips.is_empty());
                assert!(strips.iter().all(|s| s.intersection(&work) == *s));
            }
        }
        assert!(gap_frame(Rect::new(0, 0, 25, 25), work, 10, 9).is_empty());
    }

    #[test]
    fn gap_frames_reach_under_the_window_corners_but_stay_in_their_cell() {
        let work = Rect::new(0, 0, 1000, 500);
        let r = zone_to_px(&Zone::new(0., 0., 0.5, 1.), work, 10);
        let strips = gap_frame(r, work, 10, 8);
        let covered = |x, y| {
            strips
                .iter()
                .any(|s| x >= s.l && x < s.r && y >= s.t && y < s.b)
        };
        // Every corner of the window, where rounding shows what is behind it.
        for (x, y) in [
            (r.l, r.t),
            (r.r - 1, r.t),
            (r.l, r.b - 1),
            (r.r - 1, r.b - 1),
        ] {
            assert!(covered(x, y));
        }
        assert!(!covered(r.l + 8, r.t + 8));
        assert!(strips.iter().all(|s| s.r <= 500));
    }

    use super::*;

    const WORK: Rect = Rect::new(0, 0, 1200, 800);

    #[test]
    fn spacing_is_full_at_edges_and_split_between_zones() {
        let left = zone_to_px(&Zone::new(0.0, 0.0, 0.5, 1.0), WORK, 8);
        let right = zone_to_px(&Zone::new(0.5, 0.0, 0.5, 1.0), WORK, 8);
        assert_eq!(left, Rect::new(8, 8, 596, 792));
        assert_eq!(right, Rect::new(604, 8, 1192, 792));
        assert_eq!(right.l - left.r, 8);
    }

    #[test]
    fn zone_round_trip() {
        let z = Zone::new(0.25, 0.5, 0.5, 0.25);
        let px = zone_to_px_raw(&z, WORK.offset(100, 50));
        let back = px_to_zone(px, WORK.offset(100, 50));
        assert!((back.x - z.x).abs() < 1e-9 && (back.h - z.h).abs() < 1e-9);
    }

    #[test]
    fn picks_smallest_containing_then_nearest() {
        let zones = [
            Rect::new(0, 0, 600, 800),
            Rect::new(100, 100, 200, 200),
            Rect::new(700, 0, 1200, 800),
        ];
        assert_eq!(pick_zone(&zones, 150, 150, 40), Some(1));
        assert_eq!(pick_zone(&zones, 50, 50, 40), Some(0));
        assert_eq!(pick_zone(&zones, 650, 400, 60), Some(0));
        assert_eq!(pick_zone(&zones, 650, 400, 10), None);
    }

    #[test]
    fn span_covers_zones_between() {
        let zones = [
            Rect::new(0, 0, 400, 800),
            Rect::new(400, 0, 800, 800),
            Rect::new(800, 0, 1200, 800),
        ];
        assert_eq!(span_selection(&zones, 0, 2), vec![0, 1, 2]);
        assert_eq!(span_selection(&zones, 1, 2), vec![1, 2]);
        assert_eq!(
            union_of(&zones, &[1, 2]),
            Some(Rect::new(400, 0, 1200, 800))
        );
    }

    #[test]
    fn union_ignores_missing_zones_safely() {
        let zones = [Rect::new(0, 0, 10, 10)];
        assert_eq!(union_of(&zones, &[0, 3]), None);
        assert_eq!(union_of(&zones, &[]), None);
    }

    #[test]
    fn zones_under_follows_a_split() {
        // A window that filled the old middle column now covers both halves of it.
        let zones = [
            Rect::new(0, 0, 400, 800),
            Rect::new(400, 0, 600, 800),
            Rect::new(600, 0, 800, 800),
        ];
        assert_eq!(
            zones_under(&zones, Rect::new(404, 4, 796, 796), 8),
            vec![1, 2]
        );
        assert_eq!(zones_under(&zones, Rect::new(380, 0, 420, 800), 0), vec![1]);
    }

    #[test]
    fn step_candidates_include_fractions_and_ratios() {
        let s = StepInput {
            horizontal: true,
            work: WORK,
            opposite: 0,
            cross: 450,
            moving_is_max: true,
            fractions: &[0.5],
            ratios: &[("16:9".to_string(), 16.0 / 9.0)],
            other_edges: &[],
            min_size: 50,
            gap: 0,
        };
        let c = step_candidates(&s);
        assert_eq!(c, vec![600, 800, 1200]);
        assert_eq!(nearest(&c, 700), 600);
        assert_eq!(magnet(&c, 700, 50), 700);
        let labeled = step_candidates_labeled(&s);
        assert_eq!(labeled[0].1, "1/2");
        assert_eq!(labeled[1].1, "16:9");
        assert_eq!(labeled[2].1, "edge");
        assert_eq!(fraction_label(2.0 / 3.0), "2/3");
    }

    #[test]
    fn aspect_labels() {
        let r = vec![("16:9".to_string(), 16.0 / 9.0), ("16:10".to_string(), 1.6)];
        assert_eq!(aspect_label(1920, 1080, &r), "16:9 · 1920×1080");
        assert_eq!(aspect_label(1500, 1080, &r), "1.39:1 · 1500×1080");
        assert_eq!(aspect_label(1760, 1080, &r), "≈16:10 · 1760×1080");
        assert_eq!(aspect_label(1080, 1500, &r), "1:1.39 · 1080×1500");
    }
}
