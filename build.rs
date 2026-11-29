// Builds the exe icon from the pixel grid and embeds it, plus the app manifest,
// as Windows resources. Needs rc.exe from the Windows SDK; without it the exe
// simply has no file icon (the tray icon is drawn at runtime either way).

#[path = "src/icon_grid.rs"]
#[allow(dead_code)]
mod icon_grid;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_grid.rs");
    println!("cargo:rerun-if-changed=res/app.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = out.join("chorizones.ico");
    fs::write(
        &ico_path,
        build_ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256]),
    )
    .unwrap();

    let manifest = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("res/app.manifest");
    let rc_path = out.join("app.rc");
    fs::write(
        &rc_path,
        format!(
            "1 ICON \"{}\"\n1 24 \"{}\"\n",
            ico_path.display().to_string().replace('\\', "\\\\"),
            manifest.display().to_string().replace('\\', "\\\\")
        ),
    )
    .unwrap();

    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found, building without the exe icon and manifest");
        return;
    };
    let res_path = out.join("app.res");
    let status = Command::new(rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("failed to run rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

fn build_ico(sizes: &[usize]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| encode_png(s, &icon_grid::render(s, None)))
        .collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (&s, img) in sizes.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in images {
        ico.extend_from_slice(&img);
    }
    ico
}

fn encode_png(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, size as u32, size as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Best);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(rgba).unwrap();
    }
    buf
}

fn find_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(&base)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("x64").join("rc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().map(|p| p.join("x64").join("rc.exe"))
}
