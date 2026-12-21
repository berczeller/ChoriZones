use super::*;

impl App {
    /// Starts a background update check. `install` installs a newer release right away;
    /// `manual` reports the result even when there is nothing new.
    pub(super) fn start_update_check(&mut self, install: bool, manual: bool) {
        self.update_manual |= manual;
        self.update_install |= install;
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        let main = hwnd_key(self.hwnd);
        std::thread::spawn(move || {
            let result = update::check();
            push_update(main, UpdateMsg::Checked(result));
        });
    }

    pub(super) fn start_install(&mut self, release: Release) {
        // Never swap the exe in the middle of a drag or while the editor is open.
        if self.drag.is_some() || editor::is_open() {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_UPDATE, 60_000, None);
            }
            self.update_install = true;
            self.update_busy = false;
            return;
        }
        self.update_install = false;
        self.update_busy = true;
        let main = hwnd_key(self.hwnd);
        std::thread::spawn(move || {
            let result = update::install(&release);
            push_update(main, UpdateMsg::Installed(result));
        });
    }

    pub(super) fn on_update(&mut self, msg: UpdateMsg) {
        match msg {
            UpdateMsg::Checked(Ok(Some(release))) => {
                self.update_busy = false;
                let install =
                    self.update_install || self.settings().updates == config::UpdateMode::Auto;
                self.update_available = Some(release.clone());
                if install {
                    self.update_install = false;
                    self.update_manual = false;
                    self.start_install(release);
                } else if self.update_manual
                    || self.update_notified.as_deref() != Some(release.version.as_str())
                {
                    self.update_manual = false;
                    self.update_notified = Some(release.version.clone());
                    tray::balloon(
                        self.hwnd,
                        "ChoriZones update available",
                        &format!(
                            "Version {} is out. Pick \"Update to {}\" in the tray menu.",
                            release.version, release.version
                        ),
                    );
                }
            }
            UpdateMsg::Checked(Ok(None)) => {
                self.update_busy = false;
                self.update_install = false;
                if std::mem::take(&mut self.update_manual) {
                    tray::balloon(
                        self.hwnd,
                        "ChoriZones is up to date",
                        &format!("Version {} is the latest.", update::current_version()),
                    );
                }
            }
            UpdateMsg::Checked(Err(e)) => {
                self.update_busy = false;
                self.update_install = false;
                win::log(&format!("update check failed: {e}"));
                if std::mem::take(&mut self.update_manual) {
                    tray::balloon(self.hwnd, "Couldn't check for updates", &e);
                }
            }
            UpdateMsg::Installed(Ok(exe)) => {
                // The new exe is in place; restart only when nothing is in progress.
                if self.drag.is_some() || editor::is_open() {
                    self.pending_restart = Some(exe);
                    unsafe {
                        SetTimer(Some(self.hwnd), TIMER_UPDATE, 30_000, None);
                    }
                    return;
                }
                // Start the new version; it waits for this one to exit, then takes over.
                if win::shell_open(
                    None,
                    &exe.display().to_string(),
                    Some("--replace --updated"),
                ) {
                    unsafe { PostQuitMessage(0) };
                } else {
                    self.update_busy = false;
                    win::log("update installed but the new version didn't start");
                }
            }
            UpdateMsg::Installed(Err(e)) => {
                self.update_busy = false;
                self.update_install = false;
                win::log(&format!("update failed: {e}"));
                tray::balloon(self.hwnd, "Update failed", &e);
            }
        }
    }
}
fn push_update(main: isize, msg: UpdateMsg) {
    if let Ok(mut q) = UPDATE_RESULTS.lock() {
        q.push(msg);
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd_from(main)), WM_UPDATE, WPARAM(0), LPARAM(0));
    }
}
