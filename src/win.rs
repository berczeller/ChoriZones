// Thin, safe-ish wrappers around the Win32 calls used across the app.

use crate::config::ModKey;
use crate::geom::Rect;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn to_rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

pub fn to_win(r: Rect) -> RECT {
    RECT {
        left: r.l,
        top: r.t,
        right: r.r,
        bottom: r.b,
    }
}

pub fn hwnd_key(h: HWND) -> isize {
    h.0 as isize
}

pub fn hwnd_from(k: isize) -> HWND {
    HWND(k as *mut _)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn key_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn mod_down(m: ModKey) -> bool {
    key_down(match m {
        ModKey::Shift => 0x10,
        ModKey::Ctrl => 0x11,
        ModKey::Alt => 0x12,
    })
}

pub fn is_window(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() }
}

/// Shown, though maybe not drawn yet (cloaked) or not finished being set up.
pub fn is_visible(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() }
}

pub fn is_zoomed(h: HWND) -> bool {
    unsafe { IsZoomed(h).as_bool() }
}

pub fn is_iconic(h: HWND) -> bool {
    unsafe { IsIconic(h).as_bool() }
}

pub fn window_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok().map(|_| to_rect(r)) }
}

/// The rectangle the user actually sees, without the invisible resize borders that
/// Windows 10 and 11 add around most windows.
pub fn visible_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    match ok {
        Ok(()) if r.right > r.left => Some(to_rect(r)),
        _ => window_rect(h),
    }
}

/// Moves and sizes a window so its visible frame lands exactly on `target`.
pub fn set_visible_rect(h: HWND, target: Rect) {
    // SetWindowPos waits for the target app; a hung app would freeze ChoriZones too.
    if unsafe { IsHungAppWindow(h) }.as_bool() {
        return;
    }
    unsafe {
        if is_zoomed(h) || is_iconic(h) {
            let _ = ShowWindow(h, SW_RESTORE);
        }
    }
    // Two passes: moving to a monitor with a different DPI changes the border size,
    // so the second pass corrects with the new borders.
    for _ in 0..2 {
        let (Some(win), Some(vis)) = (window_rect(h), visible_rect(h)) else {
            return;
        };
        // Invisible borders are a few pixels. Right after Windows snaps a window the two
        // rects can briefly disagree by far more; then place without borders and let the
        // second pass correct once they agree again.
        let border = |d: i32| if (0..=32).contains(&d) { d } else { 0 };
        let r = Rect::new(
            target.l - border(vis.l - win.l),
            target.t - border(vis.t - win.t),
            target.r + border(win.r - vis.r),
            target.b + border(win.b - vis.b),
        );
        if r == win {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                h,
                None,
                r.l,
                r.t,
                r.w(),
                r.h(),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        if visible_rect(h) == Some(target) {
            return;
        }
    }
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid
}

pub fn process_path(h: HWND) -> Option<String> {
    let pid = window_pid(h);
    if pid == 0 {
        return None;
    }
    unsafe {
        let proc: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let res =
            QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(proc);
        res.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn exe_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

pub fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok()
            && cloaked != 0
    }
}

const SKIP_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "NotifyIconOverflowWindow",
    "ForegroundStaging",
    "MultitaskingViewFrame",
];

/// True for normal top-level app windows that make sense to snap or remember.
/// Skips dialogs, tool windows, popups, the shell and hidden or cloaked windows.
pub fn is_manageable(h: HWND) -> bool {
    unsafe {
        if h.0.is_null() || !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        if GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD) || style.contains(WS_DISABLED) {
            return false;
        }
        let resizable_or_captioned = style.contains(WS_THICKFRAME) || style.contains(WS_CAPTION);
        if !resizable_or_captioned {
            return false;
        }
        if ex.contains(WS_EX_NOACTIVATE) {
            return false;
        }
        if ex.contains(WS_EX_TOOLWINDOW) && !ex.contains(WS_EX_APPWINDOW) {
            return false;
        }
        if let Ok(owner) = GetWindow(h, GW_OWNER)
            && !owner.0.is_null()
            && !ex.contains(WS_EX_APPWINDOW)
        {
            return false;
        }
        if window_pid(h) == GetCurrentProcessId() {
            return false;
        }
    }
    if is_cloaked(h) {
        return false;
    }
    let class = class_name(h);
    if SKIP_CLASSES.contains(&class.as_str()) {
        return false;
    }
    // ChoriZones' own settings window has a fixed size; leave it where you put it.
    window_title(h) != "ChoriZones Settings"
}

/// Whether the user can resize the window (it has a sizing border).
pub fn is_resizable(h: HWND) -> bool {
    let style = WINDOW_STYLE(unsafe { GetWindowLongW(h, GWL_STYLE) } as u32);
    style.contains(WS_THICKFRAME)
}

/// Where a window goes in a zone: the zone itself, or for windows that can't be
/// resized (fixed-size dialogs), their current size centred in the zone.
pub fn fit_in_zone(h: HWND, zone: Rect) -> Rect {
    if is_resizable(h) {
        return zone;
    }
    let Some(r) = visible_rect(h) else {
        return zone;
    };
    let (w, ht) = (r.w().min(zone.w()), r.h().min(zone.h()));
    let (cx, cy) = zone.center();
    Rect::new(cx - w / 2, cy - ht / 2, cx - w / 2 + w, cy - ht / 2 + ht)
}

fn reg_string(subkey: &str, value: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if res.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut _),
            Some(&mut size),
        )
    };
    res.is_ok().then_some(v)
}

/// Whether Windows' own drag snapping (edges and the Snap Layouts flyout) is on.
pub fn windows_snap_enabled() -> bool {
    reg_string(r"Control Panel\Desktop", "WindowArrangementActive").is_none_or(|v| v.trim() != "0")
}

/// Whether apps use the light theme (Settings > Personalization > Colors > app mode).
pub fn apps_use_light_theme() -> bool {
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(1)
}

/// The Windows app mode and the seven shades of its accent, lightest to darkest.
pub struct WindowsColors {
    pub light: bool,
    pub accents: [[u8; 3]; 7],
}

/// Windows' default blue, for when the accent can't be read.
pub const DEFAULT_ACCENTS: [[u8; 3]; 7] = [
    [153, 235, 255],
    [76, 194, 255],
    [0, 145, 248],
    [0, 120, 212],
    [0, 103, 192],
    [0, 62, 146],
    [0, 26, 104],
];

pub fn windows_colors() -> WindowsColors {
    // Eight RGBx entries; the last one isn't a shade of the accent.
    let mut b = [0u8; 32];
    let mut size = b.len() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"),
            windows::core::w!("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(b.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    WindowsColors {
        light: apps_use_light_theme(),
        accents: if res.is_ok() && size >= 28 {
            std::array::from_fn(|i| [b[i * 4], b[i * 4 + 1], b[i * 4 + 2]])
        } else {
            DEFAULT_ACCENTS
        },
    }
}

/// Whether Windows shows its Snap Layouts bar when you drag a window to the top: only on
/// Windows 11 (build 22000 and later), and only while the option is on.
pub fn snap_bar_enabled() -> bool {
    let build = reg_string_hklm(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .and_then(|b| b.trim().parse::<u32>().ok())
    .unwrap_or(0);
    if build < 22000 {
        return false;
    }
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        "EnableSnapBar",
    ) != Some(0)
}

fn reg_string_hklm(subkey: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if res.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub fn taskbar_is_light() -> bool {
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(1)
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ChoriZones";

pub fn startup_command() -> String {
    format!(
        "\"{}\"",
        std::env::current_exe().unwrap_or_default().display()
    )
}

pub fn startup_enabled() -> bool {
    reg_string(RUN_KEY, RUN_VALUE).is_some_and(|v| v.eq_ignore_ascii_case(&startup_command()))
}

pub fn set_startup(enabled: bool) -> bool {
    unsafe {
        if enabled {
            let data = wide(&startup_command());
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(RUN_VALUE),
                REG_SZ.0,
                Some(data.as_ptr() as *const _),
                (data.len() * 2) as u32,
            )
            .is_ok()
        } else {
            let r = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(RUN_VALUE),
            );
            r.is_ok() || r.0 == 2 // ERROR_FILE_NOT_FOUND: already gone
        }
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

pub fn shell_open(verb: Option<&str>, file: &str, params: Option<&str>) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    let verb_w = verb.map(HSTRING::from);
    let params_w = params.map(HSTRING::from);
    let r = unsafe {
        ShellExecuteW(
            None,
            verb_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            &HSTRING::from(file),
            params_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

/// Appends a line to ChoriZones.log in the data folder. Used for errors only.
pub fn log(msg: &str) {
    use std::io::Write;
    let path = crate::config::data_dir().join("ChoriZones.log");
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > 256 * 1024
    {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

unsafe extern "system" fn collect_window(
    h: HWND,
    lp: windows::Win32::Foundation::LPARAM,
) -> windows::core::BOOL {
    let list = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
    list.push(h);
    true.into()
}

/// All top-level windows, front to back.
pub fn top_level_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect_window),
            windows::Win32::Foundation::LPARAM(&mut list as *mut _ as isize),
        );
    }
    list
}

/// Size a maximized window returns to, as a rect at its current top-left corner.
/// Used as the "original size" when a maximized window gets snapped.
pub fn restored_size_rect(h: HWND) -> Option<Rect> {
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(h, &mut wp).ok()? };
    let n = to_rect(wp.rcNormalPosition);
    // rcNormalPosition includes the invisible resize borders; take them off.
    let (win, vis) = (window_rect(h)?, visible_rect(h)?);
    let extra_w = (win.w() - vis.w()).max(0);
    let extra_h = (win.h() - vis.h()).max(0);
    let (w, hgt) = ((n.w() - extra_w).max(100), (n.h() - extra_h).max(100));
    Some(Rect::new(vis.l, vis.t, vis.l + w, vis.t + hgt))
}

pub fn set_square_corners(h: HWND, on: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
    // DWMWCP_DONOTROUND = 1, DWMWCP_DEFAULT = 0.
    let corner: u32 = if on { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            4,
        );
    }
}

/// Square corners and a border painted in the window's background color, or back to
/// Windows' defaults. Removing the border instead leaves a see-through band that shows
/// the desktop (or Mica's tinted wallpaper) between snapped windows.
pub fn set_seamless(h: HWND, on: bool) {
    set_square_corners(h, on);
    if on {
        let base = if apps_use_light_theme() {
            (243, 243, 243)
        } else {
            (28, 28, 28)
        };
        set_border_color(h, Some(base));
    } else {
        set_border_color(h, None);
    }
}

/// Sets the 1 to 2 px window border to a color, or back to the Windows default.
pub fn set_border_color(h: HWND, color: Option<(u8, u8, u8)>) {
    use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
    // COLORREF is 0x00BBGGRR; 0xFFFFFFFF is DWMWA_COLOR_DEFAULT.
    let v: u32 = match color {
        Some((r, g, b)) => r as u32 | (g as u32) << 8 | (b as u32) << 16,
        None => 0xFFFF_FFFF,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &v as *const _ as *const _, 4);
    }
}

/// The color a window shows just inside its left, right and bottom edges (the median of
/// the three), used to blend its border into its background. The top is skipped: title
/// bars are often a different color.
pub fn edge_color(h: HWND) -> Option<(u8, u8, u8)> {
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    let r = visible_rect(h)?;
    if r.w() < 40 || r.h() < 40 {
        return None;
    }
    let inset = 8;
    let (cx, cy) = r.center();
    let points = [
        (r.l + inset, cy),
        (r.r - 1 - inset, cy),
        (cx, r.b - 1 - inset),
    ];
    let mut samples: Vec<(u8, u8, u8)> = Vec::new();
    unsafe {
        let dc = GetDC(None);
        for (x, y) in points {
            // Another window may cover this spot; only trust pixels of this window.
            let under = WindowFromPoint(POINT { x, y });
            if GetAncestor(under, GA_ROOT) != h {
                continue;
            }
            let c = GetPixel(dc, x, y).0;
            if c != 0xFFFF_FFFF {
                samples.push((
                    (c & 0xff) as u8,
                    ((c >> 8) & 0xff) as u8,
                    ((c >> 16) & 0xff) as u8,
                ));
            }
        }
        ReleaseDC(None, dc);
    }
    samples.sort_by_key(|c| c.0 as u32 + c.1 as u32 + c.2 as u32);
    samples.get(samples.len() / 2).copied()
}
