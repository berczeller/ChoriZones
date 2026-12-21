// Freeform zone editor: one full-screen window per monitor where zones are dragged,
// resized in ratio steps, split, merged and deleted.

use crate::config::{Layout, Settings, Zone};
use crate::gdi::{Painter, TextAlign, Typeface, measure, mix};
use crate::geom::{self, Rect, StepInput};
use crate::monitors::Monitor;
use crate::win::{self, wide};
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub struct EditResult {
    pub monitor_key: String,
    pub layout_id: Option<u32>,
    pub name: String,
    pub zones: Vec<Zone>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    L,
    R,
    T,
    B,
}

impl Side {
    fn horizontal(self) -> bool {
        matches!(self, Side::L | Side::R)
    }
    fn is_max(self) -> bool {
        matches!(self, Side::R | Side::B)
    }
    fn opposite(self) -> Side {
        match self {
            Side::L => Side::R,
            Side::R => Side::L,
            Side::T => Side::B,
            Side::B => Side::T,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    None,
    Edge(usize, Side),
    Zone(usize),
}

enum DragKind {
    Edge {
        members: Vec<(usize, Side)>,
        primary: (usize, Side),
    },
    Move {
        idx: usize,
        orig: Rect,
    },
}

struct Drag {
    kind: DragKind,
    start: (i32, i32),
    snapshot: Vec<Zone>,
    moved: bool,
    /// Step guide lines for an edge drag: position (client px), label, chosen one.
    guides: Vec<(i32, String, bool)>,
}

struct MonEd {
    hwnd: HWND,
    mon: Monitor,
    layout_id: Option<u32>,
    name: String,
    zones: Vec<Zone>,
    undo: Vec<Vec<Zone>>,
    hover: Hit,
    drag: Option<Drag>,
}

impl MonEd {
    /// Work area in client coordinates.
    fn work(&self) -> Rect {
        self.mon.work.offset(-self.mon.rect.l, -self.mon.rect.t)
    }
    fn raw(&self, i: usize) -> Rect {
        geom::zone_to_px_raw(&self.zones[i], self.work())
    }
    fn raws(&self) -> Vec<Rect> {
        (0..self.zones.len()).map(|i| self.raw(i)).collect()
    }
    fn s(&self, v: i32) -> i32 {
        self.mon.scale(v)
    }
    fn push_undo(&mut self, snapshot: Vec<Zone>) {
        self.undo.push(snapshot);
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
    }
}

struct Editor {
    mons: Vec<MonEd>,
    settings: Settings,
    ratio_names: Vec<(String, f64)>,
    fractions: Vec<f64>,
}

thread_local! {
    static ED: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

const CLASS: PCWSTR = windows::core::w!("ChoriZones.Editor");

pub fn is_open() -> bool {
    ED.with(|e| e.try_borrow().map(|e| e.is_some()).unwrap_or(true))
}

/// Opens the editor on every monitor. `layouts` gives each monitor its current layout.
pub fn open(settings: &Settings, monitors: &[Monitor], layouts: &[(Monitor, Layout)]) {
    if is_open() {
        return;
    }
    let _ = monitors;
    let hinst = unsafe { GetModuleHandleW(None) }.ok();
    let Some(hinst) = hinst else { return };
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
    let mut mons = Vec::new();
    for (mon, layout) in layouts {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                windows::core::w!("ChoriZones zone editor"),
                WS_POPUP,
                mon.rect.l,
                mon.rect.t,
                mon.rect.w(),
                mon.rect.h(),
                None,
                None,
                Some(hinst.into()),
                None,
            )
        };
        let Ok(hwnd) = hwnd else { continue };
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, Default::default(), 232, LWA_ALPHA);
        }
        mons.push(MonEd {
            hwnd,
            mon: mon.clone(),
            layout_id: Some(layout.id),
            name: layout.name.clone(),
            zones: layout.zones.clone(),
            undo: Vec::new(),
            hover: Hit::None,
            drag: None,
        });
    }
    let hwnds: Vec<HWND> = mons.iter().map(|m| m.hwnd).collect();
    let (cx, cy) = win::cursor_pos();
    let focus = mons
        .iter()
        .find(|m| m.mon.rect.contains(cx, cy))
        .or(mons.first())
        .map(|m| m.hwnd);
    ED.with(|e| {
        *e.borrow_mut() = Some(Editor {
            mons,
            ratio_names: settings.ratio_values(),
            fractions: settings.fraction_values(),
            settings: settings.clone(),
        })
    });
    for h in hwnds {
        unsafe {
            let _ = ShowWindow(h, SW_SHOW);
        }
    }
    if let Some(h) = focus {
        unsafe {
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
    }
}

fn close(save: bool) {
    let taken = ED.with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.take()));
    let Some(ed) = taken else { return };
    let results: Vec<EditResult> = ed
        .mons
        .iter()
        .map(|m| EditResult {
            monitor_key: m.mon.key.clone(),
            layout_id: m.layout_id,
            name: m.name.clone(),
            zones: m.zones.clone(),
        })
        .collect();
    for m in &ed.mons {
        unsafe {
            let _ = DestroyWindow(m.hwnd);
        }
    }
    crate::app::editor_closed(if save { Some(results) } else { None });
}

fn with_ed<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    ED.with(|e| match e.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn invalidate(h: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn lparam_xy(lp: LPARAM) -> (i32, i32) {
    (
        (lp.0 & 0xffff) as i16 as i32,
        ((lp.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn hit_test(m: &MonEd, x: i32, y: i32) -> Hit {
    let tol = m.s(7) + m.s(4);
    let raws = m.raws();
    let mut best: Option<(i32, Hit)> = None;
    for (i, r) in raws.iter().enumerate().rev() {
        if x < r.l - tol || x > r.r + tol || y < r.t - tol || y > r.b + tol {
            continue;
        }
        let in_y = y >= r.t - tol && y <= r.b + tol;
        let in_x = x >= r.l - tol && x <= r.r + tol;
        for (side, d, ok) in [
            (Side::L, (x - r.l).abs(), in_y),
            (Side::R, (x - r.r).abs(), in_y),
            (Side::T, (y - r.t).abs(), in_x),
            (Side::B, (y - r.b).abs(), in_x),
        ] {
            if ok && d <= tol && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, Hit::Edge(i, side)));
            }
        }
    }
    if let Some((_, h)) = best {
        return h;
    }
    raws.iter()
        .enumerate()
        .filter(|(_, r)| r.contains(x, y))
        .min_by_key(|(_, r)| r.area())
        .map(|(i, _)| Hit::Zone(i))
        .unwrap_or(Hit::None)
}

fn coord(r: &Rect, s: Side) -> i32 {
    match s {
        Side::L => r.l,
        Side::R => r.r,
        Side::T => r.t,
        Side::B => r.b,
    }
}

/// Every zone edge lying on the same line as the grabbed edge and touching it,
/// directly or through other edges, so a shared split line moves as one.
fn edge_chain(raws: &[Rect], start: (usize, Side)) -> Vec<(usize, Side)> {
    let horizontal = start.1.horizontal();
    let e = coord(&raws[start.0], start.1);
    let span_of = |r: &Rect| if horizontal { (r.t, r.b) } else { (r.l, r.r) };
    let mut span = span_of(&raws[start.0]);
    let mut members = vec![start];
    let sides = if horizontal {
        [Side::L, Side::R]
    } else {
        [Side::T, Side::B]
    };
    loop {
        let mut changed = false;
        for (j, r) in raws.iter().enumerate() {
            for s in sides {
                if members.contains(&(j, s)) || (coord(r, s) - e).abs() > 2 {
                    continue;
                }
                let (a, b) = span_of(r);
                if b >= span.0 - 2 && a <= span.1 + 2 {
                    members.push((j, s));
                    span = (span.0.min(a), span.1.max(b));
                    changed = true;
                }
            }
        }
        if !changed {
            return members;
        }
    }
}

fn set_side(z: &mut Zone, side: Side, v: f64) {
    match side {
        Side::L => {
            let r = z.right();
            z.x = v;
            z.w = r - v;
        }
        Side::R => z.w = v - z.x,
        Side::T => {
            let b = z.bottom();
            z.y = v;
            z.h = b - v;
        }
        Side::B => z.h = v - z.y,
    }
}

fn update_drag(ed: &mut Editor, mi: usize, x: i32, y: i32) {
    let free = win::mod_down(ed.settings.free_resize_key);
    let fractions = ed.fractions.clone();
    let ratios = ed.ratio_names.clone();
    let m = &mut ed.mons[mi];
    let Some(drag) = &mut m.drag else { return };
    if !drag.moved && (x - drag.start.0).abs() < 3 && (y - drag.start.1).abs() < 3 {
        return;
    }
    drag.moved = true;
    let work = m.mon.work.offset(-m.mon.rect.l, -m.mon.rect.t);
    let min = m.mon.scale(40);
    let snap_t = m.mon.scale(8);
    let raws: Vec<Rect> = drag
        .snapshot
        .iter()
        .map(|z| geom::zone_to_px_raw(z, work))
        .collect();
    let mut zones = drag.snapshot.clone();
    match &drag.kind {
        DragKind::Edge { members, primary } => {
            let horizontal = primary.1.horizontal();
            let v0 = if horizontal { x } else { y };
            let others: Vec<i32> = raws
                .iter()
                .enumerate()
                .flat_map(|(j, r)| {
                    let sides = if horizontal {
                        [Side::L, Side::R]
                    } else {
                        [Side::T, Side::B]
                    };
                    sides
                        .into_iter()
                        .filter(move |s| !members.contains(&(j, *s)))
                        .map(move |s| coord(r, s))
                })
                .collect();
            let pr = raws[primary.0];
            let v = if free {
                let mut c = others.clone();
                c.extend(if horizontal {
                    [work.l, work.r]
                } else {
                    [work.t, work.b]
                });
                geom::magnet(&c, v0, snap_t)
            } else {
                let cands = geom::step_candidates_labeled(&StepInput {
                    horizontal,
                    work,
                    opposite: coord(&pr, primary.1.opposite()),
                    cross: if horizontal { pr.h() } else { pr.w() },
                    moving_is_max: primary.1.is_max(),
                    fractions: &fractions,
                    ratios: &ratios,
                    other_edges: &others,
                    min_size: min,
                    gap: 0,
                });
                let chosen = cands
                    .iter()
                    .map(|c| c.0)
                    .min_by_key(|c| (c - v0).abs())
                    .unwrap_or(v0);
                // Show the named steps around the edge so you can see what it will hit.
                let reach = m.mon.scale(500);
                drag.guides = cands
                    .into_iter()
                    .filter(|(p, l)| !l.is_empty() && ((p - v0).abs() <= reach || *p == chosen))
                    .map(|(p, l)| (p, l, p == chosen))
                    .collect();
                chosen
            };
            let (mut lo, mut hi) = if horizontal {
                (work.l, work.r)
            } else {
                (work.t, work.b)
            };
            for &(j, s) in members {
                let opp = coord(&raws[j], s.opposite());
                if s.is_max() {
                    lo = lo.max(opp + min);
                } else {
                    hi = hi.min(opp - min);
                }
            }
            if lo > hi {
                return;
            }
            let v = v.clamp(lo, hi);
            let nv = if horizontal {
                (v - work.l) as f64 / work.w().max(1) as f64
            } else {
                (v - work.t) as f64 / work.h().max(1) as f64
            };
            for &(j, s) in members {
                set_side(&mut zones[j], s, nv);
            }
        }
        DragKind::Move { idx, orig } => {
            let mut r = orig.offset(x - drag.start.0, y - drag.start.1);
            let others: Vec<&Rect> = raws
                .iter()
                .enumerate()
                .filter(|(j, _)| j != idx)
                .map(|(_, r)| r)
                .collect();
            for horizontal in [true, false] {
                let (lo, hi) = if horizontal {
                    (work.l, work.r)
                } else {
                    (work.t, work.b)
                };
                let len = (hi - lo) as f64;
                let mut c = vec![lo, hi];
                for o in &others {
                    c.extend(if horizontal { [o.l, o.r] } else { [o.t, o.b] });
                }
                if !free {
                    c.extend(fractions.iter().map(|f| lo + (f * len).round() as i32));
                }
                let (a, b) = if horizontal { (r.l, r.r) } else { (r.t, r.b) };
                let (na, nb) = if free {
                    (geom::magnet(&c, a, snap_t), geom::magnet(&c, b, snap_t))
                } else {
                    (geom::nearest(&c, a), geom::nearest(&c, b))
                };
                let d = if (na - a).abs() <= (nb - b).abs() {
                    na - a
                } else {
                    nb - b
                };
                let d = if free && na == a && nb == b { 0 } else { d };
                r = if horizontal {
                    r.offset(d, 0)
                } else {
                    r.offset(0, d)
                };
                // Keep the zone on screen.
                let shift = if a + d < lo {
                    lo - (a + d)
                } else if b + d > hi {
                    hi - (b + d)
                } else {
                    0
                };
                r = if horizontal {
                    r.offset(shift, 0)
                } else {
                    r.offset(0, shift)
                };
            }
            zones[*idx] = geom::px_to_zone(r, work);
        }
    }
    m.zones = zones;
}

fn split(ed: &mut Editor, mi: usize, i: usize, x: i32, y: i32, horizontal_cut: bool) {
    let free = win::mod_down(ed.settings.free_resize_key);
    let m = &mut ed.mons[mi];
    let r = m.raw(i);
    let min = m.s(40);
    let (lo, hi, v) = if horizontal_cut {
        (r.t, r.b, y)
    } else {
        (r.l, r.r, x)
    };
    if hi - lo < min * 2 {
        return;
    }
    let v = if free {
        v
    } else {
        let c: Vec<i32> = [0.5, 1.0 / 3.0, 2.0 / 3.0, 0.25, 0.75]
            .iter()
            .map(|f| lo + ((hi - lo) as f64 * f).round() as i32)
            .collect();
        geom::nearest(&c, v)
    };
    let v = v.clamp(lo + min, hi - min);
    let work = m.work();
    let snapshot = m.zones.clone();
    m.push_undo(snapshot);
    let (a, b) = if horizontal_cut {
        (Rect::new(r.l, r.t, r.r, v), Rect::new(r.l, v, r.r, r.b))
    } else {
        (Rect::new(r.l, r.t, v, r.b), Rect::new(v, r.t, r.r, r.b))
    };
    m.zones[i] = geom::px_to_zone(a, work);
    m.zones.insert(i + 1, geom::px_to_zone(b, work));
}

const EPS: f64 = 0.004;

fn merge_target(zones: &[Zone], i: usize, side: Side) -> Option<usize> {
    let z = zones[i];
    let close = |a: f64, b: f64| (a - b).abs() < EPS;
    zones.iter().enumerate().position(|(j, o)| {
        j != i
            && match side {
                Side::R => close(o.x, z.right()) && close(o.y, z.y) && close(o.h, z.h),
                Side::L => close(o.right(), z.x) && close(o.y, z.y) && close(o.h, z.h),
                Side::B => close(o.y, z.bottom()) && close(o.x, z.x) && close(o.w, z.w),
                Side::T => close(o.bottom(), z.y) && close(o.x, z.x) && close(o.w, z.w),
            }
    })
}

fn merge(m: &mut MonEd, i: usize, j: usize) {
    let snapshot = m.zones.clone();
    m.push_undo(snapshot);
    let a = m.zones[i];
    let b = m.zones[j];
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    m.zones[i] = Zone::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    );
    m.zones.remove(j);
}

fn delete_zone(m: &mut MonEd, i: usize) {
    let snapshot = m.zones.clone();
    m.push_undo(snapshot);
    m.zones.remove(i);
    m.hover = Hit::None;
}

fn add_zone(m: &mut MonEd, x: i32, y: i32) {
    let work = m.work();
    let (w, h) = (work.w() / 3, work.h() / 2);
    let l = (x - w / 2).clamp(work.l, work.r - w);
    let t = (y - h / 2).clamp(work.t, work.b - h);
    let snapshot = m.zones.clone();
    m.push_undo(snapshot);
    m.zones
        .push(geom::px_to_zone(Rect::new(l, t, l + w, t + h), work));
}

fn new_layout(m: &mut MonEd) {
    m.layout_id = None;
    m.name = format!("{} copy", m.name);
}

fn reset_starter(m: &mut MonEd) {
    let snapshot = m.zones.clone();
    m.push_undo(snapshot);
    m.zones = Layout::starter(0, String::new()).zones;
}

fn undo(m: &mut MonEd) {
    if let Some(z) = m.undo.pop() {
        m.zones = z;
        m.hover = Hit::None;
    }
}

fn mon_index(ed: &Editor, hwnd: HWND) -> Option<usize> {
    ed.mons.iter().position(|m| m.hwnd == hwnd)
}

/// Monitor under the cursor, for keys that act on "this screen".
fn cursor_mon(ed: &Editor) -> Option<(usize, i32, i32)> {
    let (x, y) = win::cursor_pos();
    let i = ed.mons.iter().position(|m| m.mon.rect.contains(x, y))?;
    let m = &ed.mons[i];
    let mut p = POINT { x, y };
    unsafe {
        let _ = ScreenToClient(m.hwnd, &mut p);
    }
    Some((i, p.x, p.y))
}

mod cmd {
    pub const SPLIT_V: usize = 1;
    pub const SPLIT_H: usize = 2;
    pub const MERGE_L: usize = 3;
    pub const MERGE_R: usize = 4;
    pub const MERGE_T: usize = 5;
    pub const MERGE_B: usize = 6;
    pub const DELETE: usize = 7;
    pub const ADD: usize = 8;
    pub const UNDO: usize = 9;
    pub const NEW_LAYOUT: usize = 10;
    pub const RESET: usize = 11;
    pub const SAVE: usize = 12;
    pub const CANCEL: usize = 13;
}

fn context_menu(hwnd: HWND, x: i32, y: i32) {
    let state = with_ed(|ed| {
        let mi = mon_index(ed, hwnd)?;
        let m = &ed.mons[mi];
        let zone = match hit_test(m, x, y) {
            Hit::Zone(i) => Some(i),
            Hit::Edge(i, _) => Some(i),
            Hit::None => None,
        };
        let merges = zone.map(|i| {
            [Side::L, Side::R, Side::T, Side::B].map(|s| merge_target(&m.zones, i, s).is_some())
        });
        Some((mi, zone, merges, !m.undo.is_empty()))
    })
    .flatten();
    let Some((mi, zone, merges, can_undo)) = state else {
        return;
    };
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str, enabled: bool| {
            let t = wide(text);
            let flags = if enabled {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let _ = AppendMenuW(menu, flags, id, PCWSTR(t.as_ptr()));
        };
        let sep = || {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        };
        let z = zone.is_some();
        let mg = merges.unwrap_or([false; 4]);
        add(cmd::SPLIT_V, "Split vertically\tDouble-click", z);
        add(cmd::SPLIT_H, "Split horizontally\tShift+double-click", z);
        add(cmd::MERGE_L, "Merge with left zone", mg[0]);
        add(cmd::MERGE_R, "Merge with right zone", mg[1]);
        add(cmd::MERGE_T, "Merge with zone above", mg[2]);
        add(cmd::MERGE_B, "Merge with zone below", mg[3]);
        add(cmd::DELETE, "Delete zone\tDel", z);
        add(cmd::ADD, "Add zone here", true);
        sep();
        add(cmd::UNDO, "Undo\tCtrl+Z", can_undo);
        add(cmd::NEW_LAYOUT, "Save as a new layout\tN", true);
        add(cmd::RESET, "Reset to starter layout\tR", true);
        sep();
        add(cmd::SAVE, "Save and close\tEnter", true);
        add(cmd::CANCEL, "Cancel\tEsc", true);
        let mut p = POINT { x, y };
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut p);
        let r = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        r.0 as usize
    };
    match chosen {
        0 => {}
        cmd::SAVE => close(true),
        cmd::CANCEL => close(false),
        c => {
            with_ed(|ed| {
                let rect_mid = zone.map(|i| ed.mons[mi].raw(i).center());
                match (c, zone) {
                    (cmd::SPLIT_V, Some(i)) => {
                        let (cx, cy) = rect_mid.unwrap();
                        split(ed, mi, i, cx, cy, false);
                    }
                    (cmd::SPLIT_H, Some(i)) => {
                        let (cx, cy) = rect_mid.unwrap();
                        split(ed, mi, i, cx, cy, true);
                    }
                    (cmd::MERGE_L | cmd::MERGE_R | cmd::MERGE_T | cmd::MERGE_B, Some(i)) => {
                        let side = match c {
                            cmd::MERGE_L => Side::L,
                            cmd::MERGE_R => Side::R,
                            cmd::MERGE_T => Side::T,
                            _ => Side::B,
                        };
                        if let Some(j) = merge_target(&ed.mons[mi].zones, i, side) {
                            merge(&mut ed.mons[mi], i, j);
                        }
                    }
                    (cmd::DELETE, Some(i)) => delete_zone(&mut ed.mons[mi], i),
                    (cmd::ADD, _) => add_zone(&mut ed.mons[mi], x, y),
                    (cmd::UNDO, _) => undo(&mut ed.mons[mi]),
                    (cmd::NEW_LAYOUT, _) => new_layout(&mut ed.mons[mi]),
                    (cmd::RESET, _) => reset_starter(&mut ed.mons[mi]),
                    _ => {}
                }
            });
            invalidate(hwnd);
        }
    }
}

fn paint(hwnd: HWND) {
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let full = Rect::new(0, 0, rc.right, rc.bottom);
    let snapshot = ED.with(|e| {
        let e = e.try_borrow().ok()?;
        let ed = e.as_ref()?;
        let mi = mon_index(ed, hwnd)?;
        let m = &ed.mons[mi];
        let dragged_edges: Vec<(usize, Side)> = match &m.drag {
            Some(Drag {
                kind: DragKind::Edge { members, .. },
                ..
            }) => members.clone(),
            _ => Vec::new(),
        };
        let guides: Vec<(i32, String, bool, bool)> = match &m.drag {
            Some(Drag {
                kind: DragKind::Edge { primary, .. },
                guides,
                ..
            }) if !win::mod_down(ed.settings.free_resize_key) => guides
                .iter()
                .map(|(p, l, a)| (*p, l.clone(), *a, primary.1.horizontal()))
                .collect(),
            _ => Vec::new(),
        };
        Some((
            m.zones.clone(),
            m.work(),
            m.mon.dpi,
            m.hover,
            dragged_edges,
            m.name.clone(),
            m.layout_id.is_none(),
            ed.settings.clone(),
            ed.ratio_names.clone(),
            guides,
        ))
    });
    let p = Painter::begin(hwnd, full.w(), full.h());
    let bg = (14, 16, 20);
    p.fill(full, bg);
    let Some((zones, work, dpi, hover, dragged, name, is_new, settings, ratio_names, guides)) =
        snapshot
    else {
        return;
    };
    let s = |v: i32| (v as i64 * dpi as i64 / 96) as i32;
    let white = (255, 255, 255);
    let (zone_c, accent) = win::theme_colors(&settings);
    let spacing = s(settings.spacing.max(0));
    for (i, z) in zones.iter().enumerate() {
        let r = geom::zone_to_px(z, work, spacing);
        let hovered =
            matches!(hover, Hit::Zone(h) if h == i) || matches!(hover, Hit::Edge(h, _) if h == i);
        let fill = if hovered {
            mix(zone_c, white, 0.12)
        } else {
            mix(zone_c, white, 0.04)
        };
        let border = if hovered {
            accent
        } else {
            mix(zone_c, white, 0.3)
        };
        p.panel(r, fill, border, s(2));
        let num_px = (r.h() / 5).clamp(s(14), s(56));
        let label_px = s(14);
        let (cx, cy) = r.center();
        p.text(
            Rect::new(r.l, cy - num_px, r.r, cy + num_px / 3),
            &(i + 1).to_string(),
            mix(fill, white, 0.8),
            num_px,
            Typeface::Body,
            TextAlign::Center,
        );
        if settings.show_aspect_indicator {
            p.text(
                Rect::new(
                    r.l + s(6),
                    cy + num_px / 3,
                    r.r - s(6),
                    cy + num_px / 3 + label_px * 2,
                ),
                &geom::aspect_label(r.w(), r.h(), &ratio_names),
                mix(fill, white, 0.65),
                label_px,
                Typeface::Body,
                TextAlign::Center,
            );
        }
        let _ = cx;
    }
    // While an edge is dragged in steps, a label on that edge names the ratio the zone
    // will have (no lines across the screen).
    if !guides.is_empty()
        && let Some(&(i, sd)) = dragged.first()
        && i < zones.len()
    {
        let raw = geom::zone_to_px_raw(&zones[i], work);
        let sized = geom::zone_to_px(&zones[i], work, spacing);
        let label = geom::aspect_label(sized.w(), sized.h(), &ratio_names);
        let label = label.split(" · ").next().unwrap_or_default().to_string();
        let px = s(15);
        let (tw, th) = measure(&label, px, Typeface::Body);
        let (bw, bh) = (tw + s(16), th + s(8));
        let (cx, cy) = raw.center();
        let label_rect = match sd {
            Side::L => Rect::new(
                raw.l + s(10),
                cy - bh / 2,
                raw.l + s(10) + bw,
                cy - bh / 2 + bh,
            ),
            Side::R => Rect::new(
                raw.r - s(10) - bw,
                cy - bh / 2,
                raw.r - s(10),
                cy - bh / 2 + bh,
            ),
            Side::T => Rect::new(
                cx - bw / 2,
                raw.t + s(10),
                cx - bw / 2 + bw,
                raw.t + s(10) + bh,
            ),
            Side::B => Rect::new(
                cx - bw / 2,
                raw.b - s(10) - bh,
                cx - bw / 2 + bw,
                raw.b - s(10),
            ),
        };
        p.panel(label_rect, accent, accent, 1);
        p.text(
            label_rect,
            &label,
            crate::gdi::ink_for(accent),
            px,
            Typeface::Body,
            TextAlign::Center,
        );
    }
    // Highlight edges being dragged (or the hovered edge) with a thick accent line.
    let mut lines: Vec<(usize, Side)> = dragged;
    if lines.is_empty()
        && let Hit::Edge(i, sd) = hover
    {
        lines.push((i, sd));
    }
    for (i, sd) in lines {
        if i >= zones.len() {
            continue;
        }
        let r = geom::zone_to_px_raw(&zones[i], work);
        let w = s(3);
        let lr = match sd {
            Side::L => Rect::new(r.l - w, r.t, r.l + w, r.b),
            Side::R => Rect::new(r.r - w, r.t, r.r + w, r.b),
            Side::T => Rect::new(r.l, r.t - w, r.r, r.t + w),
            Side::B => Rect::new(r.l, r.b - w, r.r, r.b + w),
        };
        p.fill(lr, accent);
    }
    // Help bar.
    let title = if is_new {
        format!("{name} (new layout)")
    } else {
        name
    };
    let lines = [
        format!(
            "{title}  ·  Drag an edge to resize in ratio steps (hold {} for free)  ·  Ctrl+drag: this zone only  ·  Drag inside to move",
            settings.free_resize_key.label()
        ),
        "Double-click: split (Shift: horizontal)  ·  Right-click: more  ·  Del: delete  ·  Ctrl+Z: undo  ·  N: new layout  ·  Enter: save  ·  Esc: cancel".to_string(),
    ];
    let px = s(13);
    let widths: Vec<i32> = lines
        .iter()
        .map(|l| measure(l, px, Typeface::Body).0)
        .collect();
    let lh = measure("Ag", px, Typeface::Body).1;
    let bw = (widths.iter().copied().max().unwrap_or(0) + s(32)).min(work.w() - s(24));
    let bx = work.l + (work.w() - bw) / 2;
    let by = work.t + s(14);
    let bar = Rect::new(bx, by, bx + bw, by + lh * 2 + s(20));
    p.panel(bar, (24, 26, 30), accent, s(1));
    for (k, l) in lines.iter().enumerate() {
        let t = by + s(10) + lh * k as i32;
        p.text(
            Rect::new(bx + s(12), t, bx + bw - s(12), t + lh),
            l,
            white,
            px,
            Typeface::Body,
            TextAlign::Center,
        );
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let (x, y) = win::cursor_pos();
            let hit = with_ed(|ed| {
                let mi = mon_index(ed, hwnd)?;
                let m = &ed.mons[mi];
                if let Some(d) = &m.drag {
                    return Some(match &d.kind {
                        DragKind::Edge { primary, .. } => Hit::Edge(primary.0, primary.1),
                        DragKind::Move { idx, .. } => Hit::Zone(*idx),
                    });
                }
                let mut p = POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut p);
                }
                Some(hit_test(m, p.x, p.y))
            })
            .flatten()
            .unwrap_or(Hit::None);
            let cur = match hit {
                Hit::Edge(_, s) if s.horizontal() => IDC_SIZEWE,
                Hit::Edge(_, _) => IDC_SIZENS,
                Hit::Zone(_) => IDC_SIZEALL,
                Hit::None => IDC_ARROW,
            };
            unsafe {
                SetCursor(LoadCursorW(None, cur).ok());
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lp);
            let changed = with_ed(|ed| {
                let mi = mon_index(ed, hwnd)?;
                if ed.mons[mi].drag.is_some() {
                    update_drag(ed, mi, x, y);
                    return Some(true);
                }
                let h = hit_test(&ed.mons[mi], x, y);
                let changed = h != ed.mons[mi].hover;
                ed.mons[mi].hover = h;
                Some(changed)
            })
            .flatten()
            .unwrap_or(false);
            if changed {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lp);
            let ctrl = win::key_down(0x11);
            let started = with_ed(|ed| {
                let mi = mon_index(ed, hwnd)?;
                let m = &mut ed.mons[mi];
                let raws = m.raws();
                let kind = match hit_test(m, x, y) {
                    Hit::Edge(i, s) => {
                        let members = if ctrl {
                            vec![(i, s)]
                        } else {
                            edge_chain(&raws, (i, s))
                        };
                        DragKind::Edge {
                            members,
                            primary: (i, s),
                        }
                    }
                    Hit::Zone(i) => DragKind::Move {
                        idx: i,
                        orig: raws[i],
                    },
                    Hit::None => return Some(false),
                };
                m.drag = Some(Drag {
                    kind,
                    start: (x, y),
                    snapshot: m.zones.clone(),
                    moved: false,
                    guides: Vec::new(),
                });
                Some(true)
            })
            .flatten()
            .unwrap_or(false);
            if started {
                unsafe {
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            with_ed(|ed| {
                let Some(mi) = mon_index(ed, hwnd) else {
                    return;
                };
                let m = &mut ed.mons[mi];
                if let Some(d) = m.drag.take()
                    && d.moved
                {
                    m.push_undo(d.snapshot);
                }
            });
            if msg == WM_LBUTTONUP {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = lparam_xy(lp);
            let shift = win::key_down(0x10);
            with_ed(|ed| {
                let Some(mi) = mon_index(ed, hwnd) else {
                    return;
                };
                if let Hit::Zone(i) | Hit::Edge(i, _) = hit_test(&ed.mons[mi], x, y) {
                    split(ed, mi, i, x, y, shift);
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = lparam_xy(lp);
            context_menu(hwnd, x, y);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u32;
            match vk {
                0x0D => close(true),
                0x1B => close(false),
                _ => {
                    let ctrl = win::key_down(0x11);
                    let target = with_ed(|ed| {
                        let (mi, x, y) = cursor_mon(ed)?;
                        let m = &mut ed.mons[mi];
                        match (vk, ctrl) {
                            (0x2E, _) => {
                                if let Hit::Zone(i) | Hit::Edge(i, _) = hit_test(m, x, y) {
                                    delete_zone(m, i);
                                }
                            }
                            (0x5A, true) => undo(m),
                            (0x4E, false) => new_layout(m),
                            (0x52, false) => reset_starter(m),
                            _ => return None,
                        }
                        Some(m.hwnd)
                    })
                    .flatten();
                    if let Some(h) = target {
                        invalidate(h);
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close(false);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_follows_a_shared_split_line() {
        // Two columns, the right one split into two rows; the column line spans all three.
        let raws = [
            Rect::new(0, 0, 600, 800),
            Rect::new(600, 0, 1200, 400),
            Rect::new(600, 400, 1200, 800),
        ];
        let mut c = edge_chain(&raws, (0, Side::R));
        c.sort_by_key(|&(i, s)| (i, s as u8));
        assert_eq!(c, vec![(0, Side::R), (1, Side::L), (2, Side::L)]);
        // The row line only touches the right column.
        let c = edge_chain(&raws, (1, Side::B));
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn merge_needs_a_full_shared_edge() {
        let z = vec![
            Zone::new(0.0, 0.0, 0.5, 1.0),
            Zone::new(0.5, 0.0, 0.5, 0.5),
            Zone::new(0.5, 0.5, 0.5, 0.5),
        ];
        assert_eq!(merge_target(&z, 1, Side::B), Some(2));
        assert_eq!(merge_target(&z, 0, Side::R), None);
    }
}
