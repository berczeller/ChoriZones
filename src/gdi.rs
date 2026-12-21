// Small GDI drawing helpers shared by the overlay, the indicator and the editor.

use crate::geom::Rect;
use crate::win::{to_win, wide};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;

pub fn rgb(c: (u8, u8, u8)) -> COLORREF {
    COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16)
}

pub fn mix(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (l(a.0, b.0), l(a.1, b.1), l(a.2, b.2))
}

/// Back buffer kept between paints: allocating a full-screen bitmap on every frame
/// is what made animations stutter.
struct Buffer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}

thread_local! {
    static BUFFER: std::cell::RefCell<Option<Buffer>> = const { std::cell::RefCell::new(None) };
}

/// Draws into the shared back buffer and copies it to the window on drop.
pub struct Painter {
    hwnd: HWND,
    ps: PAINTSTRUCT,
    hdc: HDC,
    pub dc: HDC,
    buf: Option<Buffer>,
    w: i32,
    h: i32,
}

impl Painter {
    pub fn begin(hwnd: HWND, w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut buf = BUFFER.with(|b| b.borrow_mut().take());
            if buf.as_ref().is_none_or(|b| b.w < w || b.h < h) {
                let (bw, bh) = match &buf {
                    Some(b) => (b.w.max(w), b.h.max(h)),
                    None => (w, h),
                };
                if let Some(old) = buf.take() {
                    SelectObject(old.dc, old.old);
                    let _ = DeleteObject(old.bmp.into());
                    let _ = DeleteDC(old.dc);
                }
                let dc = CreateCompatibleDC(Some(hdc));
                let bmp = CreateCompatibleBitmap(hdc, bw, bh);
                let old = SelectObject(dc, bmp.into());
                SetBkMode(dc, TRANSPARENT);
                buf = Some(Buffer {
                    dc,
                    bmp,
                    old,
                    w: bw,
                    h: bh,
                });
            }
            let dc = buf.as_ref().map(|b| b.dc).unwrap_or_default();
            Self {
                hwnd,
                ps,
                hdc,
                dc,
                buf,
                w,
                h,
            }
        }
    }

    /// Frees the back buffer (after a drag, so the idle process stays small).
    pub fn release_buffer() {
        if let Some(old) = BUFFER.with(|b| b.borrow_mut().take()) {
            unsafe {
                SelectObject(old.dc, old.old);
                let _ = DeleteObject(old.bmp.into());
                let _ = DeleteDC(old.dc);
            }
        }
    }

    pub fn fill(&self, r: Rect, c: (u8, u8, u8)) {
        unsafe {
            let br = CreateSolidBrush(rgb(c));
            FillRect(self.dc, &to_win(r), br);
            let _ = DeleteObject(br.into());
        }
    }

    pub fn panel(&self, r: Rect, fill: (u8, u8, u8), border: (u8, u8, u8), border_w: i32) {
        unsafe {
            let br = CreateSolidBrush(rgb(fill));
            let pen = CreatePen(PS_INSIDEFRAME, border_w.max(1), rgb(border));
            let ob = SelectObject(self.dc, br.into());
            let op = SelectObject(self.dc, pen.into());
            let _ = Rectangle(self.dc, r.l, r.t, r.r, r.b);
            SelectObject(self.dc, ob);
            SelectObject(self.dc, op);
            let _ = DeleteObject(br.into());
            let _ = DeleteObject(pen.into());
        }
    }

    /// Rectangular outline with no fill.
    pub fn ring(&self, r: Rect, color: (u8, u8, u8), width: i32) {
        unsafe {
            let pen = CreatePen(PS_INSIDEFRAME, width.max(1), rgb(color));
            let ob = SelectObject(self.dc, GetStockObject(NULL_BRUSH));
            let op = SelectObject(self.dc, pen.into());
            let _ = Rectangle(self.dc, r.l, r.t, r.r, r.b);
            SelectObject(self.dc, ob);
            SelectObject(self.dc, op);
            let _ = DeleteObject(pen.into());
        }
    }

    pub fn text(
        &self,
        r: Rect,
        s: &str,
        c: (u8, u8, u8),
        px: i32,
        face: Typeface,
        align: TextAlign,
    ) {
        let dc = self.dc;
        unsafe {
            let font = make_font(px, face);
            let old = SelectObject(dc, font.into());
            SetTextColor(dc, rgb(c));
            let mut rc = to_win(r);
            let mut text: Vec<u16> = wide(s);
            text.pop();
            let flags = match align {
                TextAlign::Left => DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                TextAlign::Center => DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            };
            DrawTextW(
                dc,
                &mut text,
                &mut rc,
                flags | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
        }
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        unsafe {
            let _ = BitBlt(self.hdc, 0, 0, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY);
            let _ = EndPaint(self.hwnd, &self.ps);
        }
        if let Some(buf) = self.buf.take() {
            BUFFER.with(|b| *b.borrow_mut() = Some(buf));
        }
    }
}

/// Relative brightness, used to pick dark or light text on a color.
pub fn luminance(c: (u8, u8, u8)) -> f32 {
    (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32) / 255.0
}

/// White on dark colors, near-black on light ones.
pub fn ink_for(c: (u8, u8, u8)) -> (u8, u8, u8) {
    if luminance(c) > 0.6 {
        (20, 20, 20)
    } else {
        (255, 255, 255)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
}

#[derive(Clone, Copy)]
pub enum Typeface {
    Title,
    Body,
}

impl Typeface {
    fn name(self) -> windows::core::PCWSTR {
        // GDI keeps memory fonts private to this process and releases them at exit.
        fn register(bytes: &'static [u8]) -> bool {
            let mut count = 0;
            unsafe {
                !AddFontMemResourceEx(
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                    None,
                    &raw mut count,
                )
                .is_invalid()
                    && count > 0
            }
        }
        static TITLE: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| register(crate::fonts::TITLE));
        static BODY: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| register(crate::fonts::BODY));
        match self {
            Self::Title if *TITLE => windows::core::w!("Jersey 15"),
            Self::Body if *BODY => windows::core::w!("Departure Mono"),
            _ => windows::core::w!("Segoe UI"),
        }
    }
}

fn make_font(px: i32, face: Typeface) -> HFONT {
    unsafe {
        CreateFontW(
            -px.max(6),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            face.name(),
        )
    }
}

/// Size in pixels of a single line of text.
pub fn measure(s: &str, px: i32, face: Typeface) -> (i32, i32) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = make_font(px, face);
        let old = SelectObject(dc, font.into());
        let mut rc = RECT::default();
        let mut text: Vec<u16> = wide(s);
        text.pop();
        DrawTextW(
            dc,
            &mut text,
            &mut rc,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
        (rc.right - rc.left, rc.bottom - rc.top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_selects_the_embedded_faces() {
        for (face, expected) in [
            (Typeface::Title, "Jersey 15"),
            (Typeface::Body, "Departure Mono"),
        ] {
            let mut name = [0; 64];
            unsafe {
                let dc = CreateCompatibleDC(None);
                let font = make_font(18, face);
                let old = SelectObject(dc, font.into());
                GetTextFaceW(dc, Some(&mut name));
                SelectObject(dc, old);
                let _ = DeleteObject(font.into());
                let _ = DeleteDC(dc);
            }
            let end = name.iter().position(|&v| v == 0).unwrap_or(name.len());
            assert_eq!(String::from_utf16_lossy(&name[..end]), expected);
        }
    }
}
