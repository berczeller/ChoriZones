use crate::win::wide;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub const WM_TRAY: u32 = WM_APP + 1;

fn copy_into(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

pub fn add(hwnd: HWND, icon: Option<HICON>, tip: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = icon.unwrap_or_default();
    copy_into(&mut d.szTip, tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
    }
}

pub fn update(hwnd: HWND, icon: Option<HICON>, tip: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_ICON | NIF_TIP;
    d.hIcon = icon.unwrap_or_default();
    copy_into(&mut d.szTip, tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

pub fn balloon(hwnd: HWND, title: &str, text: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO;
    copy_into(&mut d.szInfoTitle, title);
    copy_into(&mut d.szInfo, text);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

pub fn remove(hwnd: HWND) {
    let d = data(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

pub enum Item {
    Action {
        id: usize,
        text: String,
        checked: bool,
        enabled: bool,
    },
    Sub {
        text: String,
        items: Vec<Item>,
    },
    Separator,
}

impl Item {
    pub fn action(id: usize, text: impl Into<String>) -> Self {
        Item::Action {
            id,
            text: text.into(),
            checked: false,
            enabled: true,
        }
    }
}

unsafe fn build(items: &[Item]) -> Option<HMENU> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for it in items {
            match it {
                Item::Action {
                    id,
                    text,
                    checked,
                    enabled,
                } => {
                    let t = wide(text);
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    let _ = AppendMenuW(menu, flags, *id, PCWSTR(t.as_ptr()));
                }
                Item::Sub { text, items } => {
                    if let Some(sub) = build(items) {
                        let t = wide(text);
                        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(t.as_ptr()));
                    }
                }
                Item::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
        Some(menu)
    }
}

/// Shows a popup menu at the cursor and returns the chosen id (0 when dismissed).
pub fn show_menu(hwnd: HWND, items: &[Item]) -> usize {
    unsafe {
        let Some(menu) = build(items) else { return 0 };
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu doesn't close when clicking elsewhere (documented quirk).
        let _ = SetForegroundWindow(hwnd);
        let r = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            p.x,
            p.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        r.0 as usize
    }
}
