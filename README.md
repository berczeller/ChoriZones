<p align="center"><img src="assets/icon.svg" width="128" alt="ChoriZones"></p>

# ChoriZones

### Freeform window zones and per-app position memory for Windows, in one small portable exe.

![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-1a9fff?style=flat-square) ![Language](https://img.shields.io/badge/Rust-2024-c4a7ff?style=flat-square) ![Version](https://img.shields.io/badge/version-0.1.0-ffc36b?style=flat-square) ![License](https://img.shields.io/badge/license-MIT-6fd6a0?style=flat-square)

---

ChoriZones is a standalone alternative to FancyZones. Drag a window and it snaps into a zone. Zones aren't picked from a list of templates: you grab their edges and shape them on screen, and edges step through screen fractions and aspect ratios so a zone lands on exactly 16:9 or one third of the screen without fiddling. It also remembers where each app, and each File Explorer folder, was last placed. It doesn't need PowerToys, and it sits at 0% CPU while idle.

## Features

- Snap windows by dragging them, with zones highlighted under the cursor. Hold `Ctrl` to span several zones, `Shift` to drop freely.
- Freeform zone editor: drag edges, move, split, merge and delete zones, with undo.
- Ratio steps: zone edges jump between halves, thirds, aspect ratios (1:1, 4:3, 16:9, 21:9, or your own list) and other zone edges, and the edge you drag lights up with the ratio it will land on. Hold `Alt` for a free, pixel-exact size.
- Aspect ratio and size indicator while snapping and resizing, like `16:9 · 1920×1080`.
- Square corners: snapped windows get square corners and a border in their own background color, and overlap by that border, so no desktop shows between them.
- Visual feedback: zones fade in, the highlight glides between zones, and a short pulse marks where a window landed. All of it can be turned off.
- Colors follow your Windows accent color and light or dark mode, or pick your own.
- Linked resizing: resize a snapped window and its neighbours' shared edge moves with it.
- Position memory per app and per File Explorer folder, kept separately for each monitor setup (docked and undocked).
- Saved layouts per monitor, switchable from the tray menu.
- Works with Windows' own snapping: at the top edge (Snap Layouts) and the outer left and right edges ChoriZones steps aside, then gives the snapped window your spacing and corners.
- Settings apply as you change them, no Save button.
- Updates itself from GitHub releases, checking each download against its checksum. Your settings stay as they are.
- Multi-monitor and per-monitor DPI aware. Portable mode keeps everything next to the exe.

## Requirements

- Windows 10 or 11, 64-bit.

## Install

1. Download `ChoriZones-0.1.0-windows-x64.exe` from [Releases](https://github.com/berczeller/ChoriZones/releases).
2. Put it anywhere you like and run it. A sausage icon shows up in the tray.
3. ChoriZones starts with Windows from then on. Turn that off in **Settings > General** if you'd rather not.

Settings live in `%APPDATA%\ChoriZones`. To keep them next to the exe instead (for a USB stick or a synced folder), create an empty file named `portable` in the same folder as `ChoriZones.exe`.

## Usage

Drag any window by its title bar. The zones of the monitor under the cursor appear, and the one you're over lights up. Let go to snap. The starter layout has three columns, 25% / 50% / 25%; on a 32:9 screen the middle one is exactly 16:9.

| Action | How |
|---|---|
| Snap to a zone | Drag a window and drop it on a zone |
| Span several zones | Hold `Ctrl` while dragging |
| Drop without snapping | Hold `Shift` while dragging |
| Switch the layout on a monitor | **Layout** in the tray menu |
| Open the zone editor | **Edit zones** in the tray menu |
| Open settings | Double-click the tray icon |
| Pause | **Pause** in the tray menu |

The drag modifiers can be changed in **Settings > Snapping**.

### Zone editor

The editor covers each monitor with its current layout.

| Action | How |
|---|---|
| Resize in ratio steps | Drag a zone edge. Shared edges move together |
| Resize freely | Hold `Alt` while dragging |
| Move only one zone's edge | Hold `Ctrl` when you start dragging the edge |
| Move a zone | Drag inside it |
| Split vertically / horizontally | Double-click / `Shift` + double-click |
| Merge, delete, add zones | Right-click |
| Undo | `Ctrl+Z` |
| Save the edits as a new layout | `N` |
| Reset to the three-column starter layout | `R` |
| Save / cancel | `Enter` / `Esc` |

### Windows snapping

Windows 11 shows its own Snap Layouts flyout when you drag a window to the top of the screen. ChoriZones hides its zones over that bar and along the outer left and right edges, so Windows handles those drops as usual, and its overlay always stays below the bar. Once Windows has placed the window, ChoriZones applies your spacing and corners to it, and to the window you pick in Snap Assist next. If you'd rather have ChoriZones everywhere, turn off **Settings > Snapping > Step aside**, or turn off Windows snapping in **Windows Settings > System > Multitasking**.

### Updates

ChoriZones checks GitHub for a new release a minute after it starts and every six hours. By default it installs it right away: it downloads the new exe, checks it against the release's `SHA256SUMS.txt`, swaps it in and restarts. Pick **Only tell me** or **Don't check** in **Settings > Updates** if you'd rather not. Updating needs write access to the folder the exe sits in.

## Known limits

- Windows doesn't let normal apps move windows of apps running as administrator. Use **Restart as administrator** in the tray menu if you need that.
- Ratio steps for window resizing apply when you let go of the mouse. The edge highlight shows where the edge will land while you drag.
- Snaps made with the keyboard (`Win+Arrow`) don't get ChoriZones spacing; drag snaps and Snap Assist picks do.
- Square corners need Windows 11. On Windows 10 windows are already square.
- File Explorer tabs in Windows 11 share one window, so folder memory uses the folder of the first tab.

## Building from source

Rust 1.88 or newer (edition 2024) and the Windows SDK. The SDK's `rc.exe` embeds the exe icon; without it the build still works, just without a file icon.

```
git clone https://github.com/berczeller/ChoriZones.git
cd ChoriZones
cargo build --release
```

The exe ends up in `target\release\ChoriZones.exe`. Run the tests with `cargo test`.

## Credits

**Author:** Tom Berczeller

- Sausage icon from [Pixicons](https://www.pixicons.io/icons/sausage) by POC studio (MIT)
- [Pixelify Sans](https://github.com/eifetx/Pixelify-Sans) and [Silkscreen](https://github.com/googlefonts/silkscreen) fonts (SIL Open Font License 1.1)
- [windows-rs](https://github.com/microsoft/windows-rs) by Microsoft
- [egui and eframe](https://github.com/emilk/egui) by Emil Ernerfeldt and contributors
- [serde](https://github.com/serde-rs/serde) and [serde_json](https://github.com/serde-rs/json) by David Tolnay and contributors
- [sha2](https://github.com/RustCrypto/hashes) by the RustCrypto contributors
- Inspired by FancyZones in Microsoft PowerToys. ChoriZones is an independent project and shares no code with it.

## License

Released under the [MIT License](LICENSE), © 2026 Tom Berczeller.

The release exe bundles third-party code and fonts under their own licenses (MIT, Apache-2.0, SIL OFL 1.1, Ubuntu Font Licence). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
