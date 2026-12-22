// Settings window, run as a separate short-lived process (`ChoriZones.exe --settings`)
// so the background process never loads any UI code. Every change is written to
// ChoriZones.json a moment later and the background process reloads it, so what you
// set is what you get, with no Save button. The look lives in pixel_ui.rs.

mod studio;
use crate::config::{self, Config, Layout, ModKey, Seamless, Settings, UpdateMode};
use crate::monitors::{self, Monitor};
use crate::palette::Palette;
use crate::pixel_ui::{self as px, Pal};
use crate::update::{self, Release};
use crate::win;
use eframe::egui::{self, Align, Layout as ULayout, RichText, pos2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long to wait after a change before writing it (slider drags stay smooth).
const APPLY_DELAY: Duration = Duration::from_millis(250);

#[derive(Default)]
struct UpdateUi {
    checking: bool,
    result: Option<Result<Option<Release>, String>>,
    installing: bool,
    install_started: Option<Instant>,
}

const TITLE: &str = "ChoriZones Settings";
/// The settings window has one fixed size (in points) so its layout never shifts.
const WINDOW_W: f32 = 960.0;
const WINDOW_H: f32 = 658.0 + px::TITLE_BAR_HEIGHT;

/// Extra zoom so the fixed-size window doesn't end up tiny on very high-resolution
/// screens running at 100% scaling: it is at least about half the screen's height.
fn window_zoom() -> f32 {
    let mons = monitors::enumerate();
    let Some(m) = mons.iter().find(|m| m.primary).or(mons.first()) else {
        return 1.0;
    };
    let native = m.dpi as f32 / 96.0;
    let wanted = m.work.h() as f32 * 0.5 / WINDOW_H;
    let fit_width = (m.work.w() as f32 / native - 20.) / WINDOW_W;
    let fit_height = (m.work.h() as f32 / native - 10.) / WINDOW_H;
    (wanted / native)
        .clamp(1., 2.5)
        .min(fit_width)
        .min(fit_height)
        .max(0.5)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Snapping,
    Steps,
    Memory,
    Layouts,
    Updates,
    About,
}

const MOD_KEYS: [(ModKey, &str); 3] = [
    (ModKey::Shift, "Shift"),
    (ModKey::Ctrl, "Ctrl"),
    (ModKey::Alt, "Alt"),
];
const CORNERS: [(Seamless, &str); 3] = [
    (Seamless::Always, "Always"),
    (Seamless::Auto, "At 0 px spacing"),
    (Seamless::Never, "Never"),
];
const GAP_COLORS: [(bool, &str); 2] = [(false, "Accent"), (true, "Custom")];
const UPDATE_MODES: [(UpdateMode, &str); 3] = [
    (UpdateMode::Auto, "Install automatically"),
    (UpdateMode::Notify, "Only tell me"),
    (UpdateMode::Off, "Don't check"),
];

struct SettingsApp {
    tab: Tab,
    studio: studio::Studio,
    had_focus: bool,
    saved: Config,
    edit: Config,
    monitors: Vec<Monitor>,
    changed_monitors: std::collections::BTreeSet<String>,
    startup: bool,
    ratios_text: String,
    excluded_text: String,
    status: String,
    /// The config as it was when the window opened, for Revert.
    original: Config,
    pending_since: Option<Instant>,
    applied_look: Option<Palette>,
    pal: Pal,
    updates: Arc<Mutex<UpdateUi>>,
}

pub fn run() {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };

    let _mutex =
        unsafe { CreateMutexW(None, false, windows::core::w!("Local\\ChoriZones.Settings")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            if let Ok(h) = FindWindowW(
                windows::core::PCWSTR::null(),
                &windows::core::HSTRING::from(TITLE),
            ) {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
        }
        return;
    }

    let Some(cfg) = crate::app::load_or_report() else {
        return;
    };
    let zoom = window_zoom();
    let icon = egui::IconData {
        rgba: crate::icon::app_icon_rgba(64),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_inner_size([WINDOW_W * zoom, WINDOW_H * zoom])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            if let Ok(handle) = cc.window_handle()
                && let RawWindowHandle::Win32(window) = handle.as_raw()
            {
                win::set_square_corners(
                    windows::Win32::Foundation::HWND(window.hwnd.get() as _),
                    true,
                );
            }
            cc.egui_ctx.set_zoom_factor(zoom);
            px::install_fonts(&cc.egui_ctx);
            Ok(Box::new(SettingsApp::new(cfg)))
        }),
    );
}

impl SettingsApp {
    fn new(cfg: Config) -> Self {
        let palette = cfg.settings.palette;
        let mut s = Self {
            tab: Tab::Layouts,
            studio: Default::default(),
            had_focus: false,
            saved: cfg.clone(),
            original: cfg.clone(),
            pending_since: None,
            applied_look: None,
            pal: Pal::new(palette),
            updates: Arc::new(Mutex::new(UpdateUi::default())),
            edit: cfg,
            monitors: monitors::enumerate(),
            changed_monitors: Default::default(),
            startup: win::startup_enabled(),
            ratios_text: String::new(),
            excluded_text: String::new(),
            status: String::new(),
        };
        s.sync_texts();
        s
    }

    fn sync_texts(&mut self) {
        self.ratios_text = self.edit.settings.ratios.join(", ");
        self.excluded_text = self.edit.settings.excluded_apps.join("\n");
    }

    fn apply_texts(&mut self) {
        self.edit.settings.ratios = self
            .ratios_text
            .split([',', ' ', '\n'])
            .map(str::trim)
            .filter(|s| config::parse_ratio(s).is_some())
            .map(String::from)
            .collect();
        self.edit.settings.excluded_apps = self
            .excluded_text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
    }

    fn dirty(&self) -> bool {
        self.edit != self.saved
    }

    fn save(&mut self) {
        self.apply_texts();
        // Preserve edits made by the full-screen editor and the tray while Settings was open.
        // If the file can't be read right now (the background process may be replacing it),
        // try again on the next change rather than writing defaults over it.
        let mut fresh = match Config::try_load(&config::config_path()) {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("Couldn't read the settings file, will retry: {e}");
                return;
            }
        };
        // Pause can also be toggled from the tray; only take ours if it changed here.
        let paused = if self.edit.settings.paused != self.saved.settings.paused {
            self.edit.settings.paused
        } else {
            fresh.settings.paused
        };
        fresh.settings = Settings {
            paused,
            ..self.edit.settings.clone()
        };
        let deleted: Vec<u32> = self
            .saved
            .layouts
            .iter()
            .map(|l| l.id)
            .filter(|id| self.edit.layout(*id).is_none())
            .collect();
        let mut layouts = Vec::new();
        for l in &self.edit.layouts {
            match merge_layout(l, self.saved.layout(l.id), fresh.layout(l.id)) {
                Ok(Some(layout)) => layouts.push(layout),
                Ok(None) => {}
                Err(message) => {
                    self.status = message.into();
                    return;
                }
            }
        }
        // Layouts created elsewhere while this window was open go at the end.
        for f in &fresh.layouts {
            if !deleted.contains(&f.id) && !layouts.iter().any(|l| l.id == f.id) {
                layouts.push(f.clone());
            }
        }
        fresh.layouts = layouts;
        for key in &self.changed_monitors {
            if let Some(&id) = self.edit.monitor_layouts.get(key) {
                fresh.monitor_layouts.insert(key.clone(), id);
            }
        }
        let first = fresh.layouts.first().map(|l| l.id);
        let valid: Vec<u32> = fresh.layouts.iter().map(|l| l.id).collect();
        for id in fresh.monitor_layouts.values_mut() {
            if !valid.contains(id)
                && let Some(f) = first
            {
                *id = f;
            }
        }
        match fresh.save(&config::config_path()) {
            Ok(()) => {
                crate::app::notify_main(crate::app::command::RELOAD);
                // Keep the text boxes as typed: rewriting them here would eat half-typed input.
                self.saved = fresh.clone();
                self.edit = fresh;
                self.changed_monitors.clear();
                self.status.clear();
            }
            Err(e) => self.status = format!("Could not save: {e}"),
        }
    }
}

fn merge_layout(
    edit: &Layout,
    saved: Option<&Layout>,
    disk: Option<&Layout>,
) -> Result<Option<Layout>, &'static str> {
    match (saved, disk) {
        (Some(old), Some(fresh)) => {
            let mut merged = edit.clone();
            if edit.zones == old.zones {
                merged.zones.clone_from(&fresh.zones);
            } else if fresh.zones != old.zones && fresh.zones != edit.zones {
                return Err("Layout changed in the editor. Reopen Settings to review it.");
            }
            if edit.name == old.name {
                merged.name.clone_from(&fresh.name);
            }
            Ok(Some(merged))
        }
        (Some(_), None) => Ok(None),
        (None, Some(fresh)) if edit != fresh => {
            Err("A layout was added elsewhere. Reopen Settings to refresh.")
        }
        _ => Ok(Some(edit.clone())),
    }
}

fn color_button(ui: &mut egui::Ui, value: &mut String) {
    let (r, g, b) = config::parse_color(value).unwrap_or((128, 128, 128));
    let mut c = [r, g, b];
    if ui.color_edit_button_srgb(&mut c).changed() {
        *value = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    }
}

impl SettingsApp {
    fn general(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "General");
        let s = &mut self.edit.settings;
        px::row(ui, pal, "Pause ChoriZones", None, |ui| {
            px::check(ui, pal, &mut s.paused);
        });
        let mut startup = self.startup;
        let mut startup_changed = false;
        px::row(ui, pal, "Launch at Windows startup", None, |ui| {
            startup_changed = px::check(ui, pal, &mut startup).changed();
        });
        if startup_changed {
            if win::set_startup(startup) {
                self.startup = startup;
            } else {
                self.status = "Could not change the startup setting".into();
            }
        }
        px::section(ui, pal, "Color palette");
        px::palette_picker(ui, pal, &mut s.palette);
        px::section(ui, pal, "Overlay");
        px::row(
            ui,
            pal,
            "Custom overlay colors",
            Some("Override the palette for zones and highlights"),
            |ui| {
                px::check(ui, pal, &mut s.custom_overlay);
            },
        );
        if s.custom_overlay {
            px::row(ui, pal, "Zone color", None, |ui| {
                color_button(ui, &mut s.zone_color)
            });
            px::row(ui, pal, "Highlight color", None, |ui| {
                color_button(ui, &mut s.highlight_color)
            });
        }
        px::row(ui, pal, "Opacity", None, |ui| {
            let mut v = s.overlay_opacity as i32;
            if px::slider(ui, pal, &mut v, 20, 100, "%").changed() {
                s.overlay_opacity = v as u8;
            }
        });
        px::row(ui, pal, "Show zone numbers", None, |ui| {
            px::check(ui, pal, &mut s.show_zone_numbers);
        });
        px::row(
            ui,
            pal,
            "Show ratio and size",
            Some("While snapping and resizing"),
            |ui| {
                px::check(ui, pal, &mut s.show_aspect_indicator);
            },
        );
        px::row(
            ui,
            pal,
            "Animations",
            Some("Fades, gliding highlight, edge highlight and a pulse when a window lands"),
            |ui| {
                px::check(ui, pal, &mut s.animations);
            },
        );
        px::section(ui, pal, "Data");
        let dir = config::data_dir();
        let desc = if config::is_portable() {
            format!("Portable mode, next to the exe: {}", dir.display())
        } else {
            format!(
                "{} (put an empty file named \"portable\" next to the exe to keep settings there)",
                dir.display()
            )
        };
        px::row(ui, pal, "Settings folder", Some(&desc), |ui| {
            if px::button(ui, pal, "Open").clicked() {
                let _ = std::fs::create_dir_all(&dir);
                win::shell_open(None, &dir.display().to_string(), None);
            }
        });
    }

    fn snapping(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "Snapping");
        let s = &mut self.edit.settings;
        px::row(
            ui,
            pal,
            "Spacing between zones",
            Some("Gap between snapped windows and around the screen edge"),
            |ui| {
                px::slider(ui, pal, &mut s.spacing, 0, crate::config::MAX_SPACING, "px");
            },
        );
        ui.add_enabled_ui(s.spacing > 0, |ui| {
            px::row(ui, pal, "Solid gaps", None, |ui| {
                px::check(ui, pal, &mut s.solid_gaps);
            });
            ui.add_enabled_ui(s.solid_gaps, |ui| {
                px::row(ui, pal, "Solid gaps color", None, |ui| {
                    let mut custom = !s.gap_color.is_empty();
                    // Right to left: the color button sits at the far right, the choice before it.
                    if custom {
                        color_button(ui, &mut s.gap_color);
                    }
                    if px::combo(ui, pal, "gap_color", &mut custom, &GAP_COLORS).changed() {
                        s.gap_color = if custom {
                            let (r, g, b) = s.palette.colors().accent;
                            format!("#{r:02x}{g:02x}{b:02x}")
                        } else {
                            String::new()
                        };
                    }
                });
            });
        });
        px::row(
            ui,
            pal,
            "Highlight distance",
            Some("How far the cursor can be from a zone and still light it up"),
            |ui| {
                px::slider(ui, pal, &mut s.highlight_distance, 0, 300, "px");
            },
        );
        px::row(ui, pal, "Hold to drop freely", None, |ui| {
            px::combo(ui, pal, "free_drop", &mut s.free_drop_key, &MOD_KEYS);
        });
        px::row(ui, pal, "Hold to span zones", None, |ui| {
            px::combo(ui, pal, "span", &mut s.span_key, &MOD_KEYS);
        });
        px::row(ui, pal, "Restore size when dragged out", None, |ui| {
            px::check(ui, pal, &mut s.restore_size_on_unsnap);
        });
        px::section(ui, pal, "Windows");
        px::row(
            ui,
            pal,
            "Square corners",
            Some(
                "Square corners and a border in the window's own color, so nothing shows between snapped windows",
            ),
            |ui| {
                px::combo(ui, pal, "corners", &mut s.seamless, &CORNERS);
            },
        );
        px::row(
            ui,
            pal,
            "Apply to Windows Snap Layouts",
            Some(
                "Same spacing and corners for windows snapped with Windows' own snap bar, edges and Snap Assist",
            ),
            |ui| {
                px::check(ui, pal, &mut s.apply_to_windows_snap);
            },
        );
        px::row(
            ui,
            pal,
            "Step aside for Windows snapping",
            Some("Leave Windows' snap bar and the outer screen edges to Windows"),
            |ui| {
                px::check(ui, pal, &mut s.step_aside_for_windows_snap);
            },
        );
        let strip = s.step_aside_for_windows_snap;
        ui.add_enabled_ui(strip, |ui| {
            px::row(ui, pal, "Edge strip width", None, |ui| {
                px::slider(ui, pal, &mut s.step_aside_strip, 1, 60, "px");
            });
        });
        if !win::windows_snap_enabled() {
            ui.label(
                RichText::new("Windows snapping is off, so ChoriZones uses the whole screen.")
                    .small()
                    .color(pal.weak),
            );
        }
    }

    fn steps(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "Steps");
        ui.label(
            RichText::new("Zone edges in the editor, and edges of snapped windows, move in steps: screen fractions, aspect ratios and the edges of other zones.")
                .small()
                .color(pal.weak),
        );
        ui.add_space(6.0);
        let s = &mut self.edit.settings;
        px::row(ui, pal, "Hold for free resizing", None, |ui| {
            px::combo(ui, pal, "free_resize", &mut s.free_resize_key, &MOD_KEYS);
        });
        let ratios = &mut self.ratios_text;
        px::row(
            ui,
            pal,
            "Aspect ratios",
            Some("Comma separated, like 16:9, 4:3, 21:9"),
            |ui| {
                px::text_field(ui, pal, ratios, 170.0);
            },
        );
        px::card(ui, pal, |ui| {
            ui.label("Screen fractions");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (n, name) in [
                    (2, "Halves"),
                    (3, "Thirds"),
                    (4, "Quarters"),
                    (5, "Fifths"),
                    (6, "Sixths"),
                    (8, "Eighths"),
                ] {
                    let mut on = s.fractions.contains(&n);
                    if px::check_label(ui, pal, &mut on, name).changed() {
                        if on {
                            s.fractions.push(n);
                            s.fractions.sort_unstable();
                        } else {
                            s.fractions.retain(|&f| f != n);
                        }
                    }
                    ui.add_space(10.0);
                }
            });
        });
        px::row(
            ui,
            pal,
            "Linked resizing",
            Some("Resizing a snapped window also moves the shared edge of its neighbours"),
            |ui| {
                px::check(ui, pal, &mut s.linked_resize);
            },
        );
        px::row(
            ui,
            pal,
            "Steps for every window",
            Some("Not only snapped ones"),
            |ui| {
                px::check(ui, pal, &mut s.ratio_steps_all_windows);
            },
        );
    }

    fn memory(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "Position");
        let s = &mut self.edit.settings;
        px::row(
            ui,
            pal,
            "Remember window positions",
            Some("Per app, and per folder for File Explorer"),
            |ui| {
                px::check(ui, pal, &mut s.remember_positions);
            },
        );
        let on = s.remember_positions;
        ui.add_enabled_ui(on, |ui| {
            px::row(
                ui,
                pal,
                "Move new windows back",
                Some("To where that app or folder was last time"),
                |ui| {
                    px::check(ui, pal, &mut s.restore_new_windows);
                },
            );
            px::row(ui, pal, "Remember File Explorer folders", None, |ui| {
                px::check(ui, pal, &mut s.remember_explorer_folders);
            });
        });
        let excluded = &mut self.excluded_text;
        px::card(ui, pal, |ui| {
            ui.label("Apps to ignore");
            ui.label(
                RichText::new("One exe name per line, like game.exe")
                    .small()
                    .color(pal.weak),
            );
            ui.add_space(6.0);
            px::text_area(ui, pal, excluded, ui.available_width() - 8.0, 4);
        });
        let mut cleared = false;
        px::row(ui, pal, "Forget all saved positions", None, |ui| {
            cleared = px::button(ui, pal, "Forget").clicked();
        });
        if cleared {
            self.status = if crate::app::forget_positions() {
                "Saved positions cleared"
            } else {
                "Could not confirm deletion. Try again."
            }
            .into();
        }
    }

    fn updates(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "Updates");
        let state = self.updates.clone();
        let (checking, result, installing) = {
            let u = state.lock().unwrap_or_else(|e| e.into_inner());
            (u.checking, u.result.clone(), u.installing)
        };
        let version = format!("You're on version {}", update::current_version());
        px::row(ui, pal, "Version", Some(&version), |ui| {
            let check = ui
                .add_enabled_ui(!checking && !installing, |ui| {
                    px::button(ui, pal, "Check now")
                })
                .inner;
            if checking {
                ui.spinner();
            }
            if check.clicked() {
                if let Ok(mut u) = state.lock() {
                    u.checking = true;
                    u.result = None;
                }
                let ctx = ui.ctx().clone();
                let st = state.clone();
                std::thread::spawn(move || {
                    let r = update::check();
                    if let Ok(mut u) = st.lock() {
                        u.checking = false;
                        u.result = Some(r);
                    }
                    ctx.request_repaint();
                });
            }
        });
        let s = &mut self.edit.settings;
        px::row(ui, pal, "New versions", None, |ui| {
            px::combo(ui, pal, "updates", &mut s.updates, &UPDATE_MODES);
        });
        match result {
            Some(Ok(Some(r))) => {
                let title = format!("Version {} is available", r.version);
                px::row(ui, pal, &title, None, |ui| {
                    ui.hyperlink_to("Release notes", &r.page);
                    let install = ui
                        .add_enabled_ui(!installing, |ui| {
                            px::button(ui, pal, &format!("Install {}", r.version))
                        })
                        .inner;
                    if install.clicked() {
                        crate::app::notify_main(crate::app::command::INSTALL);
                        if let Ok(mut u) = state.lock() {
                            u.installing = true;
                            u.install_started = Some(Instant::now());
                        }
                    }
                });
            }
            Some(Ok(None)) => {
                ui.label(RichText::new("You're up to date.").color(pal.weak));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("Couldn't check: {e}")).color(pal.error));
            }
            None => {}
        }
        if installing {
            let stuck = state
                .lock()
                .ok()
                .and_then(|u| u.install_started)
                .is_some_and(|t| t.elapsed() > Duration::from_secs(90));
            if stuck || crate::app::find_main_window().is_none() {
                ui.label(
                    RichText::new("ChoriZones didn't restart. If it's running, its tray icon shows what went wrong; ChoriZones.log in the data folder has the details.")
                        .color(pal.error),
                );
                if let Ok(mut u) = state.lock() {
                    u.installing = false;
                }
            } else {
                ui.label(
                    RichText::new("Installing. ChoriZones restarts by itself when it's done.")
                        .color(pal.weak),
                );
                ui.ctx().request_repaint_after(Duration::from_secs(2));
            }
        }
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        px::heading(ui, "About");
        px::card(ui, pal, |ui| {
            ui.label(
                RichText::new(format!("ChoriZones {}", env!("CARGO_PKG_VERSION")))
                    .font(px::title(24.0)),
            );
            ui.label("A lightweight, portable and standalone alternative to FancyZones.");
            ui.label("Made by Tom Berczeller.");
            ui.hyperlink("https://github.com/berczeller/ChoriZones");
        });
        px::card(ui, pal, |ui| {
            ui.label("Released under the MIT License.");
            ui.label(
                RichText::new("Sausage icon from Pixicons by POC studio (MIT).")
                    .small()
                    .color(pal.weak),
            );
            ui.label(
                RichText::new("Jersey 15 and Departure Mono fonts (SIL Open Font License 1.1).")
                    .small()
                    .color(pal.weak),
            );
            for (name, license) in [
                ("Jersey 15", include_str!("../res/fonts/OFL-Jersey15.txt")),
                (
                    "Departure Mono",
                    include_str!("../res/fonts/OFL-DepartureMono.txt"),
                ),
            ] {
                ui.collapsing(format!("{name} license"), |ui| {
                    ui.label(RichText::new(license).small());
                });
            }
        });
    }
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.had_focus && !self.dirty() && self.changed_monitors.is_empty() {
            self.monitors = monitors::enumerate();
            if let Ok(fresh) = Config::try_load(&config::config_path())
                && fresh != self.saved
            {
                self.saved = fresh.clone();
                self.edit = fresh;
                self.sync_texts();
            }
        }
        self.had_focus = focused;
        let palette = self.edit.settings.palette;
        if self.applied_look != Some(palette) {
            self.applied_look = Some(palette);
            self.pal = Pal::new(palette);
            px::apply_style(ctx, self.pal, palette == Palette::White);
        }
        let pal = self.pal;
        px::title_bar(ctx, pal);
        egui::SidePanel::left("tabs")
            .resizable(false)
            .exact_width(180.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                for (t, name) in [
                    (Tab::Layouts, "Layouts"),
                    (Tab::General, "General"),
                    (Tab::Snapping, "Snapping"),
                    (Tab::Steps, "Steps"),
                    (Tab::Memory, "Position"),
                    (Tab::Updates, "Updates"),
                    (Tab::About, "About"),
                ] {
                    if px::tab(ui, pal, self.tab == t, name).clicked() {
                        self.apply_texts();
                        self.tab = t;
                    }
                    ui.add_space(2.0);
                }
                // Square divider between the sidebar and the content.
                let r = ui.max_rect();
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        pos2(r.max.x + 9.0, r.min.y - 12.0),
                        pos2(r.max.x + 11.0, ctx.content_rect().max.y),
                    ),
                    0.0,
                    pal.card_border,
                );
            });
        egui::TopBottomPanel::bottom("actions")
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.status.is_empty() {
                        ui.label(
                            RichText::new("Changes apply right away")
                                .small()
                                .color(pal.weak),
                        );
                    } else {
                        ui.label(RichText::new(&self.status).small());
                    }
                    ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
                        if px::button(ui, pal, "Defaults")
                            .on_hover_text("Reset every setting (not layouts) to its default")
                            .clicked()
                        {
                            let paused = self.edit.settings.paused;
                            let startup_initialized = self.edit.settings.startup_initialized;
                            self.edit.settings = Settings {
                                paused,
                                startup_initialized,
                                ..Settings::default()
                            };
                            self.sync_texts();
                        }
                        let changed_since_open = self.edit.settings != self.original.settings
                            || self.edit.layouts != self.original.layouts
                            || self.edit.monitor_layouts != self.original.monitor_layouts;
                        let revert = ui
                            .add_enabled_ui(changed_since_open, |ui| px::button(ui, pal, "Revert"))
                            .inner
                            .on_hover_text("Go back to how everything was when this window opened");
                        if revert.clicked() {
                            self.edit = self.original.clone();
                            self.changed_monitors =
                                self.original.monitor_layouts.keys().cloned().collect();
                            self.sync_texts();
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin {
                left: 22,
                right: 18,
                top: 16,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width() - 10.0);
                        match self.tab {
                            Tab::General => self.general(ui),
                            Tab::Snapping => self.snapping(ui),
                            Tab::Steps => self.steps(ui),
                            Tab::Memory => self.memory(ui),
                            Tab::Layouts => self.layouts(ui),
                            Tab::Updates => self.updates(ui),
                            Tab::About => self.about(ui),
                        }
                    });
            });
        self.apply_texts();
        if self.dirty() || !self.changed_monitors.is_empty() {
            let since = *self.pending_since.get_or_insert_with(Instant::now);
            let closing = ctx.input(|i| i.viewport().close_requested());
            if should_save(closing, since.elapsed()) {
                self.pending_since = None;
                self.save();
                if closing && (self.dirty() || !self.changed_monitors.is_empty()) {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
                    };
                    let message = format!("{}\nClose without saving changes?", self.status);
                    let discard = unsafe {
                        MessageBoxW(
                            None,
                            &windows::core::HSTRING::from(message),
                            windows::core::w!("ChoriZones Settings"),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        ) == IDYES
                    };
                    if !discard {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                }
            } else {
                ctx.request_repaint_after(APPLY_DELAY);
            }
        } else {
            self.pending_since = None;
        }
    }
}

fn should_save(closing: bool, elapsed: Duration) -> bool {
    closing || elapsed >= APPLY_DELAY
}
#[test]
fn closing_flushes_pending_edits() {
    assert!(should_save(true, Duration::ZERO));
    assert!(!should_save(false, Duration::ZERO));
    assert!(should_save(false, APPLY_DELAY));
}
