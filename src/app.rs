// The background process: hooks, drag tracking, snapping, position memory
// and the tray. Everything runs on one thread with one message loop.

use crate::config::{self, Config, Layout};
use crate::editor::{self, EditResult};
use crate::geom::{self, Rect, StepInput};
use crate::memory::{self, Entry, PositionStore};
use crate::monitors::{self, Monitor};
use crate::overlay::{self, Guide, OverlayModel};
use crate::tray::{self, Item, WM_TRAY};
use crate::update::{self, Release};
use crate::win::{self, hwnd_from, hwnd_key};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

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

struct App {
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

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn main_hwnd() -> HWND {
    hwnd_from(MAIN_HWND.with(|h| *h.borrow()))
}

unsafe extern "system" fn win_event(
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

/// Starts the background process and runs its message loop until Quit.
pub fn run(updated: bool) {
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

    let mut config = Config::load(&config::config_path());
    let monitors = monitors::enumerate();
    let mut changed = !config::config_path().exists();
    for m in &monitors {
        changed |= config.ensure_monitor_layout(&m.key, &m.name).1;
    }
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
    let mut app = App {
        hwnd,
        fingerprint: monitors::fingerprint(&monitors),
        monitors,
        config,
        drag: None,
        snapped: HashMap::new(),
        store: PositionStore::load(&config::positions_path()),
        store_dirty: false,
        tasks: Vec::new(),
        seen: HashMap::new(),
        guards: HashMap::new(),
        pending_restore: HashSet::new(),
        last_foreground: hwnd_key(unsafe { GetForegroundWindow() }),
        hooks: Vec::new(),
        light_taskbar: win::taskbar_is_light(),
        tray_icon: None,
        windows_snap_until: None,
        update_available: None,
        update_busy: false,
        update_manual: false,
        update_install: false,
        update_notified: None,
        pending_restart: None,
    };
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    for (lo, hi) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW),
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
        for h in &app.hooks {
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
    fn settings(&self) -> &config::Settings {
        &self.config.settings
    }

    fn save_config(&self) {
        if let Err(e) = self.config.save(&config::config_path()) {
            win::log(&format!("could not save config: {e}"));
        }
    }

    fn tray_tip(&self) -> String {
        if self.settings().paused {
            "ChoriZones (paused)".into()
        } else {
            "ChoriZones".into()
        }
    }

    fn add_tray(&mut self) {
        let icon = crate::icon::tray_icon(self.light_taskbar, self.settings().paused);
        tray::add(self.hwnd, icon, &self.tray_tip());
        self.swap_tray_icon(icon);
    }

    fn refresh_tray(&mut self) {
        let icon = crate::icon::tray_icon(self.light_taskbar, self.settings().paused);
        tray::update(self.hwnd, icon, &self.tray_tip());
        self.swap_tray_icon(icon);
    }

    fn swap_tray_icon(&mut self, icon: Option<HICON>) {
        if let Some(old) = std::mem::replace(&mut self.tray_icon, icon) {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }

    /// Whether snapped windows should get square corners and no border right now.
    fn seamless_wanted(&self) -> bool {
        let s = self.settings();
        !s.paused
            && match s.seamless {
                config::Seamless::Auto => s.spacing <= 0,
                config::Seamless::Always => true,
                config::Seamless::Never => false,
            }
    }

    /// Re-applies (or removes) the seamless look on every snapped window.
    fn refresh_looks(&mut self) {
        let on = self.seamless_wanted();
        self.snapped.retain(|k, _| win::is_window(hwnd_from(*k)));
        let keys: Vec<isize> = self.snapped.keys().copied().collect();
        for k in keys {
            if on {
                self.apply_look(hwnd_from(k));
            } else {
                win::set_seamless(hwnd_from(k), false);
            }
        }
    }

    /// Square corners per the settings, then a border matched to the window's background.
    fn apply_look(&mut self, h: HWND) {
        let on = self.seamless_wanted();
        win::set_seamless(h, on);
        if on {
            self.schedule(Duration::from_millis(350), Task::TuneBorder(hwnd_key(h)));
        }
    }

    /// Stops treating a window as snapped and gives it its normal corners back.
    fn forget_snap(&mut self, k: isize) -> Option<SnapInfo> {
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
        self.monitors = monitors::enumerate();
        self.fingerprint = monitors::fingerprint(&self.monitors);
        let mut changed = false;
        for m in &self.monitors {
            changed |= self.config.ensure_monitor_layout(&m.key, &m.name).1;
        }
        if changed {
            self.save_config();
        }
    }

    fn layout_for(&self, mon: &Monitor) -> Option<&Layout> {
        let id = *self.config.monitor_layouts.get(&mon.key)?;
        self.config.layout(id)
    }

    /// Keeps zones that reach past the screen edge (the square-corner overlap) from
    /// spilling onto a neighbouring monitor.
    fn clip_to_outer_edges(m: &Monitor, mut r: Rect) -> Rect {
        let (cx, cy) = r.center();
        if r.l < m.rect.l && monitors::point_on_any(m.rect.l - 1, cy) {
            r.l = m.rect.l;
        }
        if r.r > m.rect.r && monitors::point_on_any(m.rect.r, cy) {
            r.r = m.rect.r;
        }
        if r.t < m.rect.t && monitors::point_on_any(cx, m.rect.t - 1) {
            r.t = m.rect.t;
        }
        if r.b > m.rect.b && monitors::point_on_any(cx, m.rect.b) {
            r.b = m.rect.b;
        }
        r
    }

    fn zones_px(&self, mi: usize) -> Vec<Rect> {
        let m = &self.monitors[mi];
        let spacing = self.spacing_px(m);
        self.layout_for(m)
            .map(|l| {
                l.zones
                    .iter()
                    .map(|z| Self::clip_to_outer_edges(m, geom::zone_to_px(z, m.work, spacing)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn colors(&self) -> ((u8, u8, u8), (u8, u8, u8)) {
        win::theme_colors(self.settings())
    }

    /// Spacing in pixels on a monitor. With square corners on and no positive spacing,
    /// windows reach under their neighbours and past the screen edge by the width of
    /// the border Windows removed: it stays as a see-through band (1 px at 100%,
    /// 2 px at 125% to 200%), which would show the desktop between windows.
    fn spacing_px(&self, m: &Monitor) -> i32 {
        let s = m.scale(self.settings().spacing);
        let border = (m.dpi as i32 + 95) / 96;
        if self.seamless_wanted() && s <= 0 {
            s - 2 * border
        } else {
            s
        }
    }

    fn mon_index_by_key(&self, key: &str) -> Option<usize> {
        self.monitors.iter().position(|m| m.key == key)
    }

    fn schedule(&mut self, after: Duration, task: Task) {
        self.tasks.push((Instant::now() + after, task));
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_TASKS, 100, None);
        }
    }

    fn mark_store_dirty(&mut self) {
        self.store_dirty = true;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SAVE, 1500, None);
        }
    }

    // ---- events ---------------------------------------------------------------

    fn on_event(&mut self, event: u32, hwnd: HWND) {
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

    fn on_show(&mut self, hwnd: HWND) {
        let s = self.settings();
        if s.paused || !s.remember_positions || !s.restore_new_windows {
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

    fn run_tasks(&mut self) {
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.tasks)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        self.tasks = rest;
        for (_, task) in due {
            match task {
                Task::Restore(k, tries) => self.restore(hwnd_from(k), tries),
                Task::Guard(k) => self.guard(k),
                Task::TuneBorder(k) => {
                    let h = hwnd_from(k);
                    if self.snapped.contains_key(&k)
                        && self.seamless_wanted()
                        && win::is_window(h)
                        && let Some(c) = win::edge_color(h)
                    {
                        win::set_border_color(h, Some(c));
                    }
                }
                Task::AdoptWindowsSnap(k, original, tries) => {
                    self.adopt_windows_snap(hwnd_from(k), original, tries)
                }
            }
        }
        if self.tasks.is_empty() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_TASKS);
            }
        }
    }

    // ---- drag tracking ----------------------------------------------------------

    fn drag_start(&mut self, hwnd: HWND) {
        if self.settings().paused || editor::is_open() || !win::is_manageable(hwnd) {
            return;
        }
        if memory::excluded(hwnd, self.settings()) {
            return;
        }
        self.guards.remove(&hwnd_key(hwnd));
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

    fn drag_tick(&mut self) {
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
            Mode::Resize => self.tick_resize(&d, x, y),
            Mode::Unknown => {}
        }
        self.drag = Some(d);
    }

    fn tick_move(&mut self, d: &mut DragState, x: i32, y: i32) {
        if !d.moved {
            // A click on the title bar starts the move loop too; wait for real movement.
            if (x - d.start_cursor.0).abs() <= 4 && (y - d.start_cursor.1).abs() <= 4 {
                return;
            }
            d.moved = true;
        }
        let s = self.settings().clone();
        d.free = win::mod_down(s.free_drop_key);
        let Some(mi) = monitors::index_at(&self.monitors, x, y) else {
            return;
        };
        if d.mon != Some(mi) {
            d.mon = Some(mi);
            d.zones = self.zones_px(mi);
            d.anchor = None;
        }
        let m = &self.monitors[mi];
        d.stepped_aside = s.step_aside_for_windows_snap
            && d.win_snap
            && in_windows_snap_strip(m, x, y, s.step_aside_strip);
        if d.free || d.stepped_aside || d.zones.is_empty() {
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
        if win::mod_down(s.span_key) {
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
            d.selection = pick.into_iter().collect();
        }
        let label = if s.show_aspect_indicator {
            geom::union_of(&d.zones, &d.selection)
                .map(|u| geom::aspect_label(u.w(), u.h(), &s.ratio_values()))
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

    fn tick_resize(&self, d: &DragState, x: i32, y: i32) {
        let s = self.settings();
        let Some(r) = win::visible_rect(d.hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, r) else {
            return;
        };
        let stepped = self.wants_steps(d.hwnd) && !win::mod_down(s.free_resize_key);
        let (shown, guides) = if stepped {
            self.step_resize_guides(d.hwnd, d.start_rect, r, mi)
        } else {
            (r, Vec::new())
        };
        // The edge highlight shows where the edge will land when you let go.
        let marked = !guides.is_empty();
        if guides.is_empty() {
            overlay::hide();
        } else {
            let m = &self.monitors[mi];
            let (zone_color, highlight_color) = self.colors();
            overlay::show(OverlayModel {
                monitor: m.rect,
                dpi: m.dpi,
                zones: Vec::new(),
                highlight: Vec::new(),
                numbers: false,
                label: None,
                banner: None,
                guides,
                zone_color,
                highlight_color,
                alpha: s.overlay_opacity.max(60),
                animate: s.animations,
            });
        }
        if marked {
            overlay::hide_indicator();
        } else if s.show_aspect_indicator {
            let mut text = geom::aspect_label(shown.w(), shown.h(), &s.ratio_values());
            if stepped && shown != r {
                text = format!("→ {text}");
            }
            overlay::show_indicator(x, y, &text, self.monitors[mi].dpi);
        }
    }

    fn wants_steps(&self, hwnd: HWND) -> bool {
        let s = self.settings();
        s.ratio_steps_all_windows || (s.linked_resize && self.snapped.contains_key(&hwnd_key(hwnd)))
    }

    fn drag_end(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
        }
        overlay::hide();
        overlay::hide_indicator();
        win::trim_memory();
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
                        self.snap_to(d.hwnd, mi, d.selection.clone(), Some(d.start_rect));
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

    /// Snaps a window to the union of `sel` zones on monitor `mi`.
    fn snap_to(&mut self, hwnd: HWND, mi: usize, sel: Vec<usize>, before: Option<Rect>) {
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
    fn adopt_windows_snap(&mut self, hwnd: HWND, original: (i32, i32), tries: u8) {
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
        let target = Self::clip_to_outer_edges(&m, geom::zone_to_px(&zone, m.work, spacing));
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

    fn unsnap_after_drag(&mut self, hwnd: HWND) {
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

    fn step_resize(&self, hwnd: HWND, start: Rect, now: Rect, mi: usize) -> Rect {
        self.step_resize_guides(hwnd, start, now, mi).0
    }

    /// Where a resized window's moving edges land in ratio steps, plus guide lines for
    /// the nearby steps (the chosen one marked active).
    fn step_resize_guides(
        &self,
        hwnd: HWND,
        start: Rect,
        now: Rect,
        mi: usize,
    ) -> (Rect, Vec<Guide>) {
        let s = self.settings();
        let m = &self.monitors[mi];
        let spacing = self.spacing_px(m);
        let fractions = s.fraction_values();
        let ratios = s.ratio_values();
        let k = hwnd_key(hwnd);
        let mut edges_x = Vec::new();
        let mut edges_y = Vec::new();
        for z in self.zones_px(mi) {
            edges_x.extend([z.l, z.r, z.l - spacing, z.r + spacing]);
            edges_y.extend([z.t, z.b, z.t - spacing, z.b + spacing]);
        }
        for (other, info) in &self.snapped {
            if *other != k && info.monitor_key == m.key {
                let r = info.rect;
                edges_x.extend([r.l - spacing, r.r + spacing]);
                edges_y.extend([r.t - spacing, r.b + spacing]);
            }
        }
        let mut out = now;
        let min = m.scale(120);
        let step = |horizontal: bool, moving_is_max: bool, v: i32, opposite: i32, cross: i32| {
            let cands = geom::step_candidates_labeled(&StepInput {
                horizontal,
                work: m.work,
                opposite,
                cross,
                moving_is_max,
                fractions: &fractions,
                ratios: &ratios,
                other_edges: if horizontal { &edges_x } else { &edges_y },
                min_size: min,
                gap: spacing,
            });
            cands
                .iter()
                .map(|c| c.0)
                .min_by_key(|c| (c - v).abs())
                .unwrap_or(v)
        };
        if (now.l - start.l).abs() > 1 {
            out.l = step(true, false, now.l, now.r, now.h());
        } else if (now.r - start.r).abs() > 1 {
            out.r = step(true, true, now.r, now.l, now.h());
        }
        if (now.t - start.t).abs() > 1 {
            out.t = step(false, false, now.t, now.b, out.w());
        } else if (now.b - start.b).abs() > 1 {
            out.b = step(false, true, now.b, now.t, out.w());
        }
        // Highlight the edge being dragged where it will land, labelled with the ratio.
        let label = geom::aspect_label(out.w(), out.h(), &ratios)
            .split(" · ")
            .next()
            .unwrap_or_default()
            .to_string();
        let mut guides = Vec::new();
        let mut mark = |pos: i32, vertical: bool| {
            let span = if vertical {
                (out.t, out.b)
            } else {
                (out.l, out.r)
            };
            let label = if guides.is_empty() {
                label.clone()
            } else {
                String::new()
            };
            guides.push(Guide {
                pos,
                vertical,
                span,
                label,
            });
        };
        if (now.l - start.l).abs() > 1 {
            mark(out.l, true);
        } else if (now.r - start.r).abs() > 1 {
            mark(out.r, true);
        }
        if (now.t - start.t).abs() > 1 {
            mark(out.t, false);
        } else if (now.b - start.b).abs() > 1 {
            mark(out.b, false);
        }
        (out, guides)
    }

    fn resize_end(&mut self, d: &DragState) {
        let k = hwnd_key(d.hwnd);
        let Some(now) = win::visible_rect(d.hwnd) else {
            return;
        };
        let Some(mi) = monitors::index_for_rect(&self.monitors, now) else {
            return;
        };
        let stepped = self.wants_steps(d.hwnd) && !win::mod_down(self.settings().free_resize_key);
        let new = if stepped {
            self.step_resize(d.hwnd, d.start_rect, now, mi)
        } else {
            now
        };
        if new != now {
            win::set_visible_rect(d.hwnd, new);
        }
        if stepped && self.snapped.contains_key(&k) {
            self.pulse(mi, new);
        }
        let mut moved = vec![d.hwnd];
        if let Some(info) = self.snapped.get(&k).cloned() {
            if self.settings().linked_resize {
                moved.extend(self.resize_neighbors(k, &info, d.start_rect, new, mi));
            }
            if let Some(i) = self.snapped.get_mut(&k) {
                i.rect = new;
            }
        }
        for h in moved {
            self.record(h);
        }
    }

    /// Moves the shared edge of neighbouring snapped windows along with the resized one.
    fn resize_neighbors(
        &mut self,
        k: isize,
        info: &SnapInfo,
        old: Rect,
        new: Rect,
        mi: usize,
    ) -> Vec<HWND> {
        let m = &self.monitors[mi];
        let spacing = self.spacing_px(m);
        let tol = m.scale(4) + 2;
        let min = m.scale(120);
        let mut out = Vec::new();
        let others: Vec<(isize, SnapInfo)> = self
            .snapped
            .iter()
            .filter(|(o, i)| **o != k && i.monitor_key == info.monitor_key)
            .map(|(o, i)| (*o, i.clone()))
            .collect();
        for (o, oi) in others {
            let mut r = oi.rect;
            let v_overlap = r.b > old.t && r.t < old.b;
            let h_overlap = r.r > old.l && r.l < old.r;
            let mut changed = false;
            if new.r != old.r
                && v_overlap
                && (r.l - (old.r + spacing)).abs() <= tol
                && r.r - (new.r + spacing) >= min
            {
                r.l = new.r + spacing;
                changed = true;
            }
            if new.l != old.l
                && v_overlap
                && (r.r - (old.l - spacing)).abs() <= tol
                && (new.l - spacing) - r.l >= min
            {
                r.r = new.l - spacing;
                changed = true;
            }
            if new.b != old.b
                && h_overlap
                && (r.t - (old.b + spacing)).abs() <= tol
                && r.b - (new.b + spacing) >= min
            {
                r.t = new.b + spacing;
                changed = true;
            }
            if new.t != old.t
                && h_overlap
                && (r.b - (old.t - spacing)).abs() <= tol
                && (new.t - spacing) - r.t >= min
            {
                r.b = new.t - spacing;
                changed = true;
            }
            let h = hwnd_from(o);
            if changed && win::is_window(h) {
                win::set_visible_rect(h, r);
                if let Some(i) = self.snapped.get_mut(&o) {
                    i.rect = r;
                }
                out.push(h);
            }
        }
        out
    }

    // ---- position memory --------------------------------------------------------

    fn record(&mut self, hwnd: HWND) {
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

    fn restore(&mut self, hwnd: HWND, tries: u8) {
        let k = hwnd_key(hwnd);
        if self.settings().paused || self.drag.as_ref().is_some_and(|d| d.hwnd == hwnd) {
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
    fn start_guard(&mut self, hwnd: HWND, target: Rect) {
        let k = hwnd_key(hwnd);
        self.guards
            .insert(k, (target, Instant::now() + Duration::from_millis(3200)));
        for ms in [500, 1200, 2000, 3000] {
            self.schedule(Duration::from_millis(ms), Task::Guard(k));
        }
    }

    fn guard(&mut self, k: isize) {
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

    /// Shows the zones of a monitor with a caption for a moment.
    fn flash(&self, mi: usize, banner: &str) {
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
    fn adopt_if_in_zone(&mut self, hwnd: HWND) {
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
    fn adopt_existing(&mut self) {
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
    fn reflow(&mut self, monitor_key: &str, by_geometry: bool) {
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

    // ---- editor, tray and settings ---------------------------------------------

    fn open_editor(&mut self) {
        self.refresh_monitors();
        let list: Vec<(Monitor, Layout)> = self
            .monitors
            .iter()
            .filter_map(|m| self.layout_for(m).map(|l| (m.clone(), l.clone())))
            .collect();
        overlay::hide();
        editor::open(self.settings(), &self.monitors, &list);
    }

    fn apply_editor(&mut self, results: Vec<EditResult>) {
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

    fn reload_config(&mut self) {
        let was_paused = self.settings().paused;
        let was_seamless = self.seamless_wanted();
        let before = (
            self.config.layouts.clone(),
            self.config.monitor_layouts.clone(),
            self.config.settings.spacing,
            was_seamless,
        );
        self.config = Config::load(&config::config_path());
        self.refresh_monitors();
        // Layouts may have been reassigned or deleted in Settings. Other settings (colors,
        // keys...) must not touch windows, as live apply reloads several times a second.
        let after = (
            self.config.layouts.clone(),
            self.config.monitor_layouts.clone(),
            self.config.settings.spacing,
            self.seamless_wanted(),
        );
        if before != after {
            let keys: Vec<String> = self.monitors.iter().map(|m| m.key.clone()).collect();
            for k in keys {
                self.reflow(&k, true);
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

    fn set_paused(&mut self, paused: bool) {
        self.config.settings.paused = paused;
        self.save_config();
        self.refresh_tray();
        if paused {
            self.drag = None;
            overlay::hide();
            overlay::hide_indicator();
        }
        // Pausing turns square corners off, which changes the overlap; move windows to match.
        let keys: Vec<String> = self.monitors.iter().map(|m| m.key.clone()).collect();
        for k in keys {
            self.reflow(&k, true);
        }
        self.refresh_looks();
    }

    // ---- updates -----------------------------------------------------------------

    /// Starts a background update check. `install` installs a newer release right away;
    /// `manual` reports the result even when there is nothing new.
    fn start_update_check(&mut self, install: bool, manual: bool) {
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

    fn start_install(&mut self, release: Release) {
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

    fn on_update(&mut self, msg: UpdateMsg) {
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

    fn tray_items(&self) -> Vec<Item> {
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

    fn tray_command(&mut self, id: usize) {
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
                    let key = m.key.clone();
                    let name = l.name.clone();
                    self.config.monitor_layouts.insert(key.clone(), l.id);
                    self.save_config();
                    self.reflow(&key, false);
                    self.flash(mi, &format!("{}. {name}", li + 1));
                }
            }
            _ => {}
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

/// A resize keeps at least one edge fixed on each axis; Windows restoring a snapped
/// window's size as a move starts, or a DPI change between monitors, moves both.
fn looks_like_resize(start: Rect, now: Rect) -> bool {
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
fn windows_snap_zone(r: Rect, work: Rect, tol: i32) -> Option<config::Zone> {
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

fn process_events(hwnd: HWND) {
    let events: Vec<(u32, isize)> = EVENTS.with(|e| {
        let mut e = e.borrow_mut();
        e.1 = false;
        e.0.drain(..).collect()
    });
    if events.is_empty() {
        return;
    }
    let done = with_app(|a| {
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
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
                    with_app(|a| a.run_tasks());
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
                if let Some(items) = with_app(|a| {
                    a.refresh_monitors();
                    a.tray_items()
                }) {
                    // The menu runs its own message loop, so the app state must not be borrowed here.
                    let chosen = tray::show_menu(hwnd, &items);
                    if chosen != 0 {
                        with_app(|a| a.tray_command(chosen));
                    }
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
            win::trim_memory();
            let ran = with_app(|a| {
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
            if with_app(|a| a.refresh_monitors()).is_none() {
                defer(hwnd, msg, 0);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            with_app(|a| {
                a.refresh_monitors();
                let light = win::taskbar_is_light();
                if light != a.light_taskbar {
                    a.light_taskbar = light;
                    a.refresh_tray();
                }
            });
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
            if msg != 0 && (msg == msg_reload || msg == msg_taskbar) {
                let ran = with_app(|a| {
                    if msg == msg_taskbar {
                        a.add_tray();
                    } else if wp.0 == 2 {
                        a.store = PositionStore::default();
                        a.store_dirty = false;
                    } else if wp.0 == 3 {
                        a.open_editor();
                    } else if wp.0 == 4 {
                        a.start_update_check(false, true);
                    } else if wp.0 == 5 {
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

/// Finds the running background process (used by the settings window and --replace).
pub fn find_main_window() -> Option<HWND> {
    unsafe {
        FindWindowW(&HSTRING::from(MAIN_CLASS), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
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
}
