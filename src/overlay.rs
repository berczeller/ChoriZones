// What ChoriZones draws over the screen while you drag or resize:
// - the zones of one monitor (a full-monitor window, repainted only when the zones change),
// - the highlight (its own small window, so gliding between zones is just a window move),
// - the edge highlight and ratio while resizing (drawn in the zones window),
// - the landing pulse and the size indicator near the cursor.
//
// All windows are layered, click-through, always on top and never take focus. Windows
// won't let a background app raise a normal window above other apps, so anything less
// than always-on-top ends up hidden behind them. Windows' Snap Layouts bar stays visible
// because ChoriZones hides the overlay over the bar's area (see in_windows_snap_strip).

use crate::gdi::{Painter, TextAlign, Typeface, ink_for, measure, mix};
use crate::geom::Rect;
use std::cell::RefCell;
use std::time::Instant;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const KEY: (u8, u8, u8) = (255, 0, 255);
const FADE_IN_MS: f32 = 110.0;
const FADE_OUT_MS: f32 = 140.0;
const GLIDE_MS: f32 = 150.0;
const PULSE_MS: f32 = 340.0;
const ANIM_TIMER: usize = 1;
const FRAME_MS: u32 = 10;

/// The edge being dragged while resizing: a bar along `span` at `pos`.
/// `vertical` means a vertical bar (left or right edge) at x = `pos`.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub pos: i32,
    pub vertical: bool,
    pub span: (i32, i32),
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayModel {
    pub monitor: Rect,
    pub dpi: u32,
    pub zones: Vec<Rect>,
    pub highlight: Vec<usize>,
    pub numbers: bool,
    pub label: Option<String>,
    pub banner: Option<String>,
    pub guides: Vec<Guide>,
    pub zone_color: (u8, u8, u8),
    pub highlight_color: (u8, u8, u8),
    pub alpha: u8,
    pub animate: bool,
}

impl OverlayModel {
    /// The parts drawn in the full-monitor window (everything but the highlight).
    fn base(&self) -> OverlayModel {
        OverlayModel {
            highlight: Vec::new(),
            label: None,
            ..self.clone()
        }
    }
}

struct Pulse {
    hwnd: Option<HWND>,
    start: Option<Instant>,
    color: (u8, u8, u8),
    dpi: u32,
    rect: Rect,
}

struct State {
    overlay: Option<HWND>,
    hl_window: Option<HWND>,
    model: Option<OverlayModel>,
    base_painted: Option<OverlayModel>,
    visible: bool,
    hiding: bool,
    alpha_from: f32,
    alpha_to: f32,
    alpha_start: Instant,
    alpha_now: f32,
    hl_from: Option<Rect>,
    hl_to: Option<Rect>,
    hl_start: Instant,
    hl_now: Option<Rect>,
    hl_shown: bool,
    indicator: Option<HWND>,
    indicator_text: String,
    indicator_dpi: u32,
    indicator_bg: crate::palette::Rgb,
    indicator_size: (i32, i32),
    indicator_visible: bool,
    pulse: Pulse,
}

impl Default for State {
    fn default() -> Self {
        Self {
            overlay: None,
            hl_window: None,
            model: None,
            base_painted: None,
            visible: false,
            hiding: false,
            alpha_from: 0.0,
            alpha_to: 0.0,
            alpha_start: Instant::now(),
            alpha_now: 0.0,
            hl_from: None,
            hl_to: None,
            hl_start: Instant::now(),
            hl_now: None,
            hl_shown: false,
            indicator: None,
            indicator_text: String::new(),
            indicator_dpi: 96,
            indicator_bg: (0, 0, 0),
            indicator_size: (0, 0),
            indicator_visible: false,
            pulse: Pulse {
                hwnd: None,
                start: None,
                color: (217, 87, 59),
                dpi: 96,
                rect: Rect::default(),
            },
        }
    }
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let l = |x: i32, y: i32| x + ((y - x) as f32 * t).round() as i32;
    Rect::new(l(a.l, b.l), l(a.t, b.t), l(a.r, b.r), l(a.b, b.b))
}

fn colorkey() -> COLORREF {
    COLORREF(KEY.0 as u32 | (KEY.1 as u32) << 8 | (KEY.2 as u32) << 16)
}

fn create(class: PCWSTR) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            // Repaint the whole window when it changes size (the highlight resizes per zone).
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class,
            windows::core::w!("ChoriZones"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()
    }
}

/// Puts a window at the top of the always-on-top band.
fn place(h: HWND, r: Rect) {
    unsafe {
        let _ = SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            r.l,
            r.t,
            r.w().max(1),
            r.h().max(1),
            SWP_NOACTIVATE,
        );
    }
}

fn target_alpha(m: &OverlayModel) -> f32 {
    (m.alpha.clamp(10, 100) as f32) * 255.0 / 100.0
}

pub fn show(model: OverlayModel) {
    let now = Instant::now();
    let monitor = model.monitor;
    let hl_target = crate::geom::union_of(&model.zones, &model.highlight);
    struct Plan {
        overlay: Option<HWND>,
        hl: Option<HWND>,
        reposition: bool,
        repaint_base: bool,
        repaint_hl: bool,
        first: bool,
        animating: bool,
        alpha: u8,
        hl_rect: Option<Rect>,
    }
    let plan = ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.overlay.is_none() {
            s.overlay = create(windows::core::w!("ChoriZones.Overlay"));
        }
        if hl_target.is_some() && s.hl_window.is_none() {
            s.hl_window = create(windows::core::w!("ChoriZones.Highlight"));
        }
        let was_visible = s.visible && !s.hiding;
        let reposition = s.model.as_ref().is_none_or(|m| m.monitor != model.monitor) || !s.visible;
        let base = model.base();
        let repaint_base = s.base_painted.as_ref() != Some(&base) || !was_visible;
        let label_changed = s.model.as_ref().is_none_or(|m| {
            m.label != model.label
                || m.highlight_color != model.highlight_color
                || m.dpi != model.dpi
        });
        let target = target_alpha(&model);
        let mut animating = false;
        if model.animate {
            if !was_visible || (s.alpha_to - target).abs() > 0.5 {
                s.alpha_from = if s.visible { s.alpha_now } else { 0.0 };
                s.alpha_to = target;
                s.alpha_start = now;
                animating = true;
            }
            if hl_target != s.hl_to || !was_visible {
                // Glide from where the highlight is now; with nothing shown it appears in place.
                let from = s.hl_now.filter(|_| was_visible && s.hl_shown).or(hl_target);
                s.hl_from = from;
                s.hl_to = hl_target;
                s.hl_now = from;
                s.hl_start = now;
                animating = true;
            }
        } else {
            s.alpha_from = target;
            s.alpha_to = target;
            s.alpha_now = target;
            s.hl_from = hl_target;
            s.hl_to = hl_target;
            s.hl_now = hl_target;
        }
        let first = !s.visible;
        if model.animate && first {
            s.alpha_now = 0.0;
        }
        let repaint_hl = label_changed || !was_visible;
        if repaint_base {
            s.base_painted = Some(base);
        }
        s.model = Some(model);
        s.visible = true;
        s.hiding = false;
        s.hl_shown = s.hl_now.is_some();
        Plan {
            overlay: s.overlay,
            hl: s.hl_window,
            reposition,
            repaint_base,
            repaint_hl,
            first,
            animating,
            alpha: s.alpha_now.round().clamp(0.0, 255.0) as u8,
            hl_rect: s.hl_now,
        }
    });
    let Some(hwnd) = plan.overlay else { return };
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, colorkey(), plan.alpha, LWA_COLORKEY | LWA_ALPHA);
        if plan.reposition {
            place(hwnd, monitor);
        }
        if plan.repaint_base {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        if plan.first {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        if let Some(h) = plan.hl {
            match plan.hl_rect {
                Some(r) => {
                    let _ = SetLayeredWindowAttributes(
                        h,
                        colorkey(),
                        plan.alpha,
                        LWA_COLORKEY | LWA_ALPHA,
                    );
                    place(h, r);
                    if plan.repaint_hl {
                        let _ = InvalidateRect(Some(h), None, false);
                    }
                    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                }
                None => {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
        if plan.animating {
            SetTimer(Some(hwnd), ANIM_TIMER, FRAME_MS, None);
        }
    }
}

/// Frees the shared drawing buffer when no overlay window is on screen, so the idle
/// process stays small.
fn release_buffer_if_idle() {
    let busy = ST.with(|s| {
        let s = s.borrow();
        s.visible || s.pulse.start.is_some()
    });
    if !busy {
        crate::gdi::Painter::release_buffer();
    }
}

fn reset_hidden(s: &mut State) {
    s.visible = false;
    s.hiding = false;
    s.model = None;
    s.base_painted = None;
    s.hl_now = None;
    s.hl_to = None;
    s.hl_from = None;
    s.hl_shown = false;
}

/// Hides the overlay, fading it out when it was shown with animations.
pub fn hide() {
    let (windows, fade) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.visible || s.hiding {
            return ((None, None), false);
        }
        let animate = s.model.as_ref().is_some_and(|m| m.animate);
        if animate {
            s.hiding = true;
            s.alpha_from = s.alpha_now;
            s.alpha_to = 0.0;
            s.alpha_start = Instant::now();
            ((s.overlay, s.hl_window), true)
        } else {
            reset_hidden(&mut s);
            ((s.overlay, s.hl_window), false)
        }
    });
    let (Some(o), hl) = windows else { return };
    unsafe {
        if fade {
            SetTimer(Some(o), ANIM_TIMER, FRAME_MS, None);
        } else {
            let _ = ShowWindow(o, SW_HIDE);
            release_buffer_if_idle();
            if let Some(h) = hl {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

/// Hides the overlay at once, without a fade (used when Windows' own snapping takes over).
pub fn hide_now() {
    let windows = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.visible {
            return (None, None);
        }
        reset_hidden(&mut s);
        (s.overlay, s.hl_window)
    });
    unsafe {
        if let Some(o) = windows.0 {
            let _ = KillTimer(Some(o), ANIM_TIMER);
            let _ = ShowWindow(o, SW_HIDE);
            release_buffer_if_idle();
        }
        if let Some(h) = windows.1 {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

/// A ring that fades out around a window that just snapped.
pub fn pulse(rect: Rect, color: (u8, u8, u8), dpi: u32) {
    let pad = (8 * dpi / 96) as i32;
    let r = Rect::new(rect.l - pad, rect.t - pad, rect.r + pad, rect.b + pad);
    let hwnd = ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.pulse.hwnd.is_none() {
            s.pulse.hwnd = create(windows::core::w!("ChoriZones.Pulse"));
        }
        s.pulse.start = Some(Instant::now());
        s.pulse.color = color;
        s.pulse.dpi = dpi;
        s.pulse.rect = r;
        s.pulse.hwnd
    });
    let Some(h) = hwnd else { return };
    unsafe {
        let _ = SetLayeredWindowAttributes(h, colorkey(), 230, LWA_COLORKEY | LWA_ALPHA);
        place(h, r);
        let _ = InvalidateRect(Some(h), None, false);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(Some(h), ANIM_TIMER, FRAME_MS, None);
    }
}

pub fn show_indicator(x: i32, y: i32, text: &str, dpi: u32, bg: crate::palette::Rgb) {
    let (hwnd, first, (w, h)) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.indicator.is_none() {
            s.indicator = create(windows::core::w!("ChoriZones.Indicator"));
            if let Some(h) = s.indicator {
                unsafe {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 235, LWA_ALPHA);
                }
            }
        }
        let changed = s.indicator_text != text || s.indicator_dpi != dpi || s.indicator_bg != bg;
        if changed {
            let px = (13 * dpi / 96) as i32;
            let (tw, th) = measure(text, px, Typeface::Body);
            let pad = (8 * dpi / 96) as i32;
            let (w, h) = (tw + pad * 2, th + pad);
            s.indicator_size = (w, h);
            text.clone_into(&mut s.indicator_text);
            s.indicator_dpi = dpi;
            s.indicator_bg = bg;
        }
        let first = !s.indicator_visible;
        s.indicator_visible = true;
        (s.indicator.map(|h| (h, changed)), first, s.indicator_size)
    });
    let Some((hwnd, changed)) = hwnd else { return };
    let off = (18 * dpi / 96) as i32;
    place(hwnd, Rect::new(x + off, y + off, x + off + w, y + off + h));
    unsafe {
        if changed || first {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        if first {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub fn hide_indicator() {
    let hwnd = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.indicator_visible {
            return None;
        }
        s.indicator_visible = false;
        s.indicator
    });
    if let Some(h) = hwnd {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

struct Frame {
    alpha: u8,
    hl: Option<HWND>,
    hl_rect: Option<Rect>,
    hl_resized: bool,
    done: bool,
    hide: bool,
}

fn step_overlay() -> Frame {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let now = Instant::now();
        let dur = if s.hiding { FADE_OUT_MS } else { FADE_IN_MS };
        let ta = now.duration_since(s.alpha_start).as_secs_f32() * 1000.0 / dur;
        s.alpha_now = s.alpha_from + (s.alpha_to - s.alpha_from) * ease_out(ta);
        let th = now.duration_since(s.hl_start).as_secs_f32() * 1000.0 / GLIDE_MS;
        let before = s.hl_now;
        s.hl_now = match (s.hl_from, s.hl_to) {
            (Some(a), Some(b)) => Some(lerp_rect(a, b, ease_out(th))),
            (_, b) => b,
        };
        let hl_resized = match (before, s.hl_now) {
            (Some(a), Some(b)) => a.w() != b.w() || a.h() != b.h(),
            _ => true,
        };
        s.hl_shown = s.hl_now.is_some();
        let done = ta >= 1.0 && th >= 1.0;
        let alpha = s.alpha_now.round().clamp(0.0, 255.0) as u8;
        let hide = done && s.hiding;
        let hl = s.hl_window;
        let hl_rect = s.hl_now;
        if hide {
            reset_hidden(&mut s);
        }
        Frame {
            alpha,
            hl,
            hl_rect,
            hl_resized,
            done,
            hide,
        }
    })
}

fn tick(hwnd: HWND) {
    let class = crate::win::class_name(hwnd);
    if class == "ChoriZones.Pulse" {
        let t = ST.with(|s| {
            s.borrow()
                .pulse
                .start
                .map(|t| t.elapsed().as_secs_f32() * 1000.0 / PULSE_MS)
        });
        unsafe {
            match t {
                Some(t) if t < 1.0 => {
                    let a = (230.0 * (1.0 - ease_out(t))).round() as u8;
                    let _ =
                        SetLayeredWindowAttributes(hwnd, colorkey(), a, LWA_COLORKEY | LWA_ALPHA);
                }
                _ => {
                    let _ = KillTimer(Some(hwnd), ANIM_TIMER);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    ST.with(|s| s.borrow_mut().pulse.start = None);
                    release_buffer_if_idle();
                }
            }
        }
        return;
    }
    let f = step_overlay();
    unsafe {
        if f.done {
            let _ = KillTimer(Some(hwnd), ANIM_TIMER);
        }
        if f.hide {
            release_buffer_if_idle();
            let _ = ShowWindow(hwnd, SW_HIDE);
            if let Some(h) = f.hl {
                let _ = ShowWindow(h, SW_HIDE);
            }
            return;
        }
        let _ = SetLayeredWindowAttributes(hwnd, colorkey(), f.alpha, LWA_COLORKEY | LWA_ALPHA);
        if let Some(h) = f.hl {
            match f.hl_rect {
                Some(r) => {
                    let _ = SetLayeredWindowAttributes(
                        h,
                        colorkey(),
                        f.alpha,
                        LWA_COLORKEY | LWA_ALPHA,
                    );
                    place(h, r);
                    if f.hl_resized {
                        let _ = InvalidateRect(Some(h), None, false);
                    }
                }
                None => {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    }
}

fn paint_overlay(hwnd: HWND) {
    let Some(m) = ST.with(|s| s.borrow().base_painted.clone()) else {
        let p = Painter::begin(hwnd, 1, 1);
        p.fill(Rect::new(0, 0, 1, 1), KEY);
        return;
    };
    let mon = m.monitor;
    let p = Painter::begin(hwnd, mon.w(), mon.h());
    p.fill(Rect::new(0, 0, mon.w(), mon.h()), KEY);
    let s = |v: i32| (v as i64 * m.dpi as i64 / 96) as i32;
    let ink = ink_for(m.zone_color);
    for (i, z) in m.zones.iter().enumerate() {
        let r = z.offset(-mon.l, -mon.t);
        p.panel(r, m.zone_color, mix(m.zone_color, ink, 0.25), s(2));
        if m.numbers {
            let px = (r.h() / 4).min(s(64)).max(s(14));
            p.text(
                r,
                &(i + 1).to_string(),
                mix(m.zone_color, ink, 0.6),
                px,
                Typeface::Body,
                TextAlign::Center,
            );
        }
    }
    let accent_ink = ink_for(m.highlight_color);
    for g in &m.guides {
        let w = s(5);
        let bar = if g.vertical {
            let x = g.pos - mon.l;
            Rect::new(x - w / 2, g.span.0 - mon.t, x - w / 2 + w, g.span.1 - mon.t)
        } else {
            let y = g.pos - mon.t;
            Rect::new(g.span.0 - mon.l, y - w / 2, g.span.1 - mon.l, y - w / 2 + w)
        };
        p.panel(bar, m.highlight_color, m.highlight_color, 1);
        if !g.label.is_empty() {
            let px = s(15);
            let (tw, th) = measure(&g.label, px, Typeface::Body);
            let (bw, bh) = (tw + s(16), th + s(8));
            let (cx, cy) = bar.center();
            // Label next to the middle of the edge.
            let label_rect = if g.vertical {
                Rect::new(cx + s(10), cy - bh / 2, cx + s(10) + bw, cy - bh / 2 + bh)
            } else {
                Rect::new(cx - bw / 2, cy + s(10), cx - bw / 2 + bw, cy + s(10) + bh)
            };
            p.panel(label_rect, m.highlight_color, m.highlight_color, 1);
            p.text(
                label_rect,
                &g.label,
                accent_ink,
                px,
                Typeface::Body,
                TextAlign::Center,
            );
        }
    }
    if let Some(b) = &m.banner {
        let (tw, th) = measure(b, s(24), Typeface::Title);
        let br = Rect::new(
            (mon.w() - tw) / 2 - s(20),
            s(40),
            (mon.w() + tw) / 2 + s(20),
            s(40) + th + s(20),
        );
        p.panel(br, m.zone_color, m.highlight_color, s(2));
        p.text(br, b, ink, s(24), Typeface::Title, TextAlign::Center);
    }
}

fn paint_highlight(hwnd: HWND) {
    let snap = ST.with(|s| {
        let s = s.borrow();
        let m = s.model.as_ref()?;
        Some((s.hl_now?, m.highlight_color, m.label.clone(), m.dpi))
    });
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let full = Rect::new(0, 0, rc.right.max(1), rc.bottom.max(1));
    let p = Painter::begin(hwnd, full.w(), full.h());
    p.fill(full, KEY);
    let Some((_, color, label, dpi)) = snap else {
        return;
    };
    let s = |v: i32| (v as i64 * dpi as i64 / 96) as i32;
    let ink = ink_for(color);
    p.panel(full, color, mix(color, ink, 0.45), s(2));
    if let Some(label) = label {
        let lr = Rect::new(0, full.b - s(48), full.r, full.b - s(12));
        p.text(lr, &label, ink, s(15), Typeface::Body, TextAlign::Center);
    }
}

fn paint_pulse(hwnd: HWND) {
    let (r, color, dpi) = ST.with(|s| {
        let s = s.borrow();
        (s.pulse.rect, s.pulse.color, s.pulse.dpi)
    });
    let w = r.w().max(1);
    let h = r.h().max(1);
    let p = Painter::begin(hwnd, w, h);
    p.fill(Rect::new(0, 0, w, h), KEY);
    let s = |v: i32| (v as i64 * dpi as i64 / 96) as i32;
    p.ring(Rect::new(s(3), s(3), w - s(3), h - s(3)), color, s(3));
}

fn paint_indicator(hwnd: HWND) {
    let (text, dpi, bg) = ST.with(|s| {
        let s = s.borrow();
        (s.indicator_text.clone(), s.indicator_dpi, s.indicator_bg)
    });
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let r = Rect::new(0, 0, rc.right, rc.bottom);
    let p = Painter::begin(hwnd, r.w(), r.h());
    p.fill(r, bg);
    p.text(
        r,
        &text,
        ink_for(bg),
        (13 * dpi / 96) as i32,
        Typeface::Body,
        TextAlign::Center,
    );
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            match crate::win::class_name(hwnd).as_str() {
                "ChoriZones.Indicator" => paint_indicator(hwnd),
                "ChoriZones.Pulse" => paint_pulse(hwnd),
                "ChoriZones.Highlight" => paint_highlight(hwnd),
                _ => paint_overlay(hwnd),
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == ANIM_TIMER => {
            tick(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(-1), // HTTRANSPARENT
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
