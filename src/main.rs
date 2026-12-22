#![windows_subsystem = "windows"]

mod app;
mod config;
mod editor;
mod fonts;
mod gaps;
mod gdi;
mod geom;
mod icon;
mod icon_grid;
mod memory;
mod monitors;
mod overlay;
mod palette;
mod pixel_ui;
mod settings_ui;
mod tray;
mod update;
mod win;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--settings") {
        settings_ui::run();
        return;
    }

    // One background instance per user session. Starting the exe again opens settings.
    let mutex =
        unsafe { CreateMutexW(None, true, windows::core::w!("Local\\ChoriZones.Instance")) };
    let Ok(mutex) = mutex else {
        win::log("could not create the instance mutex");
        return;
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if args.iter().any(|a| a == "--replace") {
            // Restarting (for example as administrator): wait for the old instance to exit.
            let r = unsafe { WaitForSingleObject(mutex, 10_000) };
            if r != WAIT_OBJECT_0 && r != WAIT_ABANDONED {
                unsafe {
                    let _ = CloseHandle(mutex);
                }
                return;
            }
        } else {
            app::open_settings();
            unsafe {
                let _ = CloseHandle(mutex);
            }
            return;
        }
    }

    // The manifest already asks for per-monitor DPI awareness; this covers builds made
    // without rc.exe, where the manifest isn't embedded.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    update::cleanup_old();
    app::run(args.iter().any(|a| a == "--updated"));

    unsafe {
        let _ = ReleaseMutex(mutex);
        let _ = CloseHandle(mutex);
    }
}
