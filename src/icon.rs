use crate::icon_grid;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

/// Builds an icon handle from RGBA pixels. Returns None if GDI refuses.
fn icon_from_rgba(size: i32, rgba: &[u8]) -> Option<HICON> {
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
        for (d, s) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        let mask_bits = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

/// One-color tray icon that matches the taskbar: white on dark, near-black on light,
/// grey while paused.
pub fn tray_icon(light_taskbar: bool, paused: bool) -> Option<HICON> {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let color = if paused {
        [0x80, 0x80, 0x80, 0xff]
    } else if light_taskbar {
        [0x1a, 0x1a, 0x1a, 0xff]
    } else {
        [0xff, 0xff, 0xff, 0xff]
    };
    icon_from_rgba(size, &icon_grid::render_tray(size as usize, color))
}

/// Full-color icon in its original colors.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    icon_grid::render(size)
}

/// Full-color icon in a palette's colors (accent filling, secondary-text steam), for the
/// Settings and Quick Switch headers.
pub fn app_icon_rgba_themed(size: usize, accent: [u8; 4], steam: [u8; 4]) -> Vec<u8> {
    icon_grid::render_themed(size, accent, steam)
}
