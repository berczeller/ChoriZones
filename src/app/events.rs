use super::*;

impl App {
    pub(super) fn on_event(&mut self, event: u32, hwnd: HWND) {
        match event {
            EVENT_SYSTEM_MOVESIZESTART => self.drag_start(hwnd),
            EVENT_SYSTEM_MOVESIZEEND => {
                if self.drag.as_ref().is_some_and(|d| d.hwnd == hwnd) {
                    self.drag_end();
                }
            }
            EVENT_OBJECT_SHOW => self.on_show(hwnd),
            EVENT_OBJECT_DESTROY => {
                let k = hwnd_key(hwnd);
                self.seen.remove(&k);
                self.guards.remove(&k);
                self.snapped.remove(&k);
                self.gap_borders.remove(&k);
                self.tasks.retain(|(_, task)| match task {
                    Task::Restore(id, _)
                    | Task::Guard(id)
                    | Task::TuneBorder(id)
                    | Task::AdoptWindowsSnap(id, ..) => *id != k,
                });
                self.pending_restore.remove(&k);
            }
            EVENT_SYSTEM_FOREGROUND => {
                let prev = self.last_foreground;
                self.last_foreground = hwnd_key(hwnd);
                // After a Windows snap, Snap Assist lets you pick a window for the other
                // half; the pick becomes the foreground window.
                if self.windows_snap_until.is_some_and(|t| Instant::now() < t)
                    && hwnd_key(hwnd) != prev
                    && !self.snapped.contains_key(&hwnd_key(hwnd))
                {
                    self.schedule(
                        Duration::from_millis(450),
                        Task::AdoptWindowsSnap(hwnd_key(hwnd), (0, 0), 0),
                    );
                }
                if prev != 0 && prev != hwnd_key(hwnd) {
                    // Catches moves made without dragging, like Win+Arrow.
                    self.record(hwnd_from(prev));
                }
            }
            _ => {}
        }
    }
}
fn defer(hwnd: HWND, msg: u32, wp: usize) {
    DEFERRED.with(|d| {
        let mut d = d.borrow_mut();
        if !d.contains(&(msg, wp)) {
            d.push((msg, wp));
        }
    });
    unsafe {
        SetTimer(Some(hwnd), TIMER_RETRY, 50, None);
    }
}

pub(super) unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // Only whole windows, never their child objects (carets, scrollbars and so on).
    if id_object != 0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    // Ignore gap-only notifications from unrelated windows and during a tracked drag.
    if matches!(
        event,
        EVENT_OBJECT_HIDE
            | EVENT_SYSTEM_MINIMIZESTART
            | EVENT_SYSTEM_MINIMIZEEND
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
            | EVENT_OBJECT_LOCATIONCHANGE
    ) && with_app(|a| {
        a.gaps_enabled()
            && a.snapped.contains_key(&hwnd_key(hwnd))
            && a.drag.as_ref().is_none_or(|d| d.hwnd != hwnd)
    }) == Some(false)
    {
        return;
    }
    let post = EVENTS.with(|e| {
        let mut e = e.borrow_mut();
        e.0.push_back((event, hwnd_key(hwnd)));
        let first = !e.1;
        e.1 = true;
        first
    });
    if post {
        unsafe {
            let _ = PostMessageW(Some(main_hwnd()), WM_EVENTS, WPARAM(0), LPARAM(0));
        }
    }
}

fn process_events(hwnd: HWND) {
    let events: Vec<(u32, isize)> = EVENTS.with(|e| {
        let mut e = e.borrow_mut();
        e.1 = false;
        e.0.drain(..).collect()
    });
    if events.is_empty() {
        return;
    }
    let done = with_gap_refresh(|a| {
        for (ev, h) in &events {
            a.on_event(*ev, hwnd_from(*h));
        }
    });
    if done.is_none() {
        // App state was busy (a menu was open); put the events back and retry shortly.
        EVENTS.with(|e| {
            let mut e = e.borrow_mut();
            for ev in events.into_iter().rev() {
                e.0.push_front(ev);
            }
        });
        unsafe {
            SetTimer(Some(hwnd), TIMER_RETRY, 50, None);
        }
    }
}

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_EVENTS => {
            process_events(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_DRAG => {
                    with_app(|a| a.drag_tick());
                }
                TIMER_TASKS => {
                    with_gap_refresh(|a| a.run_tasks());
                }
                TIMER_SAVE => {
                    // Only stop the timer once the save actually ran.
                    let ran = with_app(|a| {
                        if a.store_dirty {
                            match a.store.save(&config::positions_path()) {
                                Ok(()) => a.store_dirty = false,
                                Err(e) => win::log(&format!("could not save positions: {e}")),
                            }
                        }
                    });
                    if ran.is_some() {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_SAVE);
                        }
                    }
                }
                TIMER_BANNER => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_BANNER);
                    }
                    let dragging = with_app(|a| a.drag.is_some()).unwrap_or(false);
                    if !dragging {
                        overlay::hide();
                    }
                }
                TIMER_UPDATE => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_UPDATE);
                        SetTimer(Some(hwnd), TIMER_UPDATE, UPDATE_INTERVAL_MS, None);
                    }
                    with_app(|a| {
                        match (
                            a.pending_restart.take(),
                            a.update_install,
                            a.update_available.clone(),
                        ) {
                            (Some(exe), _, _) => a.on_update(UpdateMsg::Installed(Ok(exe))),
                            (None, true, Some(r))
                                if a.settings().updates != config::UpdateMode::Off =>
                            {
                                a.start_install(r)
                            }
                            _ if a.settings().updates != config::UpdateMode::Off => {
                                let auto = a.settings().updates == config::UpdateMode::Auto;
                                a.start_update_check(auto, false);
                            }
                            _ => {}
                        }
                    });
                }
                TIMER_RETRY => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_RETRY);
                    }
                    process_events(hwnd);
                    let pending: Vec<(u32, usize)> =
                        DEFERRED.with(|d| std::mem::take(&mut *d.borrow_mut()));
                    for (m, w) in pending {
                        unsafe {
                            wndproc(hwnd, m, WPARAM(w), LPARAM(0));
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY => {
            let event = lp.0 as u32 & 0xffff;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                if win::mod_down(config::ModKey::Shift) || !quick::show() {
                    quick::menu(hwnd);
                }
            } else if event == WM_LBUTTONDBLCLK {
                open_settings();
            }
            LRESULT(0)
        }
        WM_UPDATE => {
            let ran = with_app(|a| {
                let msgs: Vec<UpdateMsg> = UPDATE_RESULTS
                    .lock()
                    .map(|mut q| q.drain(..).collect())
                    .unwrap_or_default();
                for m in msgs {
                    a.on_update(m);
                }
            });
            if ran.is_none() {
                defer(hwnd, msg, 0);
            }
            LRESULT(0)
        }
        WM_EDITOR_DONE => {
            let ran = with_gap_refresh(|a| {
                if let Some(Some(res)) = EDITOR_RESULT.with(|r| r.borrow_mut().take()) {
                    a.apply_editor(res);
                }
            });
            if ran.is_none() {
                defer(hwnd, msg, 0);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            if with_gap_refresh(|a| a.refresh_monitors()).is_none() {
                defer(hwnd, msg, 0);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            if with_gap_refresh(|a| {
                a.refresh_monitors();
                if let Some(d) = a.drag.as_mut() {
                    d.last_pick = None;
                    d.last_resize = None;
                }
                // The Windows palette follows the system's mode and accent.
                a.visuals = Visuals::new(&a.config.settings);
                let light = win::taskbar_is_light();
                if light != a.light_taskbar {
                    a.light_taskbar = light;
                    a.refresh_tray();
                }
            })
            .is_none()
            {
                defer(hwnd, msg, 0);
            }
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            with_app(|a| {
                if a.store_dirty {
                    let _ = a.store.save(&config::positions_path());
                    a.store_dirty = false;
                }
            });
            LRESULT(0)
        }
        _ => {
            let (msg_reload, msg_taskbar) = MSG_IDS.with(|m| *m.borrow());
            if msg != 0 && msg == msg_reload && wp.0 == command::FORGET {
                let success = with_app(|a| {
                    if let Err(e) = delete_positions(&config::positions_path()) {
                        win::log(&format!("Could not clear positions: {e}"));
                        return false;
                    }
                    a.cancel_restores();
                    a.store = PositionStore::default();
                    a.store_dirty = false;
                    true
                })
                .unwrap_or(false);
                return LRESULT(success as isize);
            }
            if msg != 0 && (msg == msg_reload || msg == msg_taskbar) {
                let ran = with_gap_refresh(|a| {
                    if msg == msg_taskbar {
                        a.add_tray();
                    } else if wp.0 == command::EDIT {
                        a.open_editor();
                    } else if wp.0 == command::CHECK {
                        a.start_update_check(false, true);
                    } else if wp.0 == command::INSTALL {
                        a.start_update_check(true, true);
                    } else {
                        a.reload_config();
                    }
                });
                if ran.is_none() {
                    defer(hwnd, msg, wp.0);
                }
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
        }
    }
}
