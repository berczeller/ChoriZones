use super::*;

impl App {
    pub(super) fn tray_tip(&self) -> String {
        if self.settings().paused {
            "ChoriZones (paused)".into()
        } else {
            "ChoriZones".into()
        }
    }

    pub(super) fn add_tray(&mut self) {
        let icon = crate::icon::tray_icon(self.light_taskbar, self.settings().paused);
        tray::add(self.hwnd, icon, &self.tray_tip());
        self.swap_tray_icon(icon);
    }

    pub(super) fn refresh_tray(&mut self) {
        let icon = crate::icon::tray_icon(self.light_taskbar, self.settings().paused);
        tray::update(self.hwnd, icon, &self.tray_tip());
        self.swap_tray_icon(icon);
    }

    pub(super) fn swap_tray_icon(&mut self, icon: Option<HICON>) {
        if let Some(old) = std::mem::replace(&mut self.tray_icon, icon) {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }

    pub(super) fn open_editor(&mut self) {
        self.cancel_drag();
        self.refresh_monitors();
        let list: Vec<(Monitor, Layout)> = self
            .monitors
            .iter()
            .filter_map(|m| self.layout_for(m).map(|l| (m.clone(), l.clone())))
            .collect();
        overlay::hide();
        editor::open(self.settings(), &self.monitors, &list);
    }

    pub(super) fn apply_editor(&mut self, results: Vec<EditResult>) {
        self.cancel_drag();
        self.adopt_existing();
        let mut written: HashMap<u32, Vec<config::Zone>> = HashMap::new();
        let mut keys = Vec::new();
        for r in results {
            let reuse = r
                .layout_id
                .filter(|id| written.get(id).is_none_or(|z| *z == r.zones));
            let id = match reuse.and_then(|id| self.config.layout_mut(id).map(|_| id)) {
                Some(id) => {
                    if let Some(l) = self.config.layout_mut(id) {
                        l.zones = r.zones.clone();
                    }
                    id
                }
                None => {
                    let id = self.config.next_layout_id();
                    self.config.layouts.push(Layout {
                        id,
                        name: r.name.clone(),
                        zones: r.zones.clone(),
                    });
                    id
                }
            };
            // Saved positions refer to zone numbers that may have changed.
            for per_setup in self.store.windows.values_mut() {
                for e in per_setup.values_mut() {
                    if e.layout_id == Some(id) {
                        e.zones.clear();
                    }
                }
            }
            written.insert(id, r.zones);
            self.config
                .monitor_layouts
                .insert(r.monitor_key.clone(), id);
            keys.push(r.monitor_key);
        }
        self.save_config();
        self.mark_store_dirty();
        for k in keys {
            self.reflow(&k, true);
        }
    }

    pub(super) fn reload_config(&mut self) {
        let was_paused = self.settings().paused;
        let was_seamless = self.seamless_wanted();
        let next = match Config::try_load(&config::config_path()) {
            Ok(c) => c,
            Err(e) => {
                win::log(&format!("Could not reload settings: {e}"));
                return;
            }
        };
        self.cancel_drag();
        self.visuals = Visuals::new(&next.settings);
        let old = std::mem::replace(&mut self.config, next);
        if !self.restores_enabled() {
            self.cancel_restores();
        }
        self.refresh_monitors();
        // Layouts may have been reassigned or deleted in Settings. Other settings (colors,
        // keys...) must not touch windows, as live apply reloads several times a second.
        if old.layouts != self.config.layouts
            || old.monitor_layouts != self.config.monitor_layouts
            || old.settings.spacing != self.settings().spacing
            || was_seamless != self.seamless_wanted()
        {
            let keys: Vec<String> = self.monitors.iter().map(|m| m.key.clone()).collect();
            for k in keys {
                // Studio moves boundaries without renumbering zones.
                let id = self.config.monitor_layouts.get(&k);
                let renumbered = id == old.monitor_layouts.get(&k)
                    && id.is_some_and(|id| {
                        old.layout(*id).map(|l| l.zones.len())
                            != self.config.layout(*id).map(|l| l.zones.len())
                    });
                self.reflow(&k, renumbered);
            }
        }
        if was_paused != self.settings().paused {
            self.refresh_tray();
        }
        // Re-applying the look resets each border to grey until it is re-sampled, so only do
        // it when square corners were actually switched on or off.
        if was_seamless != self.seamless_wanted() {
            self.refresh_looks();
        }
    }

    pub(super) fn set_paused(&mut self, paused: bool) {
        self.config.settings.paused = paused;
        self.save_config();
        self.refresh_tray();
        if paused {
            self.cancel_drag();
            self.cancel_restores();
        }
        // Pausing turns square corners off, which changes the overlap; move windows to match.
        let keys: Vec<String> = self.monitors.iter().map(|m| m.key.clone()).collect();
        for k in keys {
            self.reflow(&k, true);
        }
        self.refresh_looks();
    }

    pub(super) fn tray_items(&self) -> Vec<Item> {
        let mut items = vec![
            Item::Action {
                id: 0,
                text: format!("ChoriZones {}", env!("CARGO_PKG_VERSION")),
                checked: false,
                enabled: false,
            },
            Item::Separator,
            Item::action(menu_id::EDIT, "Edit zones"),
        ];
        for (mi, m) in self.monitors.iter().enumerate().take(9) {
            let current = self.config.monitor_layouts.get(&m.key).copied();
            let subs = self
                .config
                .layouts
                .iter()
                .enumerate()
                .take(99)
                .map(|(li, l)| Item::Action {
                    id: menu_id::LAYOUT_BASE + mi * 100 + li,
                    text: format!("{}. {}", li + 1, l.name),
                    checked: Some(l.id) == current,
                    enabled: true,
                })
                .collect();
            let label = if self.monitors.len() == 1 {
                "Layout".to_string()
            } else {
                format!("Layout on {}", m.name)
            };
            items.push(Item::Sub {
                text: label,
                items: subs,
            });
        }
        items.push(Item::Action {
            id: menu_id::PAUSE,
            text: "Pause".into(),
            checked: self.settings().paused,
            enabled: true,
        });
        items.push(Item::Separator);
        if let Some(r) = &self.update_available
            && update::is_newer(&r.version, update::current_version())
        {
            items.push(Item::Action {
                id: menu_id::INSTALL_UPDATE,
                text: format!("Update to {}", r.version),
                checked: false,
                enabled: !self.update_busy,
            });
        } else {
            items.push(Item::Action {
                id: menu_id::CHECK_UPDATES,
                text: "Check for updates".into(),
                checked: false,
                enabled: !self.update_busy,
            });
        }
        items.push(Item::action(menu_id::SETTINGS, "Settings..."));
        items.push(Item::action(menu_id::DATA_FOLDER, "Open data folder"));
        if !win::is_elevated() {
            items.push(Item::action(menu_id::ADMIN, "Restart as administrator"));
        }
        items.push(Item::Separator);
        items.push(Item::action(menu_id::QUIT, "Quit"));
        items
    }

    pub(super) fn tray_command(&mut self, id: usize) {
        match id {
            menu_id::EDIT => self.open_editor(),
            menu_id::PAUSE => {
                let p = !self.settings().paused;
                self.set_paused(p);
            }
            menu_id::SETTINGS => open_settings(),
            menu_id::DATA_FOLDER => {
                let dir = config::data_dir();
                let _ = std::fs::create_dir_all(&dir);
                win::shell_open(None, &dir.display().to_string(), None);
            }
            menu_id::ADMIN => {
                let exe = std::env::current_exe().unwrap_or_default();
                if win::shell_open(Some("runas"), &exe.display().to_string(), Some("--replace")) {
                    unsafe { PostQuitMessage(0) };
                }
            }
            menu_id::QUIT => unsafe { PostQuitMessage(0) },
            menu_id::CHECK_UPDATES => self.start_update_check(false, true),
            menu_id::INSTALL_UPDATE => match self.update_available.clone() {
                Some(r) => self.start_install(r),
                None => self.start_update_check(true, true),
            },
            id if id >= menu_id::LAYOUT_BASE => {
                let mi = (id - menu_id::LAYOUT_BASE) / 100;
                let li = (id - menu_id::LAYOUT_BASE) % 100;
                if let (Some(m), Some(l)) = (self.monitors.get(mi), self.config.layouts.get(li)) {
                    self.switch_layout(&m.key.clone(), l.id);
                }
            }
            _ => {}
        }
    }

    pub(super) fn switch_layout(&mut self, key: &str, id: u32) {
        let Some(mi) = self.mon_index_by_key(key) else {
            return;
        };
        let Some((li, layout)) = self
            .config
            .layouts
            .iter()
            .enumerate()
            .find(|(_, l)| l.id == id)
        else {
            return;
        };
        let caption = format!("{}. {}", li + 1, layout.name);
        self.cancel_drag();
        self.config.monitor_layouts.insert(key.into(), id);
        self.save_config();
        self.reflow(key, false);
        self.flash(mi, &caption);
    }

    pub(super) fn swap_displays(&mut self, key: &str, other: &str) {
        if self.mon_index_by_key(key).is_none() || self.mon_index_by_key(other).is_none() {
            return;
        }
        if self.config.swap_layouts(key, other) {
            self.cancel_drag();
            self.save_config();
            self.reflow(key, false);
            self.reflow(other, false);
        }
    }
}
