# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.5.0] - 2026-12-27

### Added
- Choose **Use Windows colours** in **Settings > General** to follow the Windows light or dark mode and accent color.
- Open the log from **Settings > About**.

### Changed
- Dark, based on Jamonada, is the new default palette. Light uses its inverted colors. They replace the six previous palettes: Garlic, Pebre and Italiano switch to Light, the others to Dark.
- **General** is now the first page in Settings and includes Layouts.
- Updates and the settings folder are now in **Settings > About**. Opening it checks for a new version unless you chose **Don't check**.
- Settings that depend on another one are greyed out instead of hidden.

## [0.4.0] - 2026-12-22

### Added
- Turn on **Solid gaps** in **Settings > Snapping** to fill the space around snapped windows with the palette accent or a custom color. Set spacing above 0 px to enable it.

### Changed
- Spacing now ranges from 0 to 25 px. On upgrade, negative values become 0 and values above 25 become 25.
- Choose Chorizo, Jamonada, Arrollado, Garlic, Pebre or Italiano in **Settings > General**. Honey becomes Arrollado. The other 0.3.0 palettes switch to Chorizo, the new default.
- The logos in Settings and Quick Switch follow the selected palette. The tray icon has a hollow outline.

### Fixed
- Long layout names now shrink to fit their tiles and end with an ellipsis if needed.
- Sliders and checkboxes line up more precisely at fractional display scaling.
- Gap colors and borders follow snapped windows when you resize them or swap layouts in Quick Switch.

## [0.3.0] - 2026-12-21

### Added
- Choose Dark, White, Lagoon, Midnight, Orchid, Forest or Honey in **Settings > General**. Settings, Quick Switch and the zone editor share the same palette.

### Changed
- Settings has a square title bar with the ChoriZones icon, name and pixel-style minimize and close buttons.
- Dark is the default palette. Windows color changes no longer affect the app. You can still choose custom zone and highlight colors.

### Fixed
- Changing a display's resolution no longer creates another starter layout. A new single-monitor setup starts with one layout named Default.

## [0.2.0] - 2026-12-21

### Added
- Pixel Studio opens in Settings with a preview of each monitor's zones and their exact pixel sizes.
- Start a layout from Focus, Columns, Halves or Quarters. Select a zone to adjust a shared column split, or change the spacing between zones.
- Right-click the tray icon to open Quick Switch. Choose a layout from its thumbnail or swap layouts between displays.
- Hold Shift and right-click the tray icon to open the classic menu. You can also choose More in Quick Switch.

### Changed
- Settings and Quick Switch use square corners, Jersey 15 for headings and Departure Mono for labels and controls.
- Settings picks up layout changes from the tray and zone editor when you return to the window.

## [0.1.3] - 2026-12-21

### Fixed
- Disconnecting a monitor or switching layouts during a drag cancels the drop safely.
- Closing Settings saves pending changes. If saving fails, you can keep editing or discard the changes.
- ChoriZones leaves unreadable settings files untouched and reports failures when clearing saved positions.
- Turning off position restoration cancels pending restores.

### Changed
- Dragging reuses theme colors and resize steps and skips repeated previews of the same selection.
- Windows without a saved position skip the scan for other open windows.
- Delayed tasks run in deadline order. ChoriZones releases idle drawing buffers and leaves memory paging to Windows.

## [0.1.2] - 2026-12-08

### Fixed
- Apps that open a small dialog first, like the Steam sign-in box, no longer reopen their main window shrunk to the dialog's size.
- Fixed-size dialogs and second windows of an app that is already open are left where the app puts them, instead of being moved into its zone.
- Windows that finish drawing a moment after they appear are still restored.

## [0.1.1] - 2026-12-01

### Fixed
- Zones show above other app windows again; they were hidden behind them and only visible over the desktop.
- Discord and other apps that update themselves keep their remembered position after an update.
- Windows that come back from the tray, or that move themselves right after opening, return to their remembered spot.

## [0.1.0] - 2026-11-29

### Added
- Drag-to-snap with zone highlighting, `Ctrl` to span zones and `Shift` to drop freely.
- Freeform zone editor with ratio steps, split, merge, delete, move and undo.
- Aspect ratio and size indicator while snapping, resizing and editing.
- Linked resizing of neighbouring snapped windows.
- Position memory per app and per File Explorer folder, per monitor setup.
- Saved layouts per monitor, switchable from the tray menu.
- Steps aside at the screen edges Windows uses for its own snapping.
- Square corners on snapped windows, with the border painted in the window's own color so no desktop shows between them.
- ChoriZones spacing and corners for windows snapped with Snap Layouts, edge snapping or Snap Assist.
- Fade, gliding highlight, landing pulse, and an edge highlight with the ratio while resizing.
- Settings apply as you change them, with Revert and Defaults.
- Colors follow the Windows accent color and light or dark mode, or custom colors.
- Spacing can go below zero to overlap windows.
- Starter layout of three columns at 25% / 50% / 25%.
- Launch at Windows startup, on by default.
- Automatic updates from GitHub releases, verified against `SHA256SUMS.txt`.
- Pixel-styled settings window with Pixelify Sans and Silkscreen, in the Windows accent color.
- Settings window, launch at startup, portable mode and pause from the tray.

[0.4.0]: https://github.com/berczeller/ChoriZones/releases/tag/0.4.0
[0.3.0]: https://github.com/berczeller/ChoriZones/releases/tag/0.3.0
[0.2.0]: https://github.com/berczeller/ChoriZones/releases/tag/0.2.0
[0.1.3]: https://github.com/berczeller/ChoriZones/releases/tag/0.1.3
[0.1.2]: https://github.com/berczeller/ChoriZones/releases/tag/0.1.2
[0.1.1]: https://github.com/berczeller/ChoriZones/releases/tag/0.1.1
[0.1.0]: https://github.com/berczeller/ChoriZones/releases/tag/0.1.0
