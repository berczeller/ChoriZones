// Position memory: where each app (and each File Explorer folder) last sat, per
// monitor setup. Stored as JSON next to the config.

use crate::config::{Settings, Zone, write_atomic};
use crate::win::{self, exe_name};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, ShellWindows};
use windows::core::Interface;

const MAX_WINDOWS: usize = 600;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Monitor key the window was on.
    pub monitor: String,
    /// Visible frame, normalized to that monitor's work area.
    pub rect: Zone,
    #[serde(default)]
    pub maximized: bool,
    /// Zone indices when the window was snapped, so it re-joins the layout.
    #[serde(default)]
    pub zones: Vec<usize>,
    #[serde(default)]
    pub layout_id: Option<u32>,
    #[serde(default)]
    pub updated: u64,
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct PositionStore {
    pub version: u32,
    /// Window key -> monitor setup fingerprint -> entry.
    pub windows: BTreeMap<String, BTreeMap<String, Entry>>,
}

impl PositionStore {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(crate::config::strip_bom(&t)).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &serde_json::to_string(self)?)
    }

    pub fn get(&self, key: &str, fingerprint: &str) -> Option<&Entry> {
        self.windows.get(key)?.get(fingerprint)
    }

    pub fn set(&mut self, key: String, fingerprint: String, mut entry: Entry) {
        entry.updated = now();
        self.windows
            .entry(key)
            .or_default()
            .insert(fingerprint, entry);
        if self.windows.len() > MAX_WINDOWS {
            self.prune();
        }
    }

    /// Drops the least recently updated windows until the store is back under the limit.
    fn prune(&mut self) {
        let mut ages: Vec<(String, u64)> = self
            .windows
            .iter()
            .map(|(k, v)| (k.clone(), v.values().map(|e| e.updated).max().unwrap_or(0)))
            .collect();
        ages.sort_by_key(|(_, t)| *t);
        let excess = self.windows.len().saturating_sub(MAX_WINDOWS * 9 / 10);
        for (k, _) in ages.into_iter().take(excess) {
            self.windows.remove(&k);
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Key that identifies "the same window" across launches: the Explorer folder for
/// File Explorer windows, otherwise the exe path plus window class.
pub fn window_key(hwnd: HWND, settings: &Settings) -> Option<String> {
    let path = win::process_path(hwnd)?;
    let exe = exe_name(&path).to_string();
    if settings.is_excluded(&exe) {
        return None;
    }
    let class = win::class_name(hwnd);
    if exe.eq_ignore_ascii_case("explorer.exe")
        && class == "CabinetWClass"
        && settings.remember_explorer_folders
    {
        if let Some(folder) = explorer_folder(hwnd) {
            return Some(format!("folder:{}", folder.to_lowercase()));
        }
        let title = win::window_title(hwnd);
        let title = title.trim_end_matches(" - File Explorer").trim();
        if !title.is_empty() {
            return Some(format!("folder-title:{}", title.to_lowercase()));
        }
    }
    Some(format!("app:{}|{}", normalize_app_path(&path), class))
}

/// The key older versions used (the full exe path), so positions saved before the
/// version-free keys still restore. None when it is the same as the new key.
pub fn legacy_key(hwnd: HWND, settings: &Settings) -> Option<String> {
    let path = win::process_path(hwnd)?;
    if settings.is_excluded(exe_name(&path)) {
        return None;
    }
    let class = win::class_name(hwnd);
    let old = format!("app:{}|{}", path.to_lowercase(), class);
    let new = format!("app:{}|{}", normalize_app_path(&path), class);
    (old != new).then_some(old)
}

/// Lower-case exe path with version folders replaced by `*`. Apps that update themselves
/// (Discord, Slack, Teams...) install each version into a new folder like `app-1.0.9182`,
/// which would otherwise make every update look like a brand-new app.
pub fn normalize_app_path(path: &str) -> String {
    let lower = path.to_lowercase();
    let mut parts: Vec<&str> = lower.split(['\\', '/']).collect();
    let last = parts.len().saturating_sub(1);
    for (i, part) in parts.iter_mut().enumerate() {
        if i != last && is_version_folder(part) {
            *part = "*";
        }
    }
    parts.join("\\")
}

fn is_version_folder(seg: &str) -> bool {
    let core = seg.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '-' || c == '_');
    core.contains('.')
        && core.starts_with(|c: char| c.is_ascii_digit())
        && core.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub fn excluded(hwnd: HWND, settings: &Settings) -> bool {
    win::process_path(hwnd).is_some_and(|p| settings.is_excluded(exe_name(&p)))
}

/// Folder shown in a File Explorer window, read through the Shell's window list.
/// Windows 11 tabs share one window handle; the first tab found wins.
pub fn explorer_folder(hwnd: HWND) -> Option<String> {
    unsafe {
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let count = shell.Count().ok()?;
        for i in 0..count {
            let Ok(disp) = shell.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(browser) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let Ok(h) = browser.HWND() else { continue };
            if h.0 != hwnd.0 as isize {
                continue;
            }
            let url = browser.LocationURL().ok()?.to_string();
            return file_url_to_path(&url);
        }
        None
    }
}

/// "file:///C:/Data/My%20Docs" -> "C:\Data\My Docs". Network paths come as
/// "file://server/share". Anything else (like This PC) has no path.
pub fn file_url_to_path(url: &str) -> Option<String> {
    let rest = if let Some(r) = url.strip_prefix("file:///") {
        r.to_string()
    } else {
        format!("//{}", url.strip_prefix("file://")?)
    };
    let decoded = percent_decode(&rest);
    let path = decoded.replace('/', "\\");
    (!path.is_empty()).then_some(path)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_file_urls() {
        assert_eq!(
            file_url_to_path("file:///C:/Data/My%20Docs").as_deref(),
            Some(r"C:\Data\My Docs")
        );
        assert_eq!(
            file_url_to_path("file://server/share/x").as_deref(),
            Some(r"\\server\share\x")
        );
        assert_eq!(file_url_to_path("").as_deref(), None);
        assert_eq!(
            file_url_to_path("file:///E:/Proyectos/Se%C3%B1al").as_deref(),
            Some(r"E:\Proyectos\Señal")
        );
    }

    #[test]
    fn version_folders_are_ignored() {
        assert_eq!(
            normalize_app_path(r"D:\Apps\Discord\app-1.0.9182\Discord.exe"),
            r"d:\apps\discord\*\discord.exe"
        );
        assert_eq!(
            normalize_app_path(r"D:\Apps\Discord\app-1.0.9190\Discord.exe"),
            normalize_app_path(r"D:\Apps\Discord\app-1.0.9182\Discord.exe")
        );
        assert_eq!(
            normalize_app_path(r"C:\Apps\Tool\2.4.1\tool.exe"),
            r"c:\apps\tool\*\tool.exe"
        );
        // Ordinary folders, even with digits, stay as they are.
        assert_eq!(
            normalize_app_path(r"C:\Program Files\7-Zip\7zFM.exe"),
            r"c:\program files\7-zip\7zfm.exe"
        );
        assert_eq!(
            normalize_app_path(r"D:\Games\Blender 5\blender.exe"),
            r"d:\games\blender 5\blender.exe"
        );
    }

    #[test]
    fn store_keeps_one_entry_per_setup_and_prunes() {
        let mut s = PositionStore::default();
        let e = Entry {
            monitor: "DISPLAY1_1920x1080".into(),
            rect: Zone::new(0.0, 0.0, 0.5, 1.0),
            maximized: false,
            zones: vec![0],
            layout_id: Some(1),
            updated: 0,
        };
        s.set("app:a".into(), "fp1".into(), e.clone());
        s.set("app:a".into(), "fp2".into(), e.clone());
        assert_eq!(s.windows["app:a"].len(), 2);
        for i in 0..(MAX_WINDOWS + 5) {
            s.set(format!("app:{i}"), "fp1".into(), e.clone());
        }
        assert!(s.windows.len() <= MAX_WINDOWS);
    }
}
