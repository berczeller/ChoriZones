use crate::palette::{Palette, Rgb};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "ChoriZones.json";
pub const POSITIONS_FILE: &str = "positions.json";
const CONFIG_VERSION: u32 = 4;
/// Largest spacing between zones, in pixels at 100% scaling.
pub const MAX_SPACING: i32 = 25;

/// A config file without a version number predates versioning.
fn legacy_version() -> u32 {
    1
}

/// A zone in normalized coordinates (0..1) relative to a monitor's work area.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Zone {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Layout {
    pub id: u32,
    pub name: String,
    pub zones: Vec<Zone>,
}

impl Layout {
    /// Three columns with a wider middle: 25% / 50% / 25%. On a 32:9 screen the middle
    /// column is exactly 16:9.
    pub fn starter(id: u32, name: String) -> Self {
        Self {
            id,
            name,
            zones: vec![
                Zone::new(0.0, 0.0, 0.25, 1.0),
                Zone::new(0.25, 0.0, 0.5, 1.0),
                Zone::new(0.75, 0.0, 0.25, 1.0),
            ],
        }
    }

    /// The equal-thirds starter layout of versions before 0.1.0 shipped.
    fn old_starter_zones() -> Vec<Zone> {
        let third = 1.0 / 3.0;
        vec![
            Zone::new(0.0, 0.0, third, 1.0),
            Zone::new(third, 0.0, third, 1.0),
            Zone::new(2.0 * third, 0.0, 1.0 - 2.0 * third, 1.0),
        ]
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModKey {
    Shift,
    Ctrl,
    Alt,
}

impl ModKey {
    pub fn label(self) -> &'static str {
        match self {
            ModKey::Shift => "Shift",
            ModKey::Ctrl => "Ctrl",
            ModKey::Alt => "Alt",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub paused: bool,
    /// Gap between zones and around the screen edge, in pixels at 100% scaling.
    pub spacing: i32,
    /// How far (pixels at 100%) the cursor may be from a zone and still highlight it.
    pub highlight_distance: i32,
    pub show_aspect_indicator: bool,
    pub show_zone_numbers: bool,
    pub free_drop_key: ModKey,
    pub span_key: ModKey,
    pub free_resize_key: ModKey,
    pub step_aside_for_windows_snap: bool,
    /// Width (pixels at 100%) of the screen-edge strips left to Windows snapping.
    pub step_aside_strip: i32,
    pub ratio_steps_all_windows: bool,
    pub linked_resize: bool,
    pub restore_size_on_unsnap: bool,
    /// Fill the spacing around snapped windows with the palette's accent color.
    pub solid_gaps: bool,
    /// Custom solid gap color like "#ff8800". Empty uses the palette's accent.
    pub gap_color: String,
    pub ratios: Vec<String>,
    /// Denominators for screen fraction steps: 2 gives halves, 3 thirds, and so on.
    pub fractions: Vec<u32>,
    pub remember_positions: bool,
    pub restore_new_windows: bool,
    pub remember_explorer_folders: bool,
    pub excluded_apps: Vec<String>,
    pub zone_color: String,
    pub highlight_color: String,
    pub overlay_opacity: u8,
    /// Square corners and no border on snapped windows, so nothing shows between them.
    pub seamless: Seamless,
    /// Give windows snapped with Windows' own Snap Layouts the same spacing and corners.
    pub apply_to_windows_snap: bool,
    /// Fades, the gliding highlight and the landing pulse.
    pub animations: bool,
    pub updates: UpdateMode,
    pub palette: Palette,
    pub custom_overlay: bool,
    #[serde(rename = "use_system_colors", skip_serializing)]
    pub legacy_system_colors: Option<bool>,
    /// Whether launch-at-startup was switched on once by default (later choices win).
    pub startup_initialized: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seamless {
    /// Square corners only when spacing is 0, where rounded corners leave gaps.
    Auto,
    Always,
    Never,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateMode {
    Off,
    Notify,
    Auto,
}

const OLD_DEFAULT_RATIOS: [&str; 7] = ["1:1", "4:3", "3:2", "16:10", "16:9", "21:9", "32:9"];

impl Default for Settings {
    fn default() -> Self {
        Self {
            paused: false,
            spacing: 0,
            highlight_distance: 40,
            show_aspect_indicator: true,
            show_zone_numbers: true,
            free_drop_key: ModKey::Shift,
            span_key: ModKey::Ctrl,
            free_resize_key: ModKey::Alt,
            step_aside_for_windows_snap: true,
            step_aside_strip: 12,
            ratio_steps_all_windows: false,
            linked_resize: true,
            restore_size_on_unsnap: true,
            solid_gaps: false,
            gap_color: String::new(),
            ratios: ["1:1", "4:3", "16:9", "21:9"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            fractions: vec![2, 3],
            remember_positions: true,
            restore_new_windows: true,
            remember_explorer_folders: true,
            excluded_apps: Vec::new(),
            zone_color: "#2b2f36".into(),
            highlight_color: "#d9573b".into(),
            overlay_opacity: 50,
            seamless: Seamless::Always,
            apply_to_windows_snap: true,
            animations: true,
            updates: UpdateMode::Auto,
            palette: Palette::default(),
            custom_overlay: false,
            legacy_system_colors: None,
            startup_initialized: false,
        }
    }
}

impl Settings {
    pub fn overlay_colors(&self) -> (Rgb, Rgb) {
        let colors = self.palette.colors();
        if self.custom_overlay {
            (
                parse_color(&self.zone_color).unwrap_or(colors.card),
                parse_color(&self.highlight_color).unwrap_or(colors.accent),
            )
        } else {
            (colors.card, colors.accent)
        }
    }

    /// Color of the solid gaps: the custom one if set and valid, else the palette's accent.
    pub fn gap_color(&self) -> Rgb {
        parse_color(&self.gap_color).unwrap_or(self.palette.colors().accent)
    }

    pub fn seamless_wanted(&self) -> bool {
        let s = self;
        !s.paused
            && match s.seamless {
                Seamless::Auto => s.spacing <= 0,
                Seamless::Always => true,
                Seamless::Never => false,
            }
    }
    /// Parsed aspect ratios (width / height), skipping entries that don't parse.
    pub fn ratio_values(&self) -> Vec<(String, f64)> {
        self.ratios
            .iter()
            .filter_map(|s| parse_ratio(s).map(|r| (s.trim().to_string(), r)))
            .collect()
    }

    /// Screen fractions from the configured denominators, deduplicated and sorted.
    pub fn fraction_values(&self) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        for &n in &self.fractions {
            if !(2..=12).contains(&n) {
                continue;
            }
            for k in 1..n {
                let f = k as f64 / n as f64;
                if !out.iter().any(|v| (v - f).abs() < 1e-6) {
                    out.push(f);
                }
            }
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out
    }

    pub fn is_excluded(&self, exe_name: &str) -> bool {
        self.excluded_apps
            .iter()
            .any(|e| !e.trim().is_empty() && e.trim().eq_ignore_ascii_case(exe_name))
    }
}

pub fn parse_ratio(s: &str) -> Option<f64> {
    let (a, b) = s.trim().split_once(':')?;
    let a: f64 = a.trim().parse().ok()?;
    let b: f64 = b.trim().parse().ok()?;
    let r = a / b;
    (a > 0.0 && b > 0.0 && r.is_finite() && (0.05..=20.0).contains(&r)).then_some(r)
}

pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    #[serde(default = "legacy_version")]
    pub version: u32,
    pub settings: Settings,
    pub layouts: Vec<Layout>,
    /// Monitor key (device name plus resolution) to the layout id shown on it.
    pub monitor_layouts: BTreeMap<String, u32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            settings: Settings::default(),
            layouts: Vec::new(),
            monitor_layouts: BTreeMap::new(),
        }
    }
}

fn device(key: &str) -> &str {
    key.rsplit_once('_').map_or(key, |(device, _)| device)
}

impl Config {
    /// Brings older config files up to date. Only values the user never changed are
    /// replaced, so custom choices survive.
    pub fn migrate(&mut self) {
        if self.version < 3 {
            // 0.1.0 defaults: no spacing, square corners, softer overlay, wider middle column.
            let s = &mut self.settings;
            if s.overlay_opacity == 70 {
                s.overlay_opacity = 50;
            }
            if s.seamless == Seamless::Auto {
                s.seamless = Seamless::Always;
            }
            if s.spacing == 8 {
                s.spacing = 0;
            }
            for l in &mut self.layouts {
                if l.zones == Layout::old_starter_zones() {
                    l.zones = Layout::starter(0, String::new()).zones;
                }
            }
        }
        if self.version < 2 {
            let s = &mut self.settings;
            if s.ratios.iter().map(String::as_str).eq(OLD_DEFAULT_RATIOS) {
                s.ratios = Settings::default().ratios;
            }
            if s.fractions == [2, 3, 4] {
                s.fractions = Settings::default().fractions;
            }
        }
        if self.version < 4 {
            let s = &mut self.settings;
            let defaults = Settings::default();
            s.custom_overlay = s.legacy_system_colors == Some(false)
                && (s.zone_color != defaults.zone_color
                    || s.highlight_color != defaults.highlight_color);
        }
        self.settings.legacy_system_colors = None;
        // Older versions allowed negative (overlapping) and larger spacing.
        self.settings.spacing = self.settings.spacing.clamp(0, MAX_SPACING);
        self.version = CONFIG_VERSION;
    }

    pub fn swap_layouts(&mut self, a: &str, b: &str) -> bool {
        let (Some(&left), Some(&right)) =
            (self.monitor_layouts.get(a), self.monitor_layouts.get(b))
        else {
            return false;
        };
        if left == right || self.layout(left).is_none() || self.layout(right).is_none() {
            return false;
        }
        self.monitor_layouts.insert(a.into(), right);
        self.monitor_layouts.insert(b.into(), left);
        true
    }

    pub fn layout(&self, id: u32) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.id == id)
    }

    pub fn layout_mut(&mut self, id: u32) -> Option<&mut Layout> {
        self.layouts.iter_mut().find(|l| l.id == id)
    }

    pub fn next_layout_id(&self) -> u32 {
        self.layouts.iter().map(|l| l.id).max().unwrap_or(0) + 1
    }

    /// Window positions depend on resolution, but a layout uses normalized coordinates.
    pub fn ensure_layouts(&mut self, monitors: &[crate::monitors::Monitor]) -> bool {
        let mut changed = false;
        for m in monitors {
            if self
                .monitor_layouts
                .get(&m.key)
                .is_some_and(|id| self.layout(*id).is_some())
            {
                continue;
            }
            let previous = self.monitor_layouts.iter().find_map(|(key, &id)| {
                (device(key) == device(&m.key) && self.layout(id).is_some()).then_some(id)
            });
            let id = if let Some(id) = previous {
                id
            } else if monitors.len() == 1 && self.layouts.len() == 1 {
                self.layouts[0].id
            } else {
                let id = self.next_layout_id();
                let name = if monitors.len() == 1 && self.layouts.is_empty() {
                    "Default"
                } else {
                    m.name.split(" (").next().unwrap_or(&m.name)
                };
                self.layouts.push(Layout::starter(id, name.into()));
                id
            };
            self.monitor_layouts.insert(m.key.clone(), id);
            changed = true;
        }
        changed
    }

    /// Only a missing configuration is treated as a fresh install.
    pub fn try_load(path: &Path) -> Result<Config, String> {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut c: Config =
                    serde_json::from_str(strip_bom(&text)).map_err(|e| e.to_string())?;
                c.migrate();
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &serde_json::to_string_pretty(self)?)
    }
}

/// Editors like PowerShell 5 save UTF-8 with a byte order mark, which JSON parsers reject.
pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // One temp file per process: the settings window and the background process can
    // save at the same moment.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Portable mode when a file named `portable` (or `portable.txt`) sits next to the exe.
pub fn is_portable() -> bool {
    let d = exe_dir();
    d.join("portable").exists() || d.join("portable.txt").exists()
}

pub fn data_dir() -> PathBuf {
    if is_portable() {
        return exe_dir();
    }
    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata).join("ChoriZones"),
        None => exe_dir(),
    }
}

pub fn config_path() -> PathBuf {
    data_dir().join(CONFIG_FILE)
}

pub fn positions_path() -> PathBuf {
    data_dir().join(POSITIONS_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ratios_and_fractions() {
        assert!((parse_ratio("16:9").unwrap() - 16.0 / 9.0).abs() < 1e-9);
        assert_eq!(parse_ratio("16/9"), None);
        assert_eq!(parse_ratio("inf:1"), None);
        assert_eq!(parse_ratio("1:0"), None);
        let s = Settings::default();
        let f = s.fraction_values();
        assert_eq!(f.len(), 3); // 1/3, 1/2, 2/3
        assert!((f[1] - 0.5).abs() < 1e-9);
    }

    #[test]
    fn old_configs_get_defaults() {
        let c: Config = serde_json::from_str(r#"{"settings":{"spacing":4}}"#).unwrap();
        assert_eq!(c.settings.spacing, 4);
        assert_eq!(c.settings.highlight_distance, 40);
    }

    #[test]
    fn migration_trims_untouched_default_ratios_only() {
        let old = r#"{"version":1,"settings":{"ratios":["1:1","4:3","3:2","16:10","16:9","21:9","32:9"],"fractions":[2,3,4]}}"#;
        let mut c: Config = serde_json::from_str(old).unwrap();
        c.migrate();
        assert_eq!(c.settings.ratios, Settings::default().ratios);
        assert_eq!(c.settings.fractions, vec![2, 3]);
        let custom = r#"{"version":1,"settings":{"ratios":["5:4"],"fractions":[2,3,4]}}"#;
        let mut c: Config = serde_json::from_str(custom).unwrap();
        c.migrate();
        assert_eq!(c.settings.ratios, vec!["5:4".to_string()]);
        assert_eq!(c.version, CONFIG_VERSION);
    }

    #[test]
    fn migration_moves_untouched_values_to_the_new_defaults() {
        let mut c = Config {
            version: 2,
            ..Config::default()
        };
        c.settings.overlay_opacity = 70;
        c.settings.seamless = Seamless::Auto;
        c.settings.spacing = 8;
        c.layouts.push(Layout {
            id: 1,
            name: "A".into(),
            zones: Layout::old_starter_zones(),
        });
        c.layouts.push(Layout {
            id: 2,
            name: "B".into(),
            zones: vec![Zone::new(0.0, 0.0, 1.0, 1.0)],
        });
        c.migrate();
        assert_eq!(c.settings.overlay_opacity, 50);
        assert_eq!(c.settings.seamless, Seamless::Always);
        assert_eq!(c.settings.spacing, 0);
        assert_eq!(c.layouts[0].zones, Layout::starter(0, String::new()).zones);
        assert_eq!(c.layouts[1].zones.len(), 1);
    }

    #[test]
    fn removed_and_renamed_palettes_still_load() {
        for (old, now) in [
            ("Chorizo", Palette::Dark),
            ("Jamonada", Palette::Dark),
            ("Pimenton", Palette::Dark),
            ("Arrollado", Palette::Dark),
            ("Curry", Palette::Dark),
            ("Honey", Palette::Dark),
            ("Lagoon", Palette::Dark),
            ("Midnight", Palette::Dark),
            ("Orchid", Palette::Dark),
            ("Forest", Palette::Dark),
            ("White", Palette::Light),
            ("Garlic", Palette::Light),
            ("Pebre", Palette::Light),
            ("Italiano", Palette::Light),
        ] {
            let json = format!(r#"{{"settings":{{"palette":"{old}"}}}}"#);
            let c: Config = serde_json::from_str(&json).unwrap();
            assert_eq!(c.settings.palette, now, "{old}");
        }
    }

    #[test]
    fn gap_color_falls_back_to_the_palette_accent() {
        let mut s = Settings::default();
        assert_eq!(s.gap_color(), s.palette.colors().accent);
        s.gap_color = "#102030".into();
        assert_eq!(s.gap_color(), (0x10, 0x20, 0x30));
        s.gap_color = "nope".into();
        assert_eq!(s.gap_color(), s.palette.colors().accent);
    }

    #[test]
    fn spacing_from_older_versions_is_kept_in_range() {
        for (old, now) in [(-6, 0), (12, 12), (48, MAX_SPACING)] {
            let mut c = Config::default();
            c.settings.spacing = old;
            c.migrate();
            assert_eq!(c.settings.spacing, now);
        }
    }

    #[test]
    fn try_load_reports_broken_files_but_not_missing_ones() {
        let dir = std::env::temp_dir().join(format!("cz_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let missing = dir.join("missing.json");
        assert!(Config::try_load(&missing).is_ok());
        let broken = dir.join("broken.json");
        fs::write(&broken, "{ not json").unwrap();
        assert!(Config::try_load(&broken).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepts_a_byte_order_mark() {
        let c: Config =
            serde_json::from_str(strip_bom("\u{feff}{\"settings\":{\"spacing\":3}}")).unwrap();
        assert_eq!(c.settings.spacing, 3);
    }

    #[test]
    fn palettes_round_trip_and_supply_overlay_colors() {
        for (theme, _) in Palette::ALL {
            let s = Settings {
                palette: theme,
                ..Settings::default()
            };
            let json = serde_json::to_string(&s).unwrap();
            assert!(!json.contains("use_system_colors"));
            let restored: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.palette, theme);
            let colors = theme.colors();
            assert_eq!(restored.overlay_colors(), (colors.card, colors.accent));
        }
    }

    #[test]
    fn migration_keeps_explicit_color_overrides_only() {
        for (system, highlight, custom) in [
            (true, "#abcdef", false),
            (false, "#d9573b", false),
            (false, "#abcdef", true),
        ] {
            let mut cfg: Config = serde_json::from_value(serde_json::json!({
                "version": 3, "settings": {"use_system_colors": system, "highlight_color": highlight}
            })).unwrap();
            cfg.migrate();
            assert_eq!(cfg.settings.palette, Palette::Dark);
            assert_eq!(cfg.settings.custom_overlay, custom);
            if custom {
                assert_eq!(cfg.settings.overlay_colors().1, (171, 205, 239));
            }
        }
    }

    fn display(number: u32, width: i32) -> crate::monitors::Monitor {
        let rect = crate::geom::Rect::new(0, 0, width, 1080);
        crate::monitors::Monitor {
            handle: number as isize,
            key: format!("DISPLAY{number}_{width}x1080"),
            name: format!("Display {number} ({width}\u{d7}1080)"),
            dpi: 96,
            primary: number == 1,
            rect,
            work: rect,
        }
    }

    #[test]
    fn one_screen_keeps_one_starter_across_resolution_changes() {
        let mut c = Config::default();
        assert!(!c.ensure_layouts(&[]));
        assert!(c.ensure_layouts(&[display(1, 1920)]));
        assert!(!c.ensure_layouts(&[display(1, 1920)]));
        assert!(c.ensure_layouts(&[display(1, 2560)]));
        assert_eq!(c.layouts.len(), 1);
        assert_eq!(c.layouts[0].name, "Default");
        assert_eq!(c.layouts[0].zones.len(), 3);
        assert_eq!(
            c.monitor_layouts["DISPLAY1_1920x1080"],
            c.monitor_layouts["DISPLAY1_2560x1080"]
        );
    }

    #[test]
    fn additional_displays_keep_their_own_assignments_after_reconnecting() {
        let mut c = Config::default();
        c.ensure_layouts(&[display(1, 1920), display(2, 1920)]);
        let first = c.monitor_layouts["DISPLAY1_1920x1080"];
        let second = c.monitor_layouts["DISPLAY2_1920x1080"];
        assert_ne!(first, second);
        c.layouts.push(Layout::starter(3, "Work".into()));
        c.monitor_layouts.insert("DISPLAY1_1920x1080".into(), 3);
        c.ensure_layouts(&[display(1, 2560)]);
        assert_eq!(c.monitor_layouts["DISPLAY1_2560x1080"], 3);
        c.ensure_layouts(&[display(2, 2560), display(1, 2560)]);
        assert_eq!(c.monitor_layouts["DISPLAY2_2560x1080"], second);
        assert_eq!(c.layouts.len(), 3);
    }
}
