<p align="center"><img src="assets/icon.svg" width="128" alt="ChoriZones"></p>

# ChoriZones

![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-1a9fff?style=flat-square) ![Language](https://img.shields.io/badge/Rust-2024-c4a7ff?style=flat-square) ![Version](https://img.shields.io/badge/version-0.5.0-ffc36b?style=flat-square) ![License](https://img.shields.io/badge/license-MIT-6fd6a0?style=flat-square)

---

I wanted FancyZones without installing all of PowerToys, and I never got the exact sizes I wanted out of its templates. In ChoriZones you shape zones by grabbing their edges on screen, and the edges step through screen fractions and aspect ratios, so a zone lands on exactly 16:9 or one third of the screen. It's a single exe and sits at 0% CPU while idle.

## Features

- Drag a window onto a zone to snap it, with the zone under the cursor highlighted.
- Hold `Ctrl` to span several zones, or `Shift` to drop without snapping.
- Freeform zone editor to drag edges, move, split, merge and delete zones, with undo.
- Zone edges step between halves, thirds, aspect ratios (1:1, 4:3, 16:9, 21:9 or your own list) and other zone edges. Hold `Alt` for a pixel-exact size.
- The dragged edge lights up with the ratio it will land on.
- Aspect ratio and size indicator while snapping and resizing, like `16:9 · 1920×1080`.
- Use square corners and a border that matches the window's background.
- Set spacing from 0 to 25 px in **Settings > Snapping**. Turn on **Solid gaps** to fill the space around snapped windows with the palette accent or a custom color.
- Resizing a snapped window moves the shared edge of its neighbours too.
- Position memory per app and per File Explorer folder, kept separately for each monitor setup (docked and undocked).
- Preview each monitor's zones and pixel sizes in Settings. Start with Focus, Columns, Halves or Quarters and adjust the split and spacing.
- Switch saved layouts from the tray or swap them between monitors.
- Steps aside for Windows' own snapping, then gives those windows your spacing and corners.
- Zone fade, gliding highlight and landing pulse, each of which can be turned off.
- Choose Dark, Light or your Windows colors in **Settings > General** for Settings, Quick Switch and the zone editor. You can set separate colors for zones and highlights.
- Settings apply as you change them, with no Save button.
- Updates itself from GitHub releases, checking each download against its checksum and keeping your settings.
- Multi-monitor and per-monitor DPI aware, with an optional portable mode.

## Requirements

- Windows 10 or 11, 64-bit.

## Install

1. Download `ChoriZones-0.5.0-windows-x64.exe` from [Releases](https://github.com/berczeller/ChoriZones/releases).
2. Put it anywhere you like and run it. A sausage icon shows up in the tray.
3. ChoriZones starts with Windows from then on. Turn that off in **Settings > General** if you'd rather not.

Settings live in `%APPDATA%\ChoriZones`. To keep them next to the exe instead (for a USB stick or a synced folder), create an empty file named `portable` in the same folder as `ChoriZones.exe`.

ChoriZones checks GitHub for a new release a minute after it starts and every six hours, and by default installs it right away after checking it against the release's `SHA256SUMS.txt`. Pick **Only tell me** or **Don't check** in **Settings > About** to change that. Updating needs write access to the folder the exe sits in.

## Usage

Drag any window by its title bar and drop it on a zone. The starter layout has three columns at 25% / 50% / 25%, so on a 32:9 screen the middle one is exactly 16:9. The drag modifiers can be changed in **Settings > Snapping**.

| Action | How |
|---|---|
| Switch the layout on a monitor. | Right-click the tray icon, pick a display and choose a layout in Quick Switch. |
| Swap layouts between monitors. | Open **Settings > General**, select a display and choose **Swap with**. |
| Open the classic tray menu. | Hold `Shift` and right-click the tray icon, or choose **More** in Quick Switch. |
| Open the zone editor. | **Edit zones** in the tray menu. |
| Open settings. | Double-click the tray icon. |
| Pause. | **More > Pause** in Quick Switch. |

### Zone editor

| Action | How |
|---|---|
| Resize in ratio steps (shared edges move together). | Drag a zone edge. |
| Resize freely. | Hold `Alt` while dragging. |
| Move only one zone's edge. | Hold `Ctrl` when you start dragging the edge. |
| Move a zone. | Drag inside it. |
| Split vertically or horizontally. | Double-click, or `Shift` + double-click. |
| Merge, delete or add zones. | Right-click. |
| Undo. | `Ctrl+Z`. |
| Save the edits as a new layout. | `N`. |
| Reset to the three-column starter layout. | `R`. |
| Save or cancel. | `Enter` or `Esc`. |

## Known limits

- On the Windows 11 Snap Layouts bar at the top and along the outer left and right edges, ChoriZones hides its zones and lets Windows handle the drop. To use ChoriZones everywhere, turn off **Settings > Snapping > Step aside for Windows snapping**, or turn off snapping in **Windows Settings > System > Multitasking**.
- Windows doesn't let normal apps move windows of apps running as administrator. Use **Restart as administrator** in the tray menu if you need that.
- Ratio steps for window resizing apply when you let go of the mouse. The edge highlight shows where the edge will land while you drag.
- Snaps made with the keyboard (`Win+Arrow`) don't get ChoriZones spacing. Drag snaps and Snap Assist picks do.
- Square corners need Windows 11. On Windows 10 windows are already square.
- File Explorer tabs in Windows 11 share one window, so folder memory uses the folder of the first tab.

## Credits

**Author:** Tom Berczeller

- Sausage icon from [Pixicons](https://www.pixicons.io/icons/sausage) by POC studio (MIT).
- [Jersey 15](https://github.com/scfried/soft-type-jersey) and [Departure Mono](https://github.com/rektdeckard/departure-mono) fonts (SIL Open Font License 1.1).
- [windows-rs](https://github.com/microsoft/windows-rs) by Microsoft.
- [egui and eframe](https://github.com/emilk/egui) by Emil Ernerfeldt and contributors.
- [serde](https://github.com/serde-rs/serde) and [serde_json](https://github.com/serde-rs/json) by David Tolnay and contributors.
- [sha2](https://github.com/RustCrypto/hashes) by the RustCrypto contributors.
- Inspired by FancyZones in Microsoft PowerToys. ChoriZones is an independent project and shares no code with it.

## License

Released under the [MIT License](LICENSE), © 2026 Tom Berczeller.

The release exe bundles third-party code and fonts under their own licenses (MIT, Apache-2.0, SIL OFL 1.1, Ubuntu Font Licence). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
