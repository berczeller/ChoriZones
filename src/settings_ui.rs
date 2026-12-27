// Settings window, run as a separate short-lived process (`ChoriZones.exe --settings`)
// so the background process never loads any UI code. Every change is written to
// ChoriZones.json a moment later and the background process reloads it, so what you
// set is what you get, with no Save button. The widgets come from the pixel-ui crate.

mod about;
mod studio;
mod theme;
use crate::config::{self, Config, Layout, ModKey, Seamless, Settings, UpdateMode};
use crate::monitors::{self, Monitor};
use crate::palette::Palette;
use crate::update::{self, Release};
use crate::win;
use eframe::egui::{self, Align, Layout as ULayout, RichText};
use pixel_ui::{self as px, Pal};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use theme::Theme;

/// How long to wait after a change before writing it (slider drags stay smooth).
const APPLY_DELAY: Duration = Duration::from_millis(250);

#[derive(Default)]
struct UpdateUi {
    checking: bool,
    result: Option<Result<Option<Release>, String>>,
    installing: bool,
    /// The last install never came back.
    failed: bool,
    install_started: Option<Instant>,
}

const TITLE: &str = "ChoriZones Settings";
/// The settings window has one fixed size (in points) so its layout never shifts.
const WINDOW_W: f32 = 960.0;
const WINDOW_H: f32 = 658.0 + px::TITLE_BAR_HEIGHT;
const NAV_W: f32 = 180.0;
/// Space on both sides of a page and of the footer.
const PAGE_MARGIN: i8 = 24;
/// Keeps the scroll bar off the window border.
const SCROLL_STRIP: i8 = 8;
const COMBO_W: f32 = 230.0;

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

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    General,
    Snapping,
    Steps,
    Memory,
    About,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::General, "General"),
    (Tab::Snapping, "Snapping"),
    (Tab::Steps, "Steps"),
    (Tab::Memory, "Position"),
    (Tab::About, "About"),
];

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
    status_is_error: bool,
    /// The config as it was when the window opened, for Revert.
    original: Config,
    pending_since: Option<Instant>,
    /// Line widths depend on the display scale, so it counts as part of the look.
    applied_look: Option<(Theme, f32)>,
    theme: Theme,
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
    // `--page=<name>` and `--zoom=<factor>` help with checks and screenshots.
    let arg = |name: &str| std::env::args().find_map(|a| a.strip_prefix(name).map(String::from));
    let page = arg("--page=");
    let zoom = arg("--zoom=")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|z| z.is_finite())
        .map_or_else(window_zoom, |z| z.clamp(0.5, 3.0));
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
        centered: true,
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
            // The fixed window can't scroll sideways to reach controls that zooming cuts off.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            cc.egui_ctx.set_zoom_factor(zoom);
            px::install_fonts(&cc.egui_ctx);
            let mut app = SettingsApp::new(cfg);
            if let Some((tab, _)) = TABS
                .iter()
                .find(|(_, name)| page.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(name)))
            {
                app.tab = *tab;
            }
            Ok(Box::new(app))
        }),
    );
}

impl SettingsApp {
    fn new(cfg: Config) -> Self {
        let palette = cfg.settings.palette;
        let mut s = Self {
            tab: Tab::General,
            studio: Default::default(),
            had_focus: false,
            saved: cfg.clone(),
            original: cfg.clone(),
            pending_since: None,
            applied_look: None,
            theme: Theme::new(palette),
            updates: Arc::new(Mutex::new(UpdateUi::default())),
            edit: cfg,
            monitors: monitors::enumerate(),
            changed_monitors: Default::default(),
            startup: win::startup_enabled(),
            ratios_text: String::new(),
            excluded_text: String::new(),
            status: String::new(),
            status_is_error: false,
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

    fn fail(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_is_error = true;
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
                self.fail(format!("Couldn't read the settings file, will retry: {e}"));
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
                    self.fail(message);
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
            Err(e) => self.fail(format!("Could not save: {e}")),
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
        let pal = self.theme.base;
        px::heading(ui, "General");
        self.layouts(ui);
        let s = &mut self.edit.settings;
        px::section(ui, pal, "Look");
        px::card(ui, pal, |ui| {
            let options = Palette::ALL.map(|(p, name)| (p, name, p.ui_colors()));
            px::palette_picker(ui, pal, &mut s.palette, &options);
        });
        px::section(ui, pal, "Overlay");
        px::row(
            ui,
            pal,
            "Custom overlay colours",
            Some("Override the palette for zones and highlights"),
            |ui| {
                px::check(ui, pal, &mut s.custom_overlay);
            },
        );
        px::nested(ui, s.custom_overlay, |ui| {
            px::row(ui, pal, "Zone colour", None, |ui| {
                color_button(ui, &mut s.zone_color)
            });
            px::row(ui, pal, "Highlight colour", None, |ui| {
                color_button(ui, &mut s.highlight_color)
            });
        });
        px::row(ui, pal, "Opacity", None, |ui| {
            px::slider(ui, pal, &mut s.overlay_opacity, 20..=100, 0, "%");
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
        px::section(ui, pal, "Behaviour");
        px::row(
            ui,
            pal,
            "Pause ChoriZones",
            Some("Also in the tray menu"),
            |ui| {
                px::check(ui, pal, &mut s.paused);
            },
        );
        let mut startup = self.startup;
        let mut startup_changed = false;
        px::row(
            ui,
            pal,
            "Start with Windows",
            Some("Starts ChoriZones in the tray when you sign in"),
            |ui| {
                startup_changed = px::check(ui, pal, &mut startup).changed();
            },
        );
        if startup_changed {
            if win::set_startup(startup) {
                self.startup = startup;
            } else {
                self.fail("Could not change the startup setting");
            }
        }
    }

    fn snapping(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.base;
        px::heading(ui, "Snapping");
        let s = &mut self.edit.settings;
        px::row(
            ui,
            pal,
            "Spacing between zones",
            Some("Gap between snapped windows and around the screen edge"),
            |ui| {
                px::slider(ui, pal, &mut s.spacing, 0..=config::MAX_SPACING, 0, "px");
            },
        );
        px::nested(ui, s.spacing > 0, |ui| {
            px::row(ui, pal, "Solid gaps", None, |ui| {
                px::check(ui, pal, &mut s.solid_gaps);
            });
            px::nested(ui, s.solid_gaps, |ui| {
                px::row(ui, pal, "Solid gaps colour", None, |ui| {
                    let mut custom = !s.gap_color.is_empty();
                    // Right to left: the color button sits at the far right, the choice before it.
                    if custom {
                        color_button(ui, &mut s.gap_color);
                    }
                    if px::combo(ui, pal, "gap_color", &mut custom, &GAP_COLORS, 150.0).changed() {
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
                px::slider(ui, pal, &mut s.highlight_distance, 0..=300, 0, "px");
            },
        );
        px::row(ui, pal, "Hold to drop freely", None, |ui| {
            px::combo(
                ui,
                pal,
                "free_drop",
                &mut s.free_drop_key,
                &MOD_KEYS,
                COMBO_W,
            );
        });
        px::row(ui, pal, "Hold to span zones", None, |ui| {
            px::combo(ui, pal, "span", &mut s.span_key, &MOD_KEYS, COMBO_W);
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
                "Square corners and a border in the window's own colour, so nothing shows between snapped windows",
            ),
            |ui| {
                px::combo(ui, pal, "corners", &mut s.seamless, &CORNERS, COMBO_W);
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
        px::nested(ui, s.step_aside_for_windows_snap, |ui| {
            px::row(ui, pal, "Edge strip width", None, |ui| {
                px::slider(ui, pal, &mut s.step_aside_strip, 1..=60, 0, "px");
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
        let pal = self.theme.base;
        px::heading(ui, "Steps");
        ui.label(
            RichText::new("Zone edges in the editor, and edges of snapped windows, move in steps: screen fractions, aspect ratios and the edges of other zones.")
                .small()
                .color(pal.weak),
        );
        ui.add_space(6.0);
        let s = &mut self.edit.settings;
        px::row(ui, pal, "Hold for free resizing", None, |ui| {
            px::combo(
                ui,
                pal,
                "free_resize",
                &mut s.free_resize_key,
                &MOD_KEYS,
                COMBO_W,
            );
        });
        let ratios = &mut self.ratios_text;
        px::row(
            ui,
            pal,
            "Aspect ratios",
            Some("Comma separated, like 16:9, 4:3, 21:9"),
            |ui| {
                // The field adds its own 10 px margins.
                px::text_field(ui, pal, ratios, COMBO_W - 20.0);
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
        let pal = self.theme.base;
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
        px::nested(ui, s.remember_positions, |ui| {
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
            px::text_area(ui, pal, excluded, ui.available_width() - 20.0, 4);
        });
        let mut cleared = false;
        px::row(ui, pal, "Forget all saved positions", None, |ui| {
            cleared = px::button(ui, self.theme.buttons, "Forget").clicked();
        });
        if cleared {
            if crate::app::forget_positions() {
                self.status = "Saved positions cleared".into();
                self.status_is_error = false;
            } else {
                self.fail("Could not confirm deletion. Try again.");
            }
        }
    }
}

/// One pixel line on the sidebar's right edge, from the title bar to the window's end.
fn sidebar_divider(ui: &egui::Ui, pal: Pal) {
    let r = ui.clip_rect();
    let right = ui.max_rect().max.x + 10.0;
    let line = right - px::hairline(ui.ctx())..=right;
    ui.painter().rect_filled(
        egui::Rect::from_x_y_ranges(line, r.y_range()),
        0.0,
        pal.card_border,
    );
}

/// One pixel line along the footer's top edge.
fn footer_divider(ui: &egui::Ui, pal: Pal) {
    let r = ui.clip_rect();
    let top = ui.max_rect().min.y - 10.0;
    let line = top..=top + px::hairline(ui.ctx());
    ui.painter().rect_filled(
        egui::Rect::from_x_y_ranges(r.x_range(), line),
        0.0,
        pal.card_border,
    );
}

impl SettingsApp {
    fn apply_look(&mut self, ctx: &egui::Context) {
        let palette = self.edit.settings.palette;
        self.theme = Theme::new(palette);
        let look = Some((self.theme, ctx.pixels_per_point()));
        if self.applied_look != look {
            self.applied_look = look;
            self.theme.apply(ctx);
        }
        if palette == Palette::Windows {
            // Follow color changes made in Windows while this window is open.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn window(&mut self, ctx: &egui::Context) {
        let pal = self.theme.base;
        px::title_bar(ctx, pal, "ChoriZones", |size, pal| {
            crate::icon::app_icon_rgba_themed(size, pal.accent.to_array(), pal.weak.to_array())
        });
        egui::SidePanel::left("tabs")
            .resizable(false)
            .exact_width(NAV_W)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                for (t, name) in TABS {
                    if px::tab(ui, pal, self.tab == t, name).clicked() {
                        self.apply_texts();
                        self.tab = t;
                    }
                    ui.add_space(px::snap_len(ctx, 2.0));
                }
                sidebar_divider(ui, pal);
            });
        egui::TopBottomPanel::bottom("actions")
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg)
                    .inner_margin(egui::Margin::symmetric(PAGE_MARGIN, 10)),
            )
            .show(ctx, |ui| {
                footer_divider(ui, pal);
                ui.horizontal(|ui| self.footer(ui));
            });
        // The page reaches the title bar and the footer, so cards scroll under them.
        let strip = egui::Margin {
            right: SCROLL_STRIP,
            ..Default::default()
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg).inner_margin(strip))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("page", self.tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin {
                                left: PAGE_MARGIN,
                                right: PAGE_MARGIN - SCROLL_STRIP,
                                top: 16,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.tab {
                                    Tab::General => self.general(ui),
                                    Tab::Snapping => self.snapping(ui),
                                    Tab::Steps => self.steps(ui),
                                    Tab::Memory => self.memory(ui),
                                    Tab::About => self.about(ui),
                                }
                            });
                    });
            });
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.base;
        ui.with_layout(ULayout::right_to_left(Align::Center), |ui| {
            if px::button(ui, self.theme.buttons, "Defaults")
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
                .add_enabled_ui(changed_since_open, |ui| {
                    px::button(ui, self.theme.buttons, "Revert")
                })
                .inner
                .on_hover_text("Go back to how everything was when this window opened");
            if revert.clicked() {
                self.edit = self.original.clone();
                self.changed_monitors = self.original.monitor_layouts.keys().cloned().collect();
                self.sync_texts();
            }
            ui.with_layout(ULayout::left_to_right(Align::Center), |ui| {
                let (text, color) = if self.status.is_empty() {
                    ("Changes apply right away", pal.weak)
                } else if self.status_is_error {
                    (self.status.as_str(), pal.error)
                } else {
                    (self.status.as_str(), pal.text)
                };
                ui.add(egui::Label::new(RichText::new(text).small().color(color)).truncate());
            });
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
        self.apply_look(ctx);
        self.window(ctx);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_flushes_pending_edits() {
        assert!(should_save(true, Duration::ZERO));
        assert!(!should_save(false, Duration::ZERO));
        assert!(should_save(false, APPLY_DELAY));
    }

    /// Every page in every palette at common display scales: the text must sit in the same
    /// place whatever the palette, and never run past the window's right edge.
    #[test]
    fn pages_keep_their_layout_across_palettes_and_scales() {
        let rect = crate::geom::Rect::new(0, 0, 2560, 1440);
        let monitors: Vec<Monitor> = (1..=2)
            .map(|n| Monitor {
                key: format!("DISPLAY{n}"),
                name: format!("Display {n} (2560\u{d7}1440)"),
                rect,
                work: rect,
                dpi: 96,
                handle: n,
                primary: n == 1,
            })
            .collect();
        let mut cfg = Config::default();
        cfg.settings.updates = UpdateMode::Off;
        cfg.ensure_layouts(&monitors);
        let mut app = SettingsApp::new(cfg);
        app.monitors = monitors;
        for scale in [1.0, 1.25, 1.5] {
            for (tab, name) in TABS {
                app.tab = tab;
                let layouts = Palette::ALL.map(|(palette, _)| {
                    app.edit.settings.palette = palette;
                    app.applied_look = None;
                    let ctx = egui::Context::default();
                    px::install_fonts(&ctx);
                    let mut input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(WINDOW_W, WINDOW_H),
                        )),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    // The second frame has settled sizes.
                    let _ = ctx.run(input.clone(), |ctx| {
                        app.apply_look(ctx);
                        app.window(ctx);
                    });
                    let output = ctx.run(input, |ctx| {
                        app.apply_look(ctx);
                        app.window(ctx);
                    });
                    output
                        .shapes
                        .into_iter()
                        .filter_map(|item| match item.shape {
                            egui::Shape::Text(t) => {
                                Some((t.galley.text().to_owned(), t.pos, t.galley.size()))
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                });
                assert!(layouts[0].iter().any(|(text, _, _)| text == name));
                for (text, pos, size) in &layouts[0] {
                    assert!(
                        pos.x + size.x <= WINDOW_W,
                        "{text:?} is cut off on {name} at {scale}"
                    );
                }
                assert_eq!(layouts[0], layouts[1], "{name} at {scale}");
                assert_eq!(layouts[0], layouts[2], "{name} at {scale}");
            }
        }
    }
}
