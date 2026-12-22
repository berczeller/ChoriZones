// The background process: hooks, drag tracking, snapping, position memory
// and the tray. Everything runs on one thread with one message loop.

mod controls;
mod dragging;
mod events;
mod quick;
mod resizing;
mod restoration;
mod snapping;
mod tasks;
mod updates;
use crate::config::{self, Config, Layout};
use crate::editor::{self, EditResult};
use crate::geom::{self, Rect, StepInput};
use crate::memory::{self, Entry, PositionStore};
use crate::monitors::{self, Monitor};
use crate::overlay::{self, Guide, OverlayModel};
use crate::tray::{self, Item, WM_TRAY};
use crate::update::{self, Release};
use crate::win::{self, hwnd_from, hwnd_key};
use dragging::windows_snap_zone;
use events::{win_event, wndproc};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

pub mod command {
    pub const RELOAD: usize = 1;
    pub const FORGET: usize = 2;
    pub const EDIT: usize = 3;
    pub const CHECK: usize = 4;
    pub const INSTALL: usize = 5;
}

pub fn load_or_report() -> Option<Config> {
    Config::try_load(&config::config_path())
        .map_err(|e| {
            let msg = format!(
                "Could not open {}. Your file was left unchanged.\n{e}",
                config::config_path().display()
            );
            win::log(&msg);
            unsafe {
                MessageBoxW(
                    None,
                    &HSTRING::from(msg),
                    windows::core::w!("ChoriZones"),
                    MB_OK | MB_ICONERROR,
                );
            }
        })
        .ok()
}

pub const MAIN_CLASS: &str = "ChoriZones.Main";
pub const RELOAD_MESSAGE: &str = "ChoriZones.Reload";

const WM_EVENTS: u32 = WM_APP + 2;
const WM_EDITOR_DONE: u32 = WM_APP + 3;
const WM_UPDATE: u32 = WM_APP + 4;

const TIMER_DRAG: usize = 1;
const TIMER_TASKS: usize = 2;
const TIMER_SAVE: usize = 3;
const TIMER_BANNER: usize = 4;
const TIMER_RETRY: usize = 5;
const TIMER_UPDATE: usize = 6;

const FIRST_UPDATE_CHECK_MS: u32 = 45_000;
const UPDATE_INTERVAL_MS: u32 = 6 * 60 * 60 * 1000;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MOVESIZESTART: u32 = 0x000A;
const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

mod menu_id {
    pub const EDIT: usize = 1;
    pub const PAUSE: usize = 2;
    pub const SETTINGS: usize = 3;
    pub const DATA_FOLDER: usize = 4;
    pub const ADMIN: usize = 5;
    pub const QUIT: usize = 6;
    pub const CHECK_UPDATES: usize = 7;
    pub const INSTALL_UPDATE: usize = 8;
    pub const LAYOUT_BASE: usize = 1000;
}

#[derive(Clone, Debug)]
struct SnapInfo {
    monitor_key: String,
    zones: Vec<usize>,
    rect: Rect,
    /// Size before the window was first snapped, restored when dragged out.
    original: (i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Unknown,
    Move,
    Resize,
}

struct DragState {
    hwnd: HWND,
    start_rect: Rect,
    start_cursor: (i32, i32),
    mode: Mode,
    mon: Option<usize>,
    zones: Vec<Rect>,
    selection: Vec<usize>,
    anchor: Option<usize>,
    last_pick: Option<(Option<usize>, bool)>,
    last_resize: Option<(Rect, bool, i32, i32)>,
    stepped_aside: bool,
    free: bool,
    win_snap: bool,
    moved: bool,
    start_zoomed: bool,
}

enum Task {
    /// Puts a newly shown window where it was last time; the number counts retries.
    Restore(isize, u8),
    /// Puts a just-restored window back if the app moved it on its own.
    Guard(isize),
    /// Match the border to the window's background once it has repainted.
    TuneBorder(isize),
    /// A window Windows snapped itself: give it ChoriZones spacing and corners.
    AdoptWindowsSnap(isize, (i32, i32), u8),
}

enum UpdateMsg {
    Checked(Result<Option<Release>, String>),
    Installed(Result<std::path::PathBuf, String>),
}

/// Results from the update threads, picked up on the main thread via WM_UPDATE.
static UPDATE_RESULTS: Mutex<Vec<UpdateMsg>> = Mutex::new(Vec::new());

type Color = (u8, u8, u8);
struct Visuals {
    colors: (Color, Color),
    ratios: Vec<(String, f64)>,
    fractions: Vec<f64>,
}
impl Visuals {
    fn new(s: &config::Settings) -> Self {
        Self {
            colors: s.overlay_colors(),
            ratios: s.ratio_values(),
            fractions: s.fraction_values(),
        }
    }
}

struct App {
    visuals: Visuals,
    hwnd: HWND,
    config: Config,
    monitors: Vec<Monitor>,
    fingerprint: String,
    drag: Option<DragState>,
    snapped: HashMap<isize, SnapInfo>,
    store: PositionStore,
    store_dirty: bool,
    tasks: Vec<(Instant, Task)>,
    /// When each window was last shown, to skip repeated show events.
    seen: HashMap<isize, Instant>,
    /// Recently restored windows and where they belong, until the deadline.
    guards: HashMap<isize, (Rect, Instant)>,
    pending_restore: HashSet<isize>,
    last_foreground: isize,
    hooks: Vec<HWINEVENTHOOK>,
    gap_location_hook: Option<HWINEVENTHOOK>,
    light_taskbar: bool,
    tray_icon: Option<HICON>,
    /// Until when foreground changes may be Snap Assist picks after a Windows snap.
    windows_snap_until: Option<Instant>,
    update_available: Option<Release>,
    update_busy: bool,
    update_manual: bool,
    update_install: bool,
    update_notified: Option<String>,
    /// An installed update waiting for a drag or the editor to finish.
    pending_restart: Option<std::path::PathBuf>,
    /// Windows whose border is painted in the solid gap color, and that color.
    gap_borders: HashMap<isize, (u8, u8, u8)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static EVENTS: RefCell<(VecDeque<(u32, isize)>, bool)> = const { RefCell::new((VecDeque::new(), false)) };
    static EDITOR_RESULT: RefCell<Option<Option<Vec<EditResult>>>> = const { RefCell::new(None) };
    static MAIN_HWND: RefCell<isize> = const { RefCell::new(0) };
    /// Messages that arrived while the app state was busy, replayed by TIMER_RETRY.
    static DEFERRED: RefCell<Vec<(u32, usize)>> = const { RefCell::new(Vec::new()) };
    static MSG_IDS: RefCell<(u32, u32)> = const { RefCell::new((0, 0)) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

/// Refresh once after a batch of window changes, including commands from Quick Switch.
fn with_gap_refresh<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    with_app(|app| {
        let result = f(app);
        app.refresh_gaps();
        result
    })
}

fn main_hwnd() -> HWND {
    hwnd_from(MAIN_HWND.with(|h| *h.borrow()))
}

/// Starts the background process and runs its message loop until Quit.
pub fn run(updated: bool) {
    let Some(mut config) = load_or_report() else {
        return;
    };
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let class = HSTRING::from(MAIN_CLASS);
    let hwnd = unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            windows::core::w!("ChoriZones"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    };
    let Ok(hwnd) = hwnd else {
        win::log("could not create the main window");
        return;
    };
    MAIN_HWND.with(|h| *h.borrow_mut() = hwnd_key(hwnd));

    let monitors = monitors::enumerate();
    let mut changed = !config::config_path().exists();
    changed |= config.ensure_layouts(&monitors);
    if changed && let Err(e) = config.save(&config::config_path()) {
        win::log(&format!("could not save config: {e}"));
    }
    let msg_reload = unsafe { RegisterWindowMessageW(&HSTRING::from(RELOAD_MESSAGE)) };
    let msg_taskbar = unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) };
    MSG_IDS.with(|m| *m.borrow_mut() = (msg_reload, msg_taskbar));
    // Let a non-elevated settings window and Explorer reach us when we run as administrator.
    for m in [msg_reload, msg_taskbar] {
        unsafe {
            let _ = ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, None);
        }
    }
    let mut app = App::new(
        hwnd,
        config,
        monitors,
        PositionStore::load(&config::positions_path()),
    );
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    for (lo, hi) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        // Only needed to hide or show solid gaps along with their windows.
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ] {
        let h = unsafe { SetWinEventHook(lo, hi, None, Some(win_event), 0, 0, flags) };
        if h.is_invalid() {
            win::log(&format!("SetWinEventHook {lo:#x} failed"));
        } else {
            app.hooks.push(h);
        }
    }
    if !app.config.settings.startup_initialized {
        win::set_startup(true);
        app.config.settings.startup_initialized = true;
        app.save_config();
    }
    app.adopt_existing();
    app.refresh_looks();
    app.refresh_gaps();
    app.add_tray();
    let first_run = changed;
    APP.with(|a| *a.borrow_mut() = Some(app));
    unsafe {
        SetTimer(Some(hwnd), TIMER_UPDATE, FIRST_UPDATE_CHECK_MS, None);
    }
    if updated {
        tray::balloon(
            hwnd,
            "ChoriZones updated",
            &format!("You're now on version {}.", update::current_version()),
        );
    } else if first_run {
        tray::balloon(
            hwnd,
            "ChoriZones is running",
            "Drag a window to snap it to a zone. Right-click the tray icon to edit zones or open settings.",
        );
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    shutdown();
}

fn shutdown() {
    let app = APP.with(|a| a.borrow_mut().take());
    if let Some(app) = app {
        crate::gaps::show(&[], (0, 0, 0));
        for h in app.hooks.iter().chain(&app.gap_location_hook) {
            unsafe {
                let _ = UnhookWinEvent(*h);
            }
        }
        // Give snapped windows their normal corners back.
        for k in app.snapped.keys() {
            let h = hwnd_from(*k);
            if win::is_window(h) {
                win::set_seamless(h, false);
            }
        }
        tray::remove(app.hwnd);
        if app.store_dirty {
            let _ = app.store.save(&config::positions_path());
        }
    }
}

impl App {
    fn new(hwnd: HWND, config: Config, monitors: Vec<Monitor>, store: PositionStore) -> Self {
        Self {
            visuals: Visuals::new(&config.settings),
            hwnd,
            fingerprint: monitors::fingerprint(&monitors),
            monitors,
            config,
            drag: None,
            snapped: HashMap::new(),
            store,
            store_dirty: false,
            tasks: Vec::new(),
            seen: HashMap::new(),
            guards: HashMap::new(),
            pending_restore: HashSet::new(),
            last_foreground: hwnd_key(unsafe { GetForegroundWindow() }),
            hooks: Vec::new(),
            gap_location_hook: None,
            light_taskbar: win::taskbar_is_light(),
            tray_icon: None,
            windows_snap_until: None,
            update_available: None,
            update_busy: false,
            update_manual: false,
            update_install: false,
            update_notified: None,
            pending_restart: None,
            gap_borders: HashMap::new(),
        }
    }

    fn settings(&self) -> &config::Settings {
        &self.config.settings
    }

    fn save_config(&self) {
        let path = config::config_path();
        if let Err(e) = Config::try_load(&path) {
            win::log(&format!("Settings file left untouched: {e}"));
            return;
        }
        if let Err(e) = self.config.save(&path) {
            win::log(&format!("could not save config: {e}"));
        }
    }

    /// Whether snapped windows should get square corners and no border right now.
    fn seamless_wanted(&self) -> bool {
        self.settings().seamless_wanted()
    }

    /// Re-applies (or removes) the seamless look on every snapped window.
    fn refresh_looks(&mut self) {
        self.snapped.retain(|k, _| win::is_window(hwnd_from(*k)));
        let keys: Vec<isize> = self.snapped.keys().copied().collect();
        for k in keys {
            self.apply_look(hwnd_from(k));
        }
    }

    /// Square corners per the settings, then a border matched to the window's background.
    fn apply_look(&mut self, h: HWND) {
        let on = self.seamless_wanted();
        // set_seamless also resets the DWM border when corners stay rounded.
        self.gap_borders.remove(&hwnd_key(h));
        win::set_seamless(h, on);
        if on {
            self.schedule(Duration::from_millis(350), Task::TuneBorder(hwnd_key(h)));
        }
    }

    fn gaps_enabled(&self) -> bool {
        let s = self.settings();
        s.solid_gaps && s.spacing > 0 && !s.paused
    }

    // Keyboard moves and programmatic resizes can skip the normal drag events.
    fn watch_gap_moves(&mut self, enabled: bool) {
        if enabled && self.gap_location_hook.is_none() {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(win_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !hook.is_invalid() {
                self.gap_location_hook = Some(hook);
            }
        } else if !enabled && let Some(hook) = self.gap_location_hook.take() {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }

    /// Fills the spacing around snapped windows with the palette's accent when solid gaps
    /// are on. Windows that are hidden, minimized, maximized, on another virtual desktop,
    /// being dragged or moved out of their zone get no frame.
    fn refresh_gaps(&mut self) {
        let enabled = self.gaps_enabled() && !self.snapped.is_empty();
        self.watch_gap_moves(enabled);
        if !enabled {
            crate::gaps::show(&[], (0, 0, 0));
            for (k, _) in self.gap_borders.drain() {
                let h = hwnd_from(k);
                if win::is_window(h) {
                    win::set_border_color(h, None);
                }
            }
            return;
        }
        let color = self.settings().gap_color();
        let mut strips = Vec::new();
        let mut framed = HashMap::new();
        let dragged = self.drag.as_ref().map(|d| hwnd_key(d.hwnd));
        for (&k, info) in &self.snapped {
            let h = hwnd_from(k);
            if Some(k) == dragged
                || !win::is_visible(h)
                || win::is_iconic(h)
                || win::is_zoomed(h)
                || win::is_cloaked(h)
                || win::visible_rect(h).is_none_or(|r| !geom::rects_close(r, info.rect, 2))
            {
                continue;
            }
            if let Some(m) = self.monitors.iter().find(|m| m.key == info.monitor_key) {
                // Windows 11 rounds corners with an 8 px radius at 100% scaling.
                let under = m.scale(8) + 1;
                let frame = geom::gap_frame(info.rect, m.work, self.spacing_px(m), under);
                if !frame.is_empty() {
                    strips.extend(frame);
                    framed.insert(k, color);
                }
            }
        }
        crate::gaps::show(&strips, color);
        // Rounded windows keep Windows' grey border, which shows as a line against the gap
        // color. Square-corner windows already get a border in their own background color.
        if self.seamless_wanted() {
            self.gap_borders.clear();
            return;
        }
        for (&k, &c) in &framed {
            if self.gap_borders.get(&k) != Some(&c) {
                win::set_border_color(hwnd_from(k), Some(c));
            }
        }
        for k in self.gap_borders.keys() {
            let h = hwnd_from(*k);
            if !framed.contains_key(k) && win::is_window(h) {
                win::set_border_color(h, None);
            }
        }
        self.gap_borders = framed;
    }

    /// Stops treating a window as snapped and gives it its normal corners back.
    fn forget_snap(&mut self, k: isize) -> Option<SnapInfo> {
        self.gap_borders.remove(&k);
        let info = self.snapped.remove(&k);
        if info.is_some() {
            let h = hwnd_from(k);
            if win::is_window(h) {
                win::set_seamless(h, false);
            }
        }
        info
    }

    fn pulse(&self, mi: usize, r: Rect) {
        if self.settings().animations {
            overlay::pulse(r, self.colors().1, self.monitors[mi].dpi);
        }
    }

    fn refresh_monitors(&mut self) {
        self.replace_monitors(monitors::enumerate());
        if self.config.ensure_layouts(&self.monitors) {
            self.save_config();
        }
    }
    fn replace_monitors(&mut self, next: Vec<Monitor>) {
        if next != self.monitors {
            self.cancel_drag();
            self.guards.clear();
        }
        self.monitors = next;
        self.fingerprint = monitors::fingerprint(&self.monitors);
    }
    fn layout_for(&self, mon: &Monitor) -> Option<&Layout> {
        let id = *self.config.monitor_layouts.get(&mon.key)?;
        self.config.layout(id)
    }

    fn zones_px(&self, mi: usize) -> Vec<Rect> {
        let Some(m) = self.monitors.get(mi) else {
            return Vec::new();
        };
        self.layout_for(m)
            .map(|l| m.zone_rects(l, self.settings()))
            .unwrap_or_default()
    }

    fn colors(&self) -> ((u8, u8, u8), (u8, u8, u8)) {
        self.visuals.colors
    }

    fn spacing_px(&self, m: &Monitor) -> i32 {
        m.spacing_px(self.settings())
    }
    fn mon_index_by_key(&self, key: &str) -> Option<usize> {
        self.monitors.iter().position(|m| m.key == key)
    }
}

pub fn open_settings() {
    let exe = std::env::current_exe().unwrap_or_default();
    win::shell_open(None, &exe.display().to_string(), Some("--settings"));
}

/// Called by the editor when it closes. Deferred through a message so it never runs
/// while the app state is borrowed.
pub fn editor_closed(results: Option<Vec<EditResult>>) {
    EDITOR_RESULT.with(|r| *r.borrow_mut() = Some(results));
    unsafe {
        let _ = PostMessageW(Some(main_hwnd()), WM_EDITOR_DONE, WPARAM(0), LPARAM(0));
    }
}

/// Finds the running background process (used by the settings window and --replace).
pub fn find_main_window() -> Option<HWND> {
    unsafe {
        FindWindowW(&HSTRING::from(MAIN_CLASS), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
    }
}

fn delete_positions(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn forget_positions() -> bool {
    let Some(h) = find_main_window() else {
        return delete_positions(&config::positions_path()).is_ok();
    };
    unsafe {
        let msg = RegisterWindowMessageW(&HSTRING::from(RELOAD_MESSAGE));
        let mut reply = 0;
        SendMessageTimeoutW(
            h,
            msg,
            WPARAM(command::FORGET),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            2000,
            Some(&mut reply),
        )
        .0 != 0
            && reply == 1
    }
}
pub fn notify_main(wparam: usize) {
    if let Some(h) = find_main_window() {
        unsafe {
            let msg = RegisterWindowMessageW(&HSTRING::from(RELOAD_MESSAGE));
            let _ = PostMessageW(Some(h), msg, WPARAM(wparam), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::dragging::looks_like_resize;
    use super::*;

    #[test]
    fn resize_keeps_an_edge_per_axis() {
        let start = Rect::new(100, 100, 900, 700);
        // Dragging the right edge: left, top and bottom stay.
        assert!(looks_like_resize(start, Rect::new(100, 100, 1000, 700)));
        // Dragging the top-left corner: right and bottom stay.
        assert!(looks_like_resize(start, Rect::new(50, 40, 900, 700)));
        // Windows restoring a snapped window's size around the cursor: every edge moves.
        assert!(!looks_like_resize(start, Rect::new(300, 110, 700, 400)));
    }

    #[test]
    fn windows_snap_zones() {
        let work = Rect::new(0, 0, 5120, 1440);
        let half = windows_snap_zone(Rect::new(2560, 0, 5120, 1440), work, 6).unwrap();
        assert!((half.x - 0.5).abs() < 1e-9 && (half.w - 0.5).abs() < 1e-9);
        assert!(windows_snap_zone(Rect::new(0, 0, 5120, 1440), work, 6).is_none());
        assert!(windows_snap_zone(Rect::new(100, 50, 2000, 1000), work, 6).is_none());
    }

    fn empty_app() -> App {
        App::new(
            HWND::default(),
            Config::default(),
            Vec::new(),
            PositionStore::default(),
        )
    }

    #[test]
    fn gap_borders_follow_resets_color_changes_and_pause() {
        let mut app = empty_app();
        app.config.settings.solid_gaps = true;
        app.config.settings.spacing = 10;
        app.config.settings.seamless = config::Seamless::Never;
        let work = Rect::new(-20000, -20000, -19000, -19000);
        app.monitors.push(Monitor {
            handle: 1,
            rect: work,
            work,
            dpi: 96,
            key: "test".into(),
            name: "test".into(),
            primary: true,
        });
        let h = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows::core::w!("STATIC"),
                None,
                WS_POPUP | WS_VISIBLE,
                -19990,
                -19990,
                400,
                400,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let k = hwnd_key(h);
        app.snapped.insert(
            k,
            SnapInfo {
                monitor_key: "test".into(),
                zones: vec![0],
                rect: win::visible_rect(h).unwrap(),
                original: (400, 400),
            },
        );
        app.refresh_gaps();
        assert!(app.gap_location_hook.is_some());
        assert_eq!(app.gap_borders[&k], app.settings().palette.colors().accent);
        app.apply_look(h);
        assert!(!app.gap_borders.contains_key(&k));
        app.refresh_gaps();
        assert_eq!(app.gap_borders[&k], app.settings().palette.colors().accent);
        app.config.settings.gap_color = "#123456".into();
        app.refresh_gaps();
        assert_eq!(app.gap_borders[&k], (18, 52, 86));
        app.config.settings.paused = true;
        app.refresh_gaps();
        assert!(app.gap_location_hook.is_none());
        assert!(app.gap_borders.is_empty());
        unsafe { DestroyWindow(h).unwrap() };
    }

    #[test]
    fn unplugging_the_selected_monitor_cancels_the_drag() {
        let mut app = empty_app();
        let r = Rect::new(0, 0, 1920, 1080);
        app.replace_monitors(vec![Monitor {
            handle: 1,
            rect: r,
            work: r,
            dpi: 96,
            key: "test".into(),
            name: "test".into(),
            primary: true,
        }]);
        app.drag = Some(DragState {
            hwnd: HWND::default(),
            start_rect: r,
            start_cursor: (1, 1),
            mode: Mode::Move,
            mon: Some(0),
            zones: vec![r],
            selection: vec![0],
            anchor: None,
            last_pick: None,
            last_resize: None,
            stepped_aside: false,
            free: false,
            win_snap: false,
            moved: true,
            start_zoomed: false,
        });
        app.replace_monitors(app.monitors.clone());
        assert!(app.drag.is_some());
        app.replace_monitors(vec![]);
        assert!(app.drag.is_none());
        assert!(app.zones_px(0).is_empty());
        app.snap_to(HWND::default(), 0, vec![0], None);
        assert!(app.snapped.is_empty());
    }

    #[test]
    fn disabled_restores_drop_queued_work() {
        let mut app = empty_app();
        app.pending_restore.insert(1);
        app.guards
            .insert(1, (Rect::new(1, 2, 3, 4), Instant::now()));
        app.tasks.push((Instant::now(), Task::Restore(1, 0)));
        app.tasks.push((Instant::now(), Task::Guard(1)));
        app.config.settings.restore_new_windows = false;
        assert!(!app.restores_enabled());
        app.cancel_restores();
        assert!(app.tasks.is_empty() && app.pending_restore.is_empty() && app.guards.is_empty());
        app.config.settings.restore_new_windows = true;
        app.config.settings.remember_positions = false;
        assert!(!app.restores_enabled());
    }

    #[test]
    fn forget_reports_errors_and_accepts_missing_files() {
        let dir = std::env::temp_dir().join(format!("chorizones-delete-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("positions.json");
        std::fs::write(&file, "{}").unwrap();
        assert!(delete_positions(&dir).is_err());
        delete_positions(&file).unwrap();
        assert!(!file.exists());
        delete_positions(&file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn mixed_dpi_uses_the_monitor_containing_the_window() {
        let mut app = empty_app();
        for (i, dpi) in [96, 120, 144].into_iter().enumerate() {
            let x = i as i32 * 1920;
            let rect = Rect::new(x, 0, x + 1920, 1080);
            app.monitors.push(Monitor {
                handle: i as isize + 1,
                rect,
                work: rect,
                dpi,
                key: i.to_string(),
                name: i.to_string(),
                primary: i == 0,
            });
            assert_eq!(monitors::index_for_rect(&app.monitors, rect), Some(i));
            assert_eq!(app.monitors[i].scale(8), 8 + i as i32 * 2);
        }
        let f = monitors::fingerprint(&app.monitors);
        app.monitors.reverse();
        assert_eq!(f, monitors::fingerprint(&app.monitors));
        app.monitors.pop();
        assert_ne!(f, monitors::fingerprint(&app.monitors));
    }
}
