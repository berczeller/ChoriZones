use super::*;
use crate::gdi::{
    Painter,
    TextAlign::{Center, Left},
    Typeface, mix,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const CLASS: PCWSTR = windows::core::w!("ChoriZones.QuickSwitch");
const WIDTH: i32 = 352;
const TOP: i32 = 94;
const ROW: i32 = 56;
const FOOT: i32 = 54;
const BUTTON_PX: i32 = 12;

#[derive(Copy, Clone, PartialEq, Eq)]
enum Action {
    Display(usize),
    Layout(usize),
    Page(bool),
    Swap,
    Edit,
    Settings,
    More,
}

struct Popup {
    monitors: Vec<Monitor>,
    config: Config,
    display: usize,
    first: usize,
    rows: usize,
    scale: f64,
    light: bool,
    hover: Option<Action>,
}

thread_local! {
    static POPUP: RefCell<Option<(HWND, Popup)>> = const { RefCell::new(None) };
}

impl Popup {
    fn current(&self) -> Option<u32> {
        self.config
            .monitor_layouts
            .get(&self.monitors[self.display].key)
            .copied()
    }

    fn select(&mut self, index: usize) {
        self.display = index;
        let current = self.current();
        let row = self
            .config
            .layouts
            .iter()
            .position(|l| Some(l.id) == current)
            .unwrap_or(0);
        self.first = row / self.rows * self.rows;
        self.hover = Some(Action::Layout(row));
    }

    fn px(&self, x: i32) -> i32 {
        (x as f64 * self.scale).round() as i32
    }

    fn rect(&self, l: i32, t: i32, r: i32, b: i32) -> Rect {
        Rect::new(self.px(l), self.px(t), self.px(r), self.px(b))
    }

    fn pages(&self) -> bool {
        self.rows < self.config.layouts.len()
    }

    fn bottom(&self) -> i32 {
        TOP + self.rows as i32 * ROW
    }

    fn height(&self) -> i32 {
        self.bottom() + FOOT + if self.pages() { 34 } else { 0 }
    }

    fn next(&self) -> usize {
        (self.display + 1) % self.monitors.len()
    }

    fn buttons(&self) -> Vec<(Action, Rect)> {
        let mut buttons = Vec::new();
        if self.monitors.len() > 2 {
            buttons.push((
                Action::Display((self.display + self.monitors.len() - 1) % self.monitors.len()),
                self.rect(12, 51, 53, 85),
            ));
            buttons.push((Action::Display(self.next()), self.rect(299, 51, 340, 85)));
        } else {
            let w = if self.monitors.len() == 1 { 328 } else { 160 };
            for i in 0..self.monitors.len() {
                let x = 12 + i as i32 * 168;
                buttons.push((Action::Display(i), self.rect(x, 51, x + w, 85)));
            }
        }
        for i in 0..self.rows.min(self.config.layouts.len() - self.first) {
            let y = TOP + ROW * i as i32;
            buttons.push((
                Action::Layout(i + self.first),
                self.rect(12, y, 340, y + ROW - 4),
            ));
        }
        if self.pages() {
            let y = self.bottom();
            if self.first > 0 {
                buttons.push((Action::Page(false), self.rect(12, y, 98, y + 30)));
            }
            if self.first + self.rows < self.config.layouts.len() {
                buttons.push((Action::Page(true), self.rect(254, y, 340, y + 30)));
            }
        }
        let y = self.height() - FOOT + 9;
        // Leave extra room for "Edit zones" when four actions share the footer.
        let actions: &[_] = if self.monitors.len() > 1 {
            &[
                (Action::Swap, 80),
                (Action::Edit, 100),
                (Action::Settings, 86),
                (Action::More, 66),
            ]
        } else {
            &[
                (Action::Edit, 120),
                (Action::Settings, 112),
                (Action::More, 100),
            ]
        };
        let mut x = 12;
        for &(action, width) in actions {
            buttons.push((action, self.rect(x, y, x + width - 4, y + 35)));
            x += width;
        }
        buttons
    }

    fn hit(&self, lp: LPARAM) -> Option<Action> {
        let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        self.buttons()
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(a, _)| a)
    }

    fn paint(&self, hwnd: HWND) {
        let (bg, panel, ink, weak, accent) = if self.light {
            (
                (250, 251, 251),
                (237, 243, 242),
                (26, 39, 41),
                (79, 102, 102),
                (14, 116, 102),
            )
        } else {
            (
                (25, 35, 39),
                (34, 46, 50),
                (241, 247, 246),
                (177, 196, 195),
                (94, 211, 186),
            )
        };
        let full = self.rect(0, 0, WIDTH, self.height());
        let p = Painter::begin(hwnd, full.w(), full.h());
        p.fill(full, bg);
        p.fill(self.rect(0, 0, WIDTH, 43), panel);
        p.fill(
            self.rect(0, self.height() - FOOT, WIDTH, self.height() - FOOT + 1),
            mix(bg, weak, 0.3),
        );
        let logo = crate::icon::app_icon_rgba(11);
        for (i, pixel) in logo.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let x = 16 + (i % 11) as i32 * 2;
            let y = 10 + (i / 11) as i32 * 2;
            p.fill(
                self.rect(x, y, x + 2, y + 2),
                (pixel[0], pixel[1], pixel[2]),
            );
        }
        p.text(
            self.rect(47, 0, 202, 43),
            if self.config.settings.paused {
                "ChoriZones · Paused"
            } else {
                "ChoriZones"
            },
            ink,
            self.px(if self.config.settings.paused { 18 } else { 22 }),
            Typeface::Title,
            Left,
        );
        let m = &self.monitors[self.display];
        p.text(
            self.rect(204, 0, 340, 43),
            &format!("{} × {}", m.rect.w(), m.rect.h()),
            weak,
            self.px(13),
            Typeface::Body,
            Center,
        );
        if self.monitors.len() > 2 {
            p.text(
                self.rect(54, 51, 298, 85),
                &m.name,
                ink,
                self.px(13),
                Typeface::Body,
                Center,
            );
        }
        if self.pages() {
            let y = self.bottom();
            p.text(
                self.rect(98, y, 254, y + 30),
                &format!(
                    "{} / {}",
                    1 + self.first / self.rows,
                    self.config.layouts.len().div_ceil(self.rows)
                ),
                weak,
                self.px(13),
                Typeface::Body,
                Center,
            );
        }
        for (a, r) in self.buttons() {
            let active = match a {
                Action::Display(i) => i == self.display,
                Action::Layout(i) => Some(self.config.layouts[i].id) == self.current(),
                _ => false,
            };
            let focused = self.hover == Some(a);
            let fill = if active {
                mix(bg, accent, 0.15)
            } else if focused {
                mix(bg, weak, 0.16)
            } else {
                panel
            };
            if active || focused || !matches!(a, Action::Layout(_)) {
                p.panel(
                    r,
                    fill,
                    if focused || active { accent } else { fill },
                    self.px(1),
                );
            }
            let swap_label;
            let label = match a {
                Action::Display(i) if self.monitors.len() > 2 => {
                    if i == self.next() {
                        "›"
                    } else {
                        "‹"
                    }
                }
                Action::Display(i) => self.monitors[i]
                    .name
                    .split(" (")
                    .next()
                    .unwrap_or("Display"),
                Action::Edit => "Edit zones",
                Action::Settings => "Settings",
                Action::More => "More…",
                Action::Swap => {
                    let target = self.monitors[self.next()]
                        .name
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("?");
                    swap_label = format!("Swap: {target}");
                    &swap_label
                }
                Action::Page(true) => "Next ›",
                Action::Page(false) => "‹ Back",
                Action::Layout(i) => {
                    let layout = &self.config.layouts[i];
                    let mini = Rect::new(
                        r.l + self.px(12),
                        r.t + self.px(11),
                        r.l + self.px(64),
                        r.b - self.px(11),
                    );
                    for z in &layout.zones {
                        let mut zone = geom::zone_to_px_raw(z, mini).intersection(&mini);
                        if zone.w() > 2 && zone.h() > 2 {
                            zone.r -= self.px(2).min(zone.w() - 1);
                            zone.b -= self.px(2).min(zone.h() - 1);
                            p.fill(zone, if active { accent } else { mix(bg, weak, 0.75) });
                        }
                    }
                    let x = r.l + self.px(77);
                    let right = r.r - self.px(34);
                    p.text(
                        Rect::new(x, r.t + self.px(4), right, r.t + self.px(27)),
                        &layout.name,
                        ink,
                        self.px(13),
                        Typeface::Body,
                        Left,
                    );
                    let count = layout.zones.len();
                    p.text(
                        Rect::new(x, r.t + self.px(25), right, r.b - self.px(3)),
                        &format!("{count} zone{}", if count == 1 { "" } else { "s" }),
                        weak,
                        self.px(11),
                        Typeface::Body,
                        Left,
                    );
                    if active {
                        p.text(
                            Rect::new(right, r.t, r.r, r.b),
                            "✓",
                            accent,
                            self.px(18),
                            Typeface::Body,
                            Center,
                        );
                    }
                    continue;
                }
            };
            p.text(
                r,
                label,
                if active { accent } else { ink },
                self.px(BUTTON_PX),
                Typeface::Body,
                Center,
            );
        }
    }
}

pub(super) fn menu(hwnd: HWND) {
    if let Some(items) = with_app(|a| {
        a.refresh_monitors();
        a.tray_items()
    }) {
        let chosen = tray::show_menu(hwnd, &items);
        if chosen != 0 {
            with_app(|a| a.tray_command(chosen));
        }
    }
}

pub(super) fn show() -> bool {
    let previous = POPUP.with(|p| p.borrow().as_ref().map(|(h, _)| *h));
    if let Some(h) = previous {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    let Some((monitors, config)) = with_app(|a| {
        a.refresh_monitors();
        (a.monitors.clone(), a.config.clone())
    }) else {
        return false;
    };
    let (x, y) = win::cursor_pos();
    let Some(index) = monitors::index_at(&monitors, x, y) else {
        return false;
    };
    if config.layouts.is_empty() {
        return false;
    }
    let work = monitors[index].work;
    let scale = monitors[index].dpi as f64 / 96.;
    let rows = ((work.h() as f64 / scale) as i32 - TOP - FOOT - 54) / ROW;
    if rows < 1 || work.w() as f64 / scale < WIDTH as f64 + 16. {
        return false;
    }
    let mut popup = Popup {
        rows: config.layouts.len().min(rows.min(7) as usize),
        monitors,
        config,
        display: index,
        scale,
        first: 0,
        hover: None,
        light: win::apps_use_light_theme(),
    };
    popup.select(index);
    let w = popup.px(WIDTH);
    let h = popup.px(popup.height());
    let margin = popup.px(6);
    let left = (x - w / 2).clamp(work.l + margin, work.r - w - margin);
    let top = (y - h).clamp(work.t + margin, work.b - h - margin);
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return false;
        };
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance.into(),
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            windows::core::w!("ChoriZones Quick Switch"),
            WS_POPUP,
            left,
            top,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return false;
        };
        POPUP.with(|p| *p.borrow_mut() = Some((hwnd, popup)));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            let _ = DestroyWindow(hwnd);
            return false;
        }
    }
    true
}

fn activate(hwnd: HWND, a: Action) {
    let Some((_, mut popup)) = POPUP.with(|p| p.borrow_mut().take()) else {
        return;
    };
    match a {
        Action::Display(i) => popup.select(i),
        Action::Page(next) => {
            let first = if next {
                popup.first + popup.rows
            } else {
                popup.first.saturating_sub(popup.rows)
            };
            if first < popup.config.layouts.len() {
                popup.first = first;
                popup.hover = Some(Action::Layout(first));
            }
        }
        _ => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            if a == Action::More {
                menu(main_hwnd());
                return;
            }
            let key = &popup.monitors[popup.display].key;
            with_app(|app| match a {
                Action::Settings => open_settings(),
                Action::Edit => app.open_editor(),
                Action::Layout(i) => app.switch_layout(key, popup.config.layouts[i].id),
                Action::Swap => app.swap_displays(key, &popup.monitors[popup.next()].key),
                _ => {}
            });
            return;
        }
    }
    POPUP.with(|p| *p.borrow_mut() = Some((hwnd, popup)));
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        POPUP.with(|p| {
            if p.borrow().as_ref().is_some_and(|(h, _)| *h == hwnd) {
                p.borrow_mut().take();
            }
        });
        Painter::release_buffer();
        return LRESULT(0);
    }
    if msg == WM_ACTIVATE && wp.0 & 0xffff == WA_INACTIVE as usize
        || msg == WM_DISPLAYCHANGE
        || msg == WM_KEYDOWN && wp.0 == VK_ESCAPE.0 as usize
    {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return LRESULT(0);
    }
    let mut handled = false;
    let mut repaint = false;
    let action = POPUP.with(|slot| {
        let mut state = slot.try_borrow_mut().ok()?;
        let (h, p) = state.as_mut()?;
        if hwnd != *h {
            return None;
        }
        handled = true;
        match msg {
            WM_PAINT => p.paint(hwnd),
            WM_MOUSEMOVE => {
                let hover = p.hit(lp);
                repaint = p.hover != hover;
                p.hover = hover;
            }
            WM_LBUTTONUP => return p.hit(lp),
            WM_MOUSEWHEEL => return Some(Action::Page(((wp.0 >> 16) as i16) < 0)),
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_RETURN | VK_SPACE => return p.hover,
                VK_LEFT => {
                    return Some(Action::Display(
                        (p.display + p.monitors.len() - 1) % p.monitors.len(),
                    ));
                }
                VK_RIGHT => return Some(Action::Display(p.next())),
                VK_PRIOR | VK_NEXT => return Some(Action::Page(wp.0 == VK_NEXT.0 as usize)),
                VK_TAB | VK_DOWN | VK_UP => {
                    let buttons = p.buttons();
                    let n = buttons.len();
                    let i = buttons
                        .iter()
                        .position(|(a, _)| Some(*a) == p.hover)
                        .unwrap_or(n - 1);
                    p.hover =
                        Some(buttons[(i + if wp.0 == VK_UP.0 as usize { n - 1 } else { 1 }) % n].0);
                    repaint = true;
                }
                _ => {}
            },
            _ => handled = false,
        }
        None
    });
    if !handled {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    if repaint {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
    if let Some(action) = action {
        activate(hwnd, action);
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Popup {
        let mut config = Config::default();
        let rect = Rect::new(0, 0, 1920, 1080);
        let monitors = (1..=3)
            .map(|id| Monitor {
                key: id.to_string(),
                name: format!("Display {id}"),
                rect,
                work: rect,
                dpi: 120,
                handle: id as isize,
                primary: id == 1,
            })
            .collect();
        for id in 1..=10 {
            config
                .layouts
                .push(Layout::starter(id, format!("Layout {id}")));
        }
        config.monitor_layouts.insert("1".into(), 1);
        config.monitor_layouts.insert("2".into(), 10);
        config.monitor_layouts.insert("3".into(), 2);
        Popup {
            monitors,
            config,
            display: 0,
            first: 0,
            rows: 4,
            scale: 1.25,
            light: false,
            hover: None,
        }
    }

    #[test]
    fn swap_only_changes_the_two_requested_assignments() {
        let mut p = fixture();
        assert!(!p.config.swap_layouts("1", "missing"));
        assert!(p.config.swap_layouts("1", "2"));
        assert_eq!(p.current(), Some(10));
        assert_eq!(p.config.monitor_layouts["2"], 1);
        assert_eq!(p.config.monitor_layouts["3"], 2);
    }

    #[test]
    fn monitor_change_reveals_selected_layout_on_last_page() {
        let mut p = fixture();
        p.select(1);
        assert_eq!(p.first, 8);
        assert!(p.hover == Some(Action::Layout(9)));
        let buttons = p.buttons();
        assert!(buttons.iter().any(|(a, _)| *a == Action::Page(false)));
        assert!(!buttons.iter().any(|(a, _)| *a == Action::Page(true)));
        assert_eq!(
            buttons
                .iter()
                .filter(|(a, _)| matches!(a, Action::Layout(_)))
                .count(),
            2
        );
    }

    #[test]
    fn footer_labels_fit_at_common_display_scales() {
        for scale in [1., 1.25, 1.5, 2.] {
            let mut p = fixture();
            p.scale = scale;
            for (action, rect) in p.buttons() {
                let label = match action {
                    Action::Swap => "Swap: 10",
                    Action::Edit => "Edit zones",
                    Action::Settings => "Settings",
                    Action::More => "More…",
                    _ => continue,
                };
                let (width, _) = crate::gdi::measure(label, p.px(BUTTON_PX), Typeface::Body);
                assert!(width + p.px(8) <= rect.w(), "{label} at {scale}x");
            }
        }
    }

    #[test]
    fn every_visible_button_has_an_unambiguous_hit_target() {
        for scale in [1., 1.25, 1.5, 2.] {
            for n in 1..=3 {
                let mut p = fixture();
                p.monitors.truncate(n);
                p.scale = scale;
                p.select(n - 1);
                let buttons = p.buttons();
                assert_eq!(buttons.iter().any(|(a, _)| *a == Action::Swap), n > 1);
                for (i, (a, r)) in buttons.iter().enumerate() {
                    let (x, y) = r.center();
                    assert!(p.hit(LPARAM(((y << 16) | x) as isize)) == Some(*a));
                    assert!(r.l >= 0 && r.t >= 0 && r.r <= p.px(WIDTH) && r.b <= p.px(p.height()));
                    for (_, other) in &buttons[..i] {
                        assert_eq!(r.intersection(other).area(), 0);
                    }
                }
            }
        }
    }
}
