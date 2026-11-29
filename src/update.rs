// Update check and self-update from the GitHub releases of the project.
//
// The release ships `ChoriZones-<version>-windows-x64.exe` plus `SHA256SUMS.txt`. Updating
// downloads the exe next to the running one, checks its SHA-256 against the sums file,
// renames the running exe to `.old` (Windows allows renaming a running exe), moves the new
// one into place and starts it with `--replace`. Settings live outside the exe, so they stay.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR};

pub const REPO: &str = "berczeller/ChoriZones";
const API_HOST: &str = "api.github.com";
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub exe_url: String,
    pub sums_url: String,
    pub exe_name: String,
    pub page: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// Parses "1.2.3" (an optional leading "v" is tolerated) into comparable numbers.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let v = (
        it.next()?.ok()?,
        it.next().unwrap_or(Ok(0)).ok()?,
        it.next().unwrap_or(Ok(0)).ok()?,
    );
    Some(v)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn release_from_json(text: &str) -> Result<Option<Release>, String> {
    let r: ApiRelease = serde_json::from_str(text).map_err(|e| format!("unexpected reply: {e}"))?;
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let exe = r
        .assets
        .iter()
        .find(|a| a.name.starts_with("ChoriZones-") && a.name.ends_with("-windows-x64.exe"));
    let sums = r.assets.iter().find(|a| a.name == "SHA256SUMS.txt");
    match (exe, sums) {
        (Some(e), Some(s)) => Ok(Some(Release {
            version: r.tag_name.trim_start_matches(['v', 'V']).to_string(),
            exe_url: e.browser_download_url.clone(),
            sums_url: s.browser_download_url.clone(),
            exe_name: e.name.clone(),
            page: r.html_url,
        })),
        _ => Ok(None),
    }
}

/// Asks GitHub for the latest release. Ok(None) when there is no usable release yet.
pub fn latest_release() -> Result<Option<Release>, String> {
    let path = format!("/repos/{REPO}/releases/latest");
    let (status, body) = http_get(API_HOST, &path, true)?;
    match status {
        200 => release_from_json(&String::from_utf8_lossy(&body)),
        404 => Ok(None),
        403 | 429 => Err("GitHub is rate limiting requests, try again later".into()),
        s => Err(format!("GitHub answered {s}")),
    }
}

/// Checks for a newer release than the running one.
pub fn check() -> Result<Option<Release>, String> {
    Ok(latest_release()?.filter(|r| is_newer(&r.version, current_version())))
}

/// Looks up the hash for `file` in a SHA256SUMS.txt body ("<hex>  <name>" per line).
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == file && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads, verifies and puts the new exe in place. Returns the path to launch.
pub fn install(release: &Release) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no exe folder")?.to_path_buf();
    let sums = download(&release.sums_url)?;
    let want = expected_hash(&String::from_utf8_lossy(&sums), &release.exe_name)
        .ok_or("the release has no checksum for the exe")?;
    let data = download(&release.exe_url)?;
    if sha256_hex(&data) != want {
        return Err("the download doesn't match its checksum, so it wasn't installed".into());
    }
    let new_path = dir.join("ChoriZones.exe.new");
    let old_path = dir.join("ChoriZones.exe.old");
    std::fs::write(&new_path, &data).map_err(|e| write_error(&dir, e))?;
    let _ = std::fs::remove_file(&old_path);
    std::fs::rename(&exe, &old_path).map_err(|e| write_error(&dir, e))?;
    if let Err(e) = std::fs::rename(&new_path, &exe) {
        // Put the running exe back so the next start still works.
        let _ = std::fs::rename(&old_path, &exe);
        return Err(write_error(&dir, e));
    }
    Ok(exe)
}

fn write_error(dir: &Path, e: std::io::Error) -> String {
    format!("couldn't write to {} ({e})", dir.display())
}

/// Removes the previous exe left behind by an update (it was still running back then).
pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let _ = std::fs::remove_file(dir.join("ChoriZones.exe.old"));
        let _ = std::fs::remove_file(dir.join("ChoriZones.exe.new"));
    }
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("only https downloads are allowed")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if !ALLOWED_DOWNLOAD_HOSTS.contains(&host) {
        return Err(format!("unexpected download host {host}"));
    }
    // WinHTTP follows GitHub's redirect to its download servers by itself.
    let (status, body) = http_get(host, path, false)?;
    if status != 200 {
        return Err(format!("download failed ({status})"));
    }
    Ok(body)
}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn last_error(what: &str) -> String {
    format!(
        "{what} failed ({})",
        windows::core::Error::from_thread().message()
    )
}

/// Minimal HTTPS GET with WinHTTP (built into Windows, so no extra library).
fn http_get(host: &str, path: &str, api: bool) -> Result<(u32, Vec<u8>), String> {
    unsafe {
        let agent = HSTRING::from(format!("ChoriZones/{}", current_version()));
        let session = Handle(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(last_error("opening a connection"));
        }
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 60_000);
        let connect = Handle(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0));
        if connect.0.is_null() {
            return Err(last_error("connecting"));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            windows::core::w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(last_error("creating the request"));
        }
        let headers: Vec<u16> = if api {
            "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"
        } else {
            "Accept: application/octet-stream\r\n"
        }
        .encode_utf16()
        .collect();
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0)
            .map_err(|e| format!("request failed ({})", e.message()))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("no response ({})", e.message()))?;
        let mut status = 0u32;
        let mut len = 4u32;
        let mut index = 0u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut _ as *mut _),
            &mut len,
            &mut index,
        )
        .map_err(|e| format!("bad response ({})", e.message()))?;
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut avail)
                .map_err(|e| format!("read failed ({})", e.message()))?;
            if avail == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr() as *mut _,
                avail,
                &mut read,
            )
            .map_err(|e| format!("read failed ({})", e.message()))?;
            body.truncate(start + read as usize);
            if body.len() > 64 * 1024 * 1024 {
                return Err("download too large".into());
            }
        }
        Ok((status, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta"), Some((1, 2, 3)));
    }

    #[test]
    fn finds_checksums() {
        let sums = "abc  other.zip\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789ABCDEF  ChoriZones-0.2.0-windows-x64.exe\n";
        assert_eq!(
            expected_hash(sums, "ChoriZones-0.2.0-windows-x64.exe").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(expected_hash(sums, "missing.exe"), None);
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn reads_the_release_json() {
        let json = r#"{"tag_name":"0.2.0","html_url":"https://github.com/x/y/releases/tag/0.2.0","draft":false,"prerelease":false,
            "assets":[{"name":"ChoriZones-0.2.0-windows-x64.exe","browser_download_url":"https://github.com/a.exe"},
                      {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/s.txt"}]}"#;
        let r = release_from_json(json).unwrap().unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.exe_name, "ChoriZones-0.2.0-windows-x64.exe");
        let no_exe = r#"{"tag_name":"0.2.0","html_url":"","assets":[]}"#;
        assert_eq!(release_from_json(no_exe).unwrap(), None);
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;

    /// Talks to GitHub for real, so it only runs on request:
    /// `cargo test -- --ignored download_path_works`
    #[test]
    #[ignore]
    fn download_path_works() {
        let (status, body) =
            http_get(API_HOST, "/repos/BurntSushi/ripgrep/releases/latest", true).unwrap();
        assert_eq!(status, 200);
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let url = v["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"].as_str().unwrap().ends_with(".sha256"))
            .unwrap()["browser_download_url"]
            .as_str()
            .unwrap()
            .to_string();
        let data = download(&url).unwrap();
        assert!(data.len() >= 64, "got {} bytes", data.len());
        assert!(download("http://github.com/x").is_err());
        assert!(download("https://example.com/x").is_err());
    }
}
