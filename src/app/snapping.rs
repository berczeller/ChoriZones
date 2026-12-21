use super::*;

impl App {
    /// Snaps a window to the union of `sel` zones on monitor `mi`.
    pub(super) fn snap_to(&mut self, hwnd: HWND, mi: usize, sel: Vec<usize>, before: Option<Rect>) {
        let zones = self.zones_px(mi);
        let Some(target) = geom::union_of(&zones, &sel).map(|z| win::fit_in_zone(hwnd, z)) else {
            return;
        };
        let k = hwnd_key(hwnd);
        let original = match self.snapped.get(&k) {
            Some(info) => info.original,
            None => {
                let r = before.or_else(|| win::visible_rect(hwnd)).unwrap_or(target);
                (r.w(), r.h())
            }
        };
        win::set_visible_rect(hwnd, target);
        self.apply_look(hwnd);
        self.snapped.insert(
            k,
            SnapInfo {
                monitor_key: self.monitors[mi].key.clone(),
                zones: sel,
                rect: target,
                original,
            },
        );
        self.pulse(mi, target);
        self.record(hwnd);
    }

    /// Applies ChoriZones spacing and corners to a window that Windows snapped (Snap
    /// Layouts flyout, edge snap or Snap Assist), when its frame sits on screen fractions.
    pub(super) fn adopt_windows_snap(&mut self, hwnd: HWND, original: (i32, i32), tries: u8) {
        let s = self.settings();
        if s.paused || !s.apply_to_windows_snap || !win::is_manageable(hwnd) || win::is_zoomed(hwnd)
        {
            self.record(hwnd);
            return;
        }
        let Some(r) = win::visible_rect(hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
            return;
        };
        let m = self.monitors[mi].clone();
        let Some(zone) = windows_snap_zone(r, m.work, m.scale(6)) else {
            self.record(hwnd);
            return;
        };
        let spacing = self.spacing_px(&m);
        let target = Monitor::clip_to_outer_edges(&m, geom::zone_to_px(&zone, m.work, spacing));
        if target != r {
            win::set_visible_rect(hwnd, target);
            // Windows may still be finishing its snap animation; check again shortly.
            if win::visible_rect(hwnd) != Some(target) && tries < 2 {
                self.schedule(
                    Duration::from_millis(350),
                    Task::AdoptWindowsSnap(hwnd_key(hwnd), original, tries + 1),
                );
                return;
            }
        }
        self.apply_look(hwnd);
        let actual = win::visible_rect(hwnd).unwrap_or(target);
        self.snapped.insert(
            hwnd_key(hwnd),
            SnapInfo {
                monitor_key: m.key.clone(),
                zones: Vec::new(),
                rect: actual,
                original,
            },
        );
        self.record(hwnd);
    }

    pub(super) fn unsnap_after_drag(&mut self, hwnd: HWND) {
        let Some(info) = self.forget_snap(hwnd_key(hwnd)) else {
            return;
        };
        if !self.settings().restore_size_on_unsnap {
            return;
        }
        let Some(r) = win::visible_rect(hwnd) else {
            return;
        };
        let (w, h) = info.original;
        if w <= 0 || h <= 0 || (w == r.w() && h == r.h()) {
            return;
        }
        // Keep the spot you grabbed under the cursor.
        let (cx, _) = win::cursor_pos();
        let rel = if r.w() > 0 {
            (cx - r.l) as f64 / r.w() as f64
        } else {
            0.5
        };
        let l = cx - (rel * w as f64).round() as i32;
        win::set_visible_rect(hwnd, Rect::new(l, r.t, l + w, r.t + h));
    }

    /// Shows the zones of a monitor with a caption for a moment.
    pub(super) fn flash(&self, mi: usize, banner: &str) {
        let m = &self.monitors[mi];
        let (zone_color, highlight_color) = self.colors();
        overlay::show(OverlayModel {
            monitor: m.rect,
            dpi: m.dpi,
            zones: self.zones_px(mi),
            highlight: Vec::new(),
            numbers: self.settings().show_zone_numbers,
            label: None,
            banner: Some(banner.to_string()),
            guides: Vec::new(),
            zone_color,
            highlight_color,
            alpha: self.settings().overlay_opacity,
            animate: self.settings().animations,
        });
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_BANNER, 900, None);
        }
    }

    /// Treats one window as snapped when its frame sits exactly on a zone.
    pub(super) fn adopt_if_in_zone(&mut self, hwnd: HWND) {
        let Some(r) = win::visible_rect(hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
            return;
        };
        let zones = self.zones_px(mi);
        if let Some(i) = zones.iter().position(|z| geom::rects_close(*z, r, 3)) {
            self.apply_look(hwnd);
            self.snapped.insert(
                hwnd_key(hwnd),
                SnapInfo {
                    monitor_key: self.monitors[mi].key.clone(),
                    zones: vec![i],
                    rect: r,
                    original: (r.w(), r.h()),
                },
            );
        }
    }

    /// Treats windows whose frame already matches a zone exactly as snapped, so they
    /// follow layout edits and linked resizing after ChoriZones restarts.
    pub(super) fn adopt_existing(&mut self) {
        for h in win::top_level_windows() {
            let k = hwnd_key(h);
            if self.snapped.contains_key(&k) || !win::is_manageable(h) || win::is_zoomed(h) {
                continue;
            }
            let Some(r) = win::visible_rect(h) else {
                continue;
            };
            let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
                continue;
            };
            let zones = self.zones_px(mi);
            let close = |a: &Rect| {
                (a.l - r.l).abs() <= 2
                    && (a.t - r.t).abs() <= 2
                    && (a.r - r.r).abs() <= 2
                    && (a.b - r.b).abs() <= 2
            };
            if let Some(i) = zones.iter().position(close) {
                self.snapped.insert(
                    k,
                    SnapInfo {
                        monitor_key: self.monitors[mi].key.clone(),
                        zones: vec![i],
                        rect: r,
                        original: (r.w(), r.h()),
                    },
                );
            }
        }
    }

    /// Moves windows snapped on a monitor into the zones of its current layout. With
    /// `by_geometry`, windows keep their place (zones renumbered by edits); otherwise
    /// they keep their zone numbers (switching to a different layout).
    pub(super) fn reflow(&mut self, monitor_key: &str, by_geometry: bool) {
        let Some(mi) = self.mon_index_by_key(monitor_key) else {
            return;
        };
        let zones = self.zones_px(mi);
        let items: Vec<(isize, SnapInfo)> = self
            .snapped
            .iter()
            .filter(|(_, i)| i.monitor_key == monitor_key)
            .map(|(k, i)| (*k, i.clone()))
            .collect();
        let look = self.seamless_wanted();
        for (k, info) in items {
            let h = hwnd_from(k);
            if !win::is_window(h) {
                self.snapped.remove(&k);
                continue;
            }
            if info.zones.is_empty() {
                // Snapped by Windows, not to a ChoriZones zone: leave it where it is.
                continue;
            }
            // Maximized, minimized or moved by other means (Win+Arrow, title-bar
            // double-click) since it was snapped: it is no longer in the zone.
            if win::is_zoomed(h) || win::is_iconic(h) {
                continue;
            }
            if win::visible_rect(h).is_none_or(|r| !geom::rects_close(r, info.rect, 2)) {
                self.forget_snap(k);
                continue;
            }
            let sel = if by_geometry {
                let slack = self.spacing_px(&self.monitors[mi]).abs() + 2;
                geom::zones_under(&zones, info.rect, slack)
            } else {
                info.zones.clone()
            };
            match geom::union_of(&zones, &sel) {
                Some(zone) => {
                    let target = win::fit_in_zone(h, zone);
                    win::set_visible_rect(h, target);
                    if look {
                        self.apply_look(h);
                    } else {
                        win::set_seamless(h, false);
                    }
                    if let Some(i) = self.snapped.get_mut(&k) {
                        i.rect = target;
                        i.zones = sel;
                    }
                }
                None => {
                    self.forget_snap(k);
                }
            }
        }
    }
}
