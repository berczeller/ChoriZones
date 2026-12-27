use super::*;

impl SettingsApp {
    pub(super) fn about(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.base;
        px::heading(ui, "About");
        px::card(ui, pal, |ui| {
            ui.label(
                RichText::new(format!("ChoriZones {}", update::current_version()))
                    .font(px::title_font(24.0)),
            );
            ui.label("A lightweight, portable and standalone alternative to FancyZones.");
            ui.label("Made by Tom Berczeller.");
            ui.hyperlink("https://github.com/berczeller/ChoriZones");
        });
        px::card(ui, pal, |ui| {
            let credit = |s: &str| RichText::new(s).small().color(pal.weak);
            ui.label("Released under the MIT License.");
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = ui.text_style_height(&egui::TextStyle::Small);
                ui.horizontal_wrapped(|ui| {
                    ui.label(credit("Sausage icon from"));
                    ui.hyperlink_to(
                        RichText::new("Pixicons").small().color(pal.accent),
                        "https://www.pixicons.io/icons/sausage",
                    );
                    ui.label(credit("by POC studio (MIT)."));
                });
                ui.label(credit(
                    "Jersey 15 and Departure Mono fonts (SIL Open Font License 1.1).",
                ));
            });
            for (name, license) in [
                (
                    "Jersey 15",
                    include_str!("../../res/fonts/OFL-Jersey15.txt"),
                ),
                (
                    "Departure Mono",
                    include_str!("../../res/fonts/OFL-DepartureMono.txt"),
                ),
            ] {
                ui.collapsing(format!("{name} licence"), |ui| {
                    ui.add(egui::Label::new(RichText::new(license).small()).wrap());
                });
            }
        });

        self.updates_section(ui);

        px::section(ui, pal, "Diagnostics");
        px::card(ui, pal, |ui| {
            let dir = config::data_dir();
            ui.horizontal_wrapped(|ui| {
                let log = dir.join("ChoriZones.log");
                let open = ui
                    .add_enabled_ui(log.exists(), |ui| {
                        px::button(ui, self.theme.buttons, "Open log")
                    })
                    .inner
                    .on_disabled_hover_text("Nothing has been logged yet.");
                if open.clicked() {
                    win::shell_open(None, &log.display().to_string(), None);
                }
                if px::button(ui, self.theme.buttons, "Open settings folder").clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    win::shell_open(None, &dir.display().to_string(), None);
                }
            });
            let path = if config::is_portable() {
                format!("Portable mode, next to the exe: {}", dir.display())
            } else {
                format!(
                    "{} (put an empty file named \"portable\" next to the exe to keep settings there)",
                    dir.display()
                )
            };
            ui.add(egui::Label::new(RichText::new(path).small().color(pal.weak)).wrap());
        });
    }

    fn updates_section(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.base;
        px::section(ui, pal, "Updates");
        let (checking, result, installing) = {
            let u = self.updates.lock().unwrap_or_else(|e| e.into_inner());
            (u.checking, u.result.clone(), u.installing)
        };
        let version = format!("You're on version {}", update::current_version());
        px::row(ui, pal, "Version", Some(&version), |ui| {
            let check = ui
                .add_enabled_ui(!checking && !installing, |ui| {
                    px::button(ui, self.theme.buttons, "Check now")
                })
                .inner;
            if checking {
                ui.spinner();
            }
            if check.clicked() {
                self.start_check(ui.ctx());
            }
        });
        px::row(ui, pal, "New versions", None, |ui| {
            let mode = &mut self.edit.settings.updates;
            px::combo(ui, pal, "updates", mode, &UPDATE_MODES, COMBO_W)
                .on_hover_text("Automatic checks run a minute after startup and every six hours.");
        });
        let status = |text: &str| RichText::new(text).color(pal.weak);
        match result {
            // Same as HDRSnap: with automatic checks on, opening this page looks right away.
            None if !checking && !installing && self.edit.settings.updates != UpdateMode::Off => {
                self.start_check(ui.ctx())
            }
            None => {}
            Some(Ok(None)) => {
                ui.label(status("You're up to date."));
            }
            Some(Err(e)) => error_note(ui, pal, &format!("Could not check for updates. {e}")),
            Some(Ok(Some(r))) => {
                let mut install = false;
                px::card(ui, pal, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("Version {} is available", r.version));
                        ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
                            ui.hyperlink_to("Release notes", &r.page);
                            install = ui
                                .add_enabled_ui(!installing, |ui| {
                                    px::primary_button(ui, pal, "Install and restart")
                                })
                                .inner
                                .on_hover_text("Verifies the download and restarts ChoriZones.")
                                .clicked();
                        });
                    });
                });
                if install {
                    crate::app::notify_main(crate::app::command::INSTALL);
                    let mut u = self.updates.lock().unwrap_or_else(|e| e.into_inner());
                    u.installing = true;
                    u.failed = false;
                    u.install_started = Some(Instant::now());
                }
            }
        }
        let mut u = self.updates.lock().unwrap_or_else(|e| e.into_inner());
        if u.installing {
            let stuck = u
                .install_started
                .is_some_and(|t| t.elapsed() > Duration::from_secs(90));
            if stuck || crate::app::find_main_window().is_none() {
                u.installing = false;
                u.failed = true;
            } else {
                ui.label(status(
                    "Installing. ChoriZones restarts by itself when it's done.",
                ));
                ui.ctx().request_repaint_after(Duration::from_secs(2));
            }
        }
        if u.failed {
            error_note(
                ui,
                pal,
                "ChoriZones didn't restart. If it's running, its tray icon shows what went wrong. The log below has the details.",
            );
        }
    }

    fn start_check(&self, ctx: &egui::Context) {
        {
            let mut u = self.updates.lock().unwrap_or_else(|e| e.into_inner());
            u.checking = true;
            u.failed = false;
            u.result = None;
        }
        let (ctx, state) = (ctx.clone(), self.updates.clone());
        std::thread::spawn(move || {
            let r = update::check();
            let mut u = state.lock().unwrap_or_else(|e| e.into_inner());
            u.checking = false;
            u.result = Some(r);
            drop(u);
            ctx.request_repaint();
        });
    }
}

fn error_note(ui: &mut egui::Ui, pal: Pal, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(pal.error)).wrap());
    ui.add_space(4.0);
}
