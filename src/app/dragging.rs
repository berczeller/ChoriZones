use super::*;

impl App {
    pub(super) fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
            }
            overlay::hide_now();
            overlay::hide_indicator();
        }
    }

    pub(super) fn drag_start(&mut self, hwnd: HWND) {
        if self.settings().paused || editor::is_open() || !win::is_manageable(hwnd) {
            return;
        }
        if memory::excluded(hwnd, self.settings()) {
            return;
        }
        self.guards.remove(&hwnd_key(hwnd));
        self.pending_restore.remove(&hwnd_key(hwnd));
        let Some(start_rect) = win::visible_rect(hwnd) else {
            return;
        };
        let cursor = win::cursor_pos();
        // A maximized window can only be moved: Windows restores it as the drag starts.
        let start_zoomed = win::is_zoomed(hwnd);
        let start_rect = if start_zoomed {
            win::restored_size_rect(hwnd).unwrap_or(start_rect)
        } else {
            start_rect
        };
        let mode = if start_zoomed {
            Mode::Move
        } else {
            detect_mode(hwnd, cursor)
        };
        self.drag = Some(DragState {
            hwnd,
            start_rect,
            start_cursor: cursor,
            mode,
            mon: None,
            zones: Vec::new(),
            selection: Vec::new(),
            anchor: None,
            last_pick: None,
            last_resize: None,
            stepped_aside: false,
            free: false,
            win_snap: win::windows_snap_enabled(),
            moved: false,
            start_zoomed,
        });
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_DRAG, 15, None);
        }
    }

    pub(super) fn drag_tick(&mut self) {
        let Some(mut d) = self.drag.take() else {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
            }
            return;
        };
        if !win::is_window(d.hwnd) {
            overlay::hide();
            overlay::hide_indicator();
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
            }
            return;
        }
        let (x, y) = win::cursor_pos();
        if d.mode == Mode::Unknown {
            if let Some(r) = win::visible_rect(d.hwnd)
                && ((r.w() - d.start_rect.w()).abs() > 2 || (r.h() - d.start_rect.h()).abs() > 2)
                && !win::is_zoomed(d.hwnd)
            {
                d.mode = Mode::Resize;
            } else if (x - d.start_cursor.0).abs() > 4 || (y - d.start_cursor.1).abs() > 4 {
                d.mode = Mode::Move;
            }
        }
        // Some apps answer the hit test oddly (custom frames, DPI-unaware apps); a frame
        // that changes size is a resize whatever the hit test said.
        // The cursor must also sit on an edge: Windows shrinks some windows back to their
        // old size when you start moving them (after a Windows snap), and that is a move.
        if d.mode == Mode::Move
            && !d.start_zoomed
            && let Some(r) = win::visible_rect(d.hwnd)
            && ((r.w() - d.start_rect.w()).abs() > 2 || (r.h() - d.start_rect.h()).abs() > 2)
            && looks_like_resize(d.start_rect, r)
            && near_edge(r, x, y, 12)
        {
            d.mode = Mode::Resize;
            d.selection.clear();
            overlay::hide();
        }
        match d.mode {
            Mode::Move => self.tick_move(&mut d, x, y),
            Mode::Resize => self.tick_resize(&mut d, x, y),
            Mode::Unknown => {}
        }
        self.drag = Some(d);
    }

    pub(super) fn tick_move(&mut self, d: &mut DragState, x: i32, y: i32) {
        if !d.moved {
            // A click on the title bar starts the move loop too; wait for real movement.
            if (x - d.start_cursor.0).abs() <= 4 && (y - d.start_cursor.1).abs() <= 4 {
                return;
            }
            d.moved = true;
        }
        let s = self.settings();
        d.free = win::mod_down(s.free_drop_key);
        let Some(mi) = monitors::index_at(&self.monitors, x, y) else {
            return;
        };
        if d.mon != Some(mi) {
            d.last_pick = None;
            d.selection.clear();
            d.mon = Some(mi);
            d.zones = self.zones_px(mi);
            d.anchor = None;
        }
        let m = &self.monitors[mi];
        d.stepped_aside = s.step_aside_for_windows_snap
            && d.win_snap
            && in_windows_snap_strip(m, x, y, s.step_aside_strip);
        if d.free || d.stepped_aside || d.zones.is_empty() {
            d.last_pick = None;
            d.selection.clear();
            d.anchor = None;
            if d.stepped_aside {
                // Get out of the way at once so Windows' Snap Layouts bar is fully visible.
                overlay::hide_now();
            } else {
                overlay::hide();
            }
            return;
        }
        let pick = geom::pick_zone(&d.zones, x, y, m.scale(s.highlight_distance.max(0)));
        let span = win::mod_down(s.span_key);
        if d.last_pick == Some((pick, span)) {
            return;
        }
        d.last_pick = Some((pick, span));
        if span {
            if d.anchor.is_none() {
                d.anchor = pick.or(d.selection.first().copied());
            }
            d.selection = match (d.anchor, pick) {
                (Some(a), Some(b)) => geom::span_selection(&d.zones, a, b),
                (Some(a), None) => vec![a],
                _ => Vec::new(),
            };
        } else {
            d.anchor = None;
            d.selection.clear();
            d.selection.extend(pick);
        }
        let label = if s.show_aspect_indicator {
            geom::union_of(&d.zones, &d.selection)
                .map(|u| geom::aspect_label(u.w(), u.h(), &self.visuals.ratios))
        } else {
            None
        };
        let (zone_color, highlight_color) = self.colors();
        overlay::show(OverlayModel {
            monitor: m.rect,
            dpi: m.dpi,
            zones: d.zones.clone(),
            highlight: d.selection.clone(),
            numbers: s.show_zone_numbers,
            label,
            banner: None,
            guides: Vec::new(),
            zone_color,
            highlight_color,
            alpha: s.overlay_opacity,
            animate: s.animations,
        });
    }

    pub(super) fn drag_end(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
        }
        overlay::hide();
        overlay::hide_indicator();

        let Some(d) = self.drag.take() else { return };
        let k = hwnd_key(d.hwnd);
        match d.mode {
            Mode::Move if !d.moved => {}
            Mode::Move => {
                if d.stepped_aside {
                    // Windows handled this drop with its own snapping. Once it has placed
                    // the window, give it ChoriZones spacing and corners.
                    self.forget_snap(k);
                    self.windows_snap_until = Some(Instant::now() + Duration::from_secs(20));
                    let original = (d.start_rect.w(), d.start_rect.h());
                    self.schedule(
                        Duration::from_millis(450),
                        Task::AdoptWindowsSnap(k, original, 0),
                    );
                } else if !d.free && !d.selection.is_empty() {
                    if let Some(mi) = d.mon {
                        self.snap_to(d.hwnd, mi, d.selection, Some(d.start_rect));
                    }
                } else {
                    self.unsnap_after_drag(d.hwnd);
                    self.record(d.hwnd);
                }
            }
            Mode::Resize => self.resize_end(&d),
            Mode::Unknown => {}
        }
    }
}
/// A resize keeps at least one edge fixed on each axis; Windows restoring a snapped
/// window's size as a move starts, or a DPI change between monitors, moves both.
pub(super) fn looks_like_resize(start: Rect, now: Rect) -> bool {
    let same = |a: i32, b: i32| (a - b).abs() <= 2;
    (same(start.l, now.l) || same(start.r, now.r)) && (same(start.t, now.t) || same(start.b, now.b))
}

/// True when (x, y) is within `px` of one of the rectangle's edges.
fn near_edge(r: Rect, x: i32, y: i32, px: i32) -> bool {
    let inside_x = x >= r.l - px && x <= r.r + px;
    let inside_y = y >= r.t - px && y <= r.b + px;
    (inside_y && ((x - r.l).abs() <= px || (x - r.r).abs() <= px))
        || (inside_x && ((y - r.t).abs() <= px || (y - r.b).abs() <= px))
}

/// The screen fraction a Windows-snapped frame occupies (halves, thirds, quarters and
/// their combinations), or None when the frame doesn't sit on those lines.
pub(super) fn windows_snap_zone(r: Rect, work: Rect, tol: i32) -> Option<config::Zone> {
    const F: [f64; 7] = [0.0, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0];
    let snap = |v: i32, lo: i32, len: i32| {
        F.iter()
            .copied()
            .find(|f| (lo + (f * len as f64).round() as i32 - v).abs() <= tol)
    };
    let l = snap(r.l, work.l, work.w())?;
    let rr = snap(r.r, work.l, work.w())?;
    let t = snap(r.t, work.t, work.h())?;
    let b = snap(r.b, work.t, work.h())?;
    (rr > l && b > t && !(l == 0.0 && rr == 1.0 && t == 0.0 && b == 1.0))
        .then(|| config::Zone::new(l, t, rr - l, b - t))
}

/// Tells a move from a resize by asking the window what is under the cursor.
fn detect_mode(hwnd: HWND, cursor: (i32, i32)) -> Mode {
    let lp = LPARAM(((cursor.1 as i16 as u16 as isize) << 16) | (cursor.0 as i16 as u16 as isize));
    let mut result = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NCHITTEST,
            WPARAM(0),
            lp,
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut result),
        )
    };
    if ok.0 != 0 {
        return match result as u32 {
            10..=17 => Mode::Resize, // HTLEFT .. HTBOTTOMRIGHT
            // Caption, tab strips and custom title bars all move the window.
            _ => Mode::Move,
        };
    }
    Mode::Unknown
}

/// True when the cursor is in a strip where Windows' own snapping takes over: the top
/// edge (Snap Layouts flyout) and the left/right edges, but only outer screen edges.
fn in_windows_snap_strip(m: &Monitor, x: i32, y: i32, strip: i32) -> bool {
    let w = m.scale(strip.max(0));
    if w == 0 {
        return false;
    }
    let outer_top = !monitors::point_on_any(x, m.rect.t - 1);
    let top = y < m.rect.t + w && outer_top;
    // Windows 11's Snap Layouts bar drops down at the top centre of the monitor (about
    // 400 x 55 px at 100%) before the cursor reaches the edge. Over it, let Windows
    // handle the drop so the two never act at once.
    let (cx, _) = m.rect.center();
    let flyout = outer_top
        && win::snap_bar_enabled()
        && (x - cx).abs() < m.scale(320)
        && y < m.rect.t + m.scale(80);
    let left = x < m.rect.l + w && !monitors::point_on_any(m.rect.l - 1, y);
    let right = x >= m.rect.r - w && !monitors::point_on_any(m.rect.r, y);
    top || flyout || left || right
}
