use super::*;

impl App {
    pub(super) fn restores_enabled(&self) -> bool {
        let s = self.settings();
        !s.paused && s.remember_positions && s.restore_new_windows
    }
    pub(super) fn cancel_restores(&mut self) {
        self.tasks
            .retain(|(_, task)| !matches!(task, Task::Restore(..) | Task::Guard(_)));
        self.arm_tasks();
        self.pending_restore.clear();
        self.guards.clear();
        self.seen.clear();
    }
    pub(super) fn on_show(&mut self, hwnd: HWND) {
        if !self.restores_enabled() {
            return;
        }
        let k = hwnd_key(hwnd);
        // Windows that hide to the tray (Discord, for example) are shown again later as the
        // same window, so a show restores again; only bursts of show events are skipped.
        if self
            .seen
            .get(&k)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
            || !win::is_manageable(hwnd)
        {
            return;
        }
        self.seen.insert(k, Instant::now());
        self.pending_restore.insert(k);
        // Explorer fills in the folder a little later than other apps finish their layout.
        let delay = if win::class_name(hwnd) == "CabinetWClass" {
            450
        } else {
            250
        };
        self.schedule(Duration::from_millis(delay), Task::Restore(k, 0));
    }

    pub(super) fn record(&mut self, hwnd: HWND) {
        let s = self.settings();
        if s.paused || !s.remember_positions {
            return;
        }
        let k = hwnd_key(hwnd);
        if self.pending_restore.contains(&k) || self.drag.as_ref().is_some_and(|d| d.hwnd == hwnd) {
            return;
        }
        // Fixed-size windows are dialogs (sign-in boxes, pop-ups). They share the app's key,
        // so saving their small frame would shrink the app's main window next time.
        if !win::is_manageable(hwnd) || win::is_iconic(hwnd) || !win::is_resizable(hwnd) {
            return;
        }
        let Some(key) = memory::window_key(hwnd, s) else {
            return;
        };
        let Some(r) = win::visible_rect(hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
            return;
        };
        let m = &self.monitors[mi];
        let maximized = win::is_zoomed(hwnd);
        let zones_now = self.zones_px(mi);
        let info = self.snapped.get(&k).filter(|i| {
            // After a linked resize the window no longer fills its zones; remember the rect.
            geom::union_of(&zones_now, &i.zones).is_some_and(|u| {
                (u.l - r.l).abs() <= 2
                    && (u.t - r.t).abs() <= 2
                    && (u.r - r.r).abs() <= 2
                    && (u.b - r.b).abs() <= 2
            })
        });
        let entry = Entry {
            monitor: m.key.clone(),
            rect: geom::px_to_zone(if maximized { m.work } else { r }, m.work),
            maximized,
            zones: info
                .filter(|i| i.monitor_key == m.key)
                .map(|i| i.zones.clone())
                .unwrap_or_default(),
            layout_id: self.config.monitor_layouts.get(&m.key).copied(),
            updated: 0,
        };
        if self.store.get(&key, &self.fingerprint).is_some_and(|e| {
            e.rect == entry.rect && e.zones == entry.zones && e.maximized == entry.maximized
        }) {
            return;
        }
        let fp = self.fingerprint.clone();
        self.store.set(key, fp, entry);
        self.mark_store_dirty();
    }

    pub(super) fn restore(&mut self, hwnd: HWND, tries: u8) {
        let k = hwnd_key(hwnd);
        if !self.restores_enabled()
            || !self.pending_restore.contains(&k)
            || self.drag.as_ref().is_some_and(|d| d.hwnd == hwnd)
        {
            self.pending_restore.remove(&k);
            return;
        }
        if !win::is_manageable(hwnd) {
            // Some apps show their window before it is drawn (cloaked) or before it has
            // its frame, and finish it a moment later. Try again for a few seconds.
            if tries < 8 && win::is_visible(hwnd) {
                self.schedule(Duration::from_millis(300), Task::Restore(k, tries + 1));
            } else {
                self.pending_restore.remove(&k);
            }
            return;
        }
        self.pending_restore.remove(&k);
        // Dialogs are placed by their app; only main, resizable windows are restored.
        if !win::is_resizable(hwnd) {
            return;
        }
        let Some(key) = memory::window_key(hwnd, self.settings()) else {
            return;
        };
        let entry = self
            .store
            .get(&key, &self.fingerprint)
            .cloned()
            .or_else(|| {
                let old = memory::legacy_key(hwnd, self.settings())?;
                self.store.get(&old, &self.fingerprint).cloned()
            });
        let Some(entry) = entry else {
            return;
        };
        let Some(mi) = self.mon_index_by_key(&entry.monitor) else {
            return;
        };
        // A second window of an app that already has one open (a new browser window, a
        // Steam pop-up) would land right on top of the first one.
        let settings = self.settings();
        let another_open = win::top_level_windows().into_iter().any(|h| {
            h != hwnd
                && win::is_manageable(h)
                && win::is_resizable(h)
                && memory::window_key(h, settings).as_deref() == Some(key.as_str())
        });
        if another_open {
            return;
        }
        let m = self.monitors[mi].clone();
        let layout_now = self.config.monitor_layouts.get(&m.key).copied();
        let zones = self.zones_px(mi);
        if !entry.maximized
            && !entry.zones.is_empty()
            && entry.layout_id == layout_now
            && entry.zones.iter().all(|&i| i < zones.len())
        {
            self.snap_to(hwnd, mi, entry.zones.clone(), None);
            if let Some(info) = self.snapped.get(&k) {
                let target = info.rect;
                self.start_guard(hwnd, target);
            }
            return;
        }
        let target = geom::zone_to_px_raw(&entry.rect, m.work);
        win::set_visible_rect(hwnd, target);
        if !entry.maximized {
            self.adopt_if_in_zone(hwnd);
            let target = self.snapped.get(&k).map_or(target, |i| i.rect);
            self.start_guard(hwnd, target);
        }
        if entry.maximized {
            unsafe {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
        }
    }

    /// Some apps (Electron apps like Discord, among others) apply their own saved bounds a
    /// moment after their window appears, undoing the restore. For a few seconds, put the
    /// window back if it moves without the user dragging it.
    /// The guard holds the rect ChoriZones meant to set, not the one read back right
    /// after, which may still be the app's own while it is busy starting up.
    pub(super) fn start_guard(&mut self, hwnd: HWND, target: Rect) {
        let k = hwnd_key(hwnd);
        self.guards
            .insert(k, (target, Instant::now() + Duration::from_millis(3200)));
        for ms in [500, 1200, 2000, 3000] {
            self.schedule(Duration::from_millis(ms), Task::Guard(k));
        }
    }

    pub(super) fn guard(&mut self, k: isize) {
        let Some(&(target, until)) = self.guards.get(&k) else {
            return;
        };
        if Instant::now() > until {
            self.guards.remove(&k);
            return;
        }
        let h = hwnd_from(k);
        if !win::is_window(h) || win::is_zoomed(h) || win::is_iconic(h) {
            return;
        }
        if win::visible_rect(h).is_some_and(|r| !geom::rects_close(r, target, 3)) {
            win::set_visible_rect(h, target);
            if self.snapped.contains_key(&k) {
                self.apply_look(h);
            }
        }
    }
}
