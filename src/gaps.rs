// Solid gaps: the spacing around snapped windows filled with the palette's accent.
//
// Each strip is a small click-through window kept at the bottom of the z-order, so it
// sits on the desktop below every app window and only shows through the gaps. Small
// strips instead of one full-screen window keep the memory DWM sets aside per window low.

use crate::geom::Rect;
use crate::palette::Rgb;
use std::cell::RefCell;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[derive(Default)]
struct State {
    pool: Vec<HWND>,
    shown: Vec<Rect>,
    color: Rgb,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

fn create() -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("ChoriZones.Gap");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        // Fails harmlessly once the class exists.
        RegisterClassExW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("ChoriZones gap"),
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
        .ok()?;
        // Layered (fully opaque) so WS_EX_TRANSPARENT lets clicks through to the desktop.
        if SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).is_err() {
            let _ = DestroyWindow(h);
            return None;
        }
        Some(h)
    }
}

/// Shows exactly `strips` in `color`, reusing windows and doing nothing when unchanged.
pub fn show(strips: &[Rect], color: Rgb) {
    let Some((mut pool, recolor)) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if s.pool.len() == strips.len()
            && s.shown == strips
            && (s.color == color || strips.is_empty())
        {
            return None;
        }
        let recolor = s.color != color || s.shown.is_empty();
        s.color = color;
        Some((std::mem::take(&mut s.pool), recolor))
    }) else {
        return;
    };
    while pool.len() < strips.len() {
        match create() {
            Some(h) => pool.push(h),
            None => break,
        }
    }
    for h in pool.drain(strips.len().min(pool.len())..) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    let mut complete = pool.len() == strips.len();
    for (h, r) in pool.iter().zip(strips) {
        unsafe {
            complete &= SetWindowPos(
                *h,
                Some(HWND_BOTTOM),
                r.l,
                r.t,
                r.w(),
                r.h(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok();
            if recolor {
                complete &= InvalidateRect(Some(*h), None, false).as_bool();
            }
        }
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.pool = pool;
        // A partial frame must retry even if the requested geometry hasn't changed.
        s.shown.clear();
        if complete {
            s.shown.extend_from_slice(strips);
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let color = ST.with(|s| s.try_borrow().map(|s| s.color).unwrap_or_default());
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let brush = CreateSolidBrush(crate::gdi::rgb(color));
                FillRect(hdc, &ps.rcPaint, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // Windows can close a strip independently of our pool.
            ST.with(|s| s.borrow_mut().pool.retain(|h| *h != hwnd));
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(-1), // HTTRANSPARENT
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_windows_recover_from_a_missing_strip_and_close_cleanly() {
        let rects = [Rect::new(-30000, -30000, -29990, -29990)];
        let color = (128, 85, 64);
        show(&rects, color);
        let first = ST.with(|s| s.borrow().pool[0]);
        assert!(crate::win::is_visible(first));
        show(&rects, (220, 110, 90));
        assert_eq!(ST.with(|s| s.borrow().pool[0]), first);
        unsafe {
            DestroyWindow(first).unwrap();
        }
        show(&rects, (220, 110, 90));
        let replacement = ST.with(|s| s.borrow().pool[0]);
        assert!(crate::win::is_visible(replacement));
        assert_eq!(crate::win::window_rect(replacement), Some(rects[0]));
        show(&[], color);
        assert!(!crate::win::is_window(replacement));
        assert!(ST.with(|s| s.borrow().pool.is_empty()));
    }
}
