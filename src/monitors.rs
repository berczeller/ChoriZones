use crate::geom::Rect;
use crate::win::to_rect;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL, MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    pub rect: Rect,
    pub work: Rect,
    pub dpi: u32,
    /// Stable-ish id: device name plus resolution, like "DISPLAY1_2560x1440".
    pub key: String,
    /// Label for menus, like "Display 1 (2560×1440)".
    pub name: String,
    pub primary: bool,
}

impl Monitor {
    pub fn zone_rects(
        &self,
        layout: &crate::config::Layout,
        settings: &crate::config::Settings,
    ) -> Vec<Rect> {
        let spacing = self.spacing_px(settings);
        layout
            .zones
            .iter()
            .map(|z| {
                Self::clip_to_outer_edges(self, crate::geom::zone_to_px(z, self.work, spacing))
            })
            .collect()
    }
    /// Spacing in pixels on a monitor. With square corners on and no positive spacing,
    /// windows reach under their neighbours and past the screen edge by the width of
    /// the border Windows removed: it stays as a see-through band (1 px at 100%,
    /// 2 px at 125% to 200%), which would show the desktop between windows.
    pub fn spacing_px(&self, settings: &crate::config::Settings) -> i32 {
        let s = self.scale(settings.spacing);
        let border = (self.dpi as i32 + 95) / 96;
        if settings.seamless_wanted() && s <= 0 {
            s - 2 * border
        } else {
            s
        }
    }

    /// Keeps zones that reach past the screen edge (the square-corner overlap) from
    /// spilling onto a neighbouring monitor.
    pub fn clip_to_outer_edges(m: &Monitor, mut r: Rect) -> Rect {
        let (cx, cy) = r.center();
        if r.l < m.rect.l && point_on_any(m.rect.l - 1, cy) {
            r.l = m.rect.l;
        }
        if r.r > m.rect.r && point_on_any(m.rect.r, cy) {
            r.r = m.rect.r;
        }
        if r.t < m.rect.t && point_on_any(cx, m.rect.t - 1) {
            r.t = m.rect.t;
        }
        if r.b > m.rect.b && point_on_any(cx, m.rect.b) {
            r.b = m.rect.b;
        }
        r
    }

    pub fn scale(&self, v: i32) -> i32 {
        (v as i64 * self.dpi as i64 / 96) as i32
    }
}

unsafe extern "system" fn enum_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
        let mut dx = 96u32;
        let mut dy = 96u32;
        let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        let len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let device = String::from_utf16_lossy(&info.szDevice[..len]);
        let device = device.trim_start_matches(r"\\.\").to_string();
        let rect = to_rect(info.monitorInfo.rcMonitor);
        let number: String = device.chars().filter(|c| c.is_ascii_digit()).collect();
        list.push(Monitor {
            handle: hmon.0 as isize,
            rect,
            work: to_rect(info.monitorInfo.rcWork),
            dpi: dx.max(48),
            key: format!("{}_{}x{}", device, rect.w(), rect.h()),
            name: format!(
                "Display {} ({}×{})",
                if number.is_empty() { "?" } else { &number },
                rect.w(),
                rect.h()
            ),
            primary: info.monitorInfo.dwFlags & 1 != 0,
        });
    }
    true.into()
}

pub fn enumerate() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list.sort_by_key(|m| (m.rect.l, m.rect.t));
    list
}

/// Identifies the current set of monitors, so positions saved while docked don't
/// get applied on the laptop screen alone, and the other way round.
pub fn fingerprint(mons: &[Monitor]) -> String {
    let mut keys: Vec<String> = mons
        .iter()
        .map(|m| format!("{}@{},{}", m.key, m.rect.l, m.rect.t))
        .collect();
    keys.sort();
    keys.join("|")
}

pub fn index_at(mons: &[Monitor], x: i32, y: i32) -> Option<usize> {
    let h = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    mons.iter()
        .position(|m| m.handle == h.0 as isize)
        .or_else(|| mons.iter().position(|m| m.rect.contains(x, y)))
        .or(if mons.is_empty() { None } else { Some(0) })
}

pub fn index_for_rect(mons: &[Monitor], r: Rect) -> Option<usize> {
    mons.iter()
        .enumerate()
        .map(|(i, m)| (i, m.rect.intersection(&r).area()))
        .max_by_key(|&(_, a)| a)
        .filter(|&(_, a)| a > 0)
        .map(|(i, _)| i)
        .or_else(|| {
            let (cx, cy) = r.center();
            index_at(mons, cx, cy)
        })
}

/// Whether a point lies on any monitor (used to tell outer screen edges from edges
/// shared with a neighbouring monitor).
pub fn point_on_any(x: i32, y: i32) -> bool {
    unsafe { !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid() }
}
