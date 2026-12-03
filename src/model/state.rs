//! Display state model: a plain description of what the compositor reports, plus
//! the enum spellings `gdctl` uses on the command line.
//!
//! Everything here is serialisable so a state can be recorded to a fixture
//! (`gdctl-gui --record-state <path>`) and compared against without a session bus.

use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Viewport transform, `gdctl --transform`. The `dbus` numbers match
/// `MetaMonitorTransform`, which is what `GetCurrentState` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transform {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

impl Transform {
    pub const ALL: [Transform; 8] = [
        Transform::Normal,
        Transform::Rotate90,
        Transform::Rotate180,
        Transform::Rotate270,
        Transform::Flipped,
        Transform::Flipped90,
        Transform::Flipped180,
        Transform::Flipped270,
    ];

    /// Spelling accepted by `gdctl --transform`.
    pub fn cli(self) -> &'static str {
        match self {
            Transform::Normal => "normal",
            Transform::Rotate90 => "90",
            Transform::Rotate180 => "180",
            Transform::Rotate270 => "270",
            Transform::Flipped => "flipped",
            Transform::Flipped90 => "flipped-90",
            Transform::Flipped180 => "flipped-180",
            Transform::Flipped270 => "flipped-270",
        }
    }

    /// Label for the transform picker, in the order of [`Transform::ALL`].
    pub fn label(self) -> &'static str {
        match self {
            Transform::Normal => "Landscape",
            Transform::Rotate90 => "Portrait",
            Transform::Rotate180 => "Landscape, upside down",
            Transform::Rotate270 => "Portrait, flipped",
            Transform::Flipped => "Landscape, mirrored",
            Transform::Flipped90 => "Portrait, mirrored",
            Transform::Flipped180 => "Upside down, mirrored",
            Transform::Flipped270 => "Portrait, mirrored, flipped",
        }
    }

    pub fn dbus(self) -> u32 {
        match self {
            Transform::Normal => 0,
            Transform::Rotate90 => 1,
            Transform::Rotate180 => 2,
            Transform::Rotate270 => 3,
            Transform::Flipped => 4,
            Transform::Flipped90 => 5,
            Transform::Flipped180 => 7,
            Transform::Flipped270 => 6,
        }
    }

    pub fn from_dbus(value: u32) -> Transform {
        Transform::ALL
            .into_iter()
            .find(|t| t.dbus() == value)
            .unwrap_or(Transform::Normal)
    }

    /// Whether the transform swaps width and height, as mutter's
    /// `transform_size()` does.
    pub fn swaps_axes(self) -> bool {
        matches!(
            self,
            Transform::Rotate90
                | Transform::Rotate270
                | Transform::Flipped90
                | Transform::Flipped270
        )
    }
}

impl std::fmt::Display for Transform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.cli())
    }
}

impl FromStr for Transform {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Transform::ALL
            .into_iter()
            .find(|t| t.cli() == s)
            .ok_or_else(|| format!("Invalid transform {s}"))
    }
}

/// `gdctl --layout-mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LayoutMode {
    #[default]
    Logical,
    Physical,
}

impl LayoutMode {
    pub const ALL: [LayoutMode; 2] = [LayoutMode::Logical, LayoutMode::Physical];

    pub fn cli(self) -> &'static str {
        match self {
            LayoutMode::Logical => "logical",
            LayoutMode::Physical => "physical",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LayoutMode::Logical => "Logical (per-monitor scaling)",
            LayoutMode::Physical => "Physical (integer scaling, pixel grid)",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            LayoutMode::Logical => "Each screen can use its own fractional scale.",
            LayoutMode::Physical => "Whole-number scales only; the layout is in panel pixels.",
        }
    }

    pub fn dbus(self) -> u32 {
        match self {
            LayoutMode::Logical => 1,
            LayoutMode::Physical => 2,
        }
    }

    pub fn from_dbus(value: u32) -> LayoutMode {
        match value {
            2 => LayoutMode::Physical,
            _ => LayoutMode::Logical,
        }
    }
}

impl std::fmt::Display for LayoutMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.cli())
    }
}

impl FromStr for LayoutMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "logical" => Ok(LayoutMode::Logical),
            "physical" => Ok(LayoutMode::Physical),
            other => Err(format!("Invalid layout mode {other}")),
        }
    }
}

/// `gdctl --color-mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    Default,
    Bt2100,
    SdrNative,
}

impl ColorMode {
    pub fn cli(self) -> &'static str {
        match self {
            ColorMode::Default => "default",
            ColorMode::Bt2100 => "bt2100",
            ColorMode::SdrNative => "sdr-native",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Default => "Automatic",
            ColorMode::Bt2100 => "HDR (BT.2100)",
            ColorMode::SdrNative => "SDR native",
        }
    }

    pub fn from_dbus(value: u32) -> ColorMode {
        match value {
            1 => ColorMode::Bt2100,
            2 => ColorMode::SdrNative,
            _ => ColorMode::Default,
        }
    }
}

impl std::fmt::Display for ColorMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.cli())
    }
}

impl FromStr for ColorMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "default" => Ok(ColorMode::Default),
            "bt2100" => Ok(ColorMode::Bt2100),
            "sdr-native" => Ok(ColorMode::SdrNative),
            other => Err(format!("Invalid color mode {other}")),
        }
    }
}

/// `gdctl --rgb-range`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RgbRange {
    Auto,
    Full,
    Limited,
}

impl RgbRange {
    pub fn cli(self) -> &'static str {
        match self {
            RgbRange::Auto => "auto",
            RgbRange::Full => "full",
            RgbRange::Limited => "limited",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RgbRange::Auto => "Automatic",
            RgbRange::Full => "Full (0:255)",
            RgbRange::Limited => "Limited (16:235)",
        }
    }

    pub fn from_dbus(value: u32) -> RgbRange {
        match value {
            2 => RgbRange::Full,
            3 => RgbRange::Limited,
            _ => RgbRange::Auto,
        }
    }
}

impl std::fmt::Display for RgbRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.cli())
    }
}

impl FromStr for RgbRange {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "auto" => Ok(RgbRange::Auto),
            "full" => Ok(RgbRange::Full),
            "limited" => Ok(RgbRange::Limited),
            other => Err(format!("Invalid RGB range {other}")),
        }
    }
}

/// Refresh rate as it appears in mode names and labels: trailing zeros dropped,
/// so 120.000 reads "120" and 59.901 reads "59.901".
pub fn format_refresh(refresh: f64) -> String {
    let scaled = format!("{refresh:.3}");
    let trimmed = scaled.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

/// Where a monitor ended up in the current configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assignment {
    /// Member of logical monitor number `N` of the draft.
    Group(usize),
    /// Handed to a compositor client through `--for-lease-monitor`.
    Lease,
    /// Not driven at all.
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeInfo {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    pub preferred_scale: f64,
    pub supported_scales: Vec<f64>,
    pub is_current: bool,
    pub is_preferred: bool,
    /// The mode drives variable refresh rate (`refresh-rate-mode ⇒ variable`).
    pub vrr: bool,
}

impl ModeInfo {
    pub fn resolution(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn resolution_label(&self) -> String {
        format!("{}x{}", self.width, self.height)
    }

    pub fn refresh_label(&self) -> String {
        format_refresh(self.refresh)
    }

    pub fn summary(&self) -> String {
        format!(
            "{}x{} @ {} Hz{}",
            self.width,
            self.height,
            self.refresh_label(),
            if self.vrr { " (VRR)" } else { "" }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BacklightInfo {
    pub min: i32,
    pub max: i32,
    pub value: i32,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub connector: String,
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    pub display_name: String,
    pub is_builtin: bool,
    pub is_for_lease: bool,
    pub modes: Vec<ModeInfo>,
    pub color_mode: ColorMode,
    pub supported_color_modes: Vec<ColorMode>,
    pub rgb_range: RgbRange,
    pub min_refresh: Option<i32>,
    pub max_refresh: Option<i32>,
    pub backlight: Option<BacklightInfo>,
}

impl MonitorInfo {
    pub fn title(&self) -> String {
        if self.display_name.is_empty() {
            self.connector.clone()
        } else {
            self.display_name.clone()
        }
    }

    pub fn current_mode(&self) -> Option<&ModeInfo> {
        self.modes.iter().find(|m| m.is_current)
    }

    pub fn preferred_mode(&self) -> Option<&ModeInfo> {
        self.modes.iter().find(|m| m.is_preferred)
    }

    /// The mode a configuration would fall back to when nothing is specified,
    /// i.e. mutter's own current/preferred preference order.
    pub fn default_mode(&self) -> Option<&ModeInfo> {
        self.current_mode()
            .or_else(|| self.preferred_mode())
            .or_else(|| {
                self.modes
                    .iter()
                    .max_by_key(|m| (m.width, m.height, (m.refresh * 1000.0) as i64))
            })
    }

    pub fn mode(&self, name: &str) -> Option<&ModeInfo> {
        self.modes.iter().find(|m| m.name == name)
    }

    /// Modes at a given resolution, highest refresh first, VRR variant after its
    /// fixed-refresh sibling.
    pub fn modes_at(&self, resolution: (i32, i32)) -> Vec<&ModeInfo> {
        let mut modes: Vec<&ModeInfo> = self
            .modes
            .iter()
            .filter(|m| (m.width, m.height) == resolution)
            .collect();
        modes.sort_by(|a, b| {
            b.refresh
                .partial_cmp(&a.refresh)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.vrr.cmp(&b.vrr))
        });
        modes
    }

    pub fn resolutions(&self) -> Vec<(i32, i32)> {
        let mut seen: Vec<(i32, i32)> = Vec::new();
        for mode in &self.modes {
            let res = mode.resolution();
            if !seen.contains(&res) {
                seen.push(res);
            }
        }
        seen.sort_by_key(|mode| std::cmp::Reverse(mode.0 * mode.1));
        seen
    }

    pub fn supported_color_modes(&self) -> Vec<ColorMode> {
        let mut modes = vec![ColorMode::Default];
        for mode in &self.supported_color_modes {
            if *mode != ColorMode::Default && !modes.contains(mode) {
                modes.push(*mode);
            }
        }
        modes
    }

    pub fn hw_label(&self) -> String {
        match (&self.vendor, &self.product) {
            (Some(v), Some(p)) => format!("{v} {p}"),
            (Some(v), None) => v.clone(),
            (None, Some(p)) => p.clone(),
            (None, None) => String::new(),
        }
    }

    pub fn refresh_range_label(&self) -> String {
        match (self.min_refresh, self.max_refresh) {
            (Some(min), Some(max)) if max != min => format!("{min}\u{2013}{max} Hz"),
            (Some(min), _) => format!("{min} Hz minimum"),
            (None, Some(max)) => format!("{max} Hz maximum"),
            (None, None) => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogicalMonitorState {
    pub connectors: Vec<String>,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub transform: Transform,
    pub is_primary: bool,
}

/// Everything `gdctl` can act upon right now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayState {
    pub serial: u32,
    pub backlight_serial: u32,
    pub monitors: Vec<MonitorInfo>,
    pub logical_monitors: Vec<LogicalMonitorState>,
    pub layout_mode: LayoutMode,
    pub supports_layout_mode_change: bool,
    pub apply_allowed: bool,
    /// Set on an X11 (Xwayland) session, where mutter requires all logical
    /// monitors to share one scale (`GLOBAL_SCALE_REQUIRED`).
    pub session_is_x11: bool,
}

impl DisplayState {
    pub fn monitor(&self, connector: &str) -> Option<&MonitorInfo> {
        self.monitors.iter().find(|m| m.connector == connector)
    }

    pub fn group_of(&self, connector: &str) -> Option<usize> {
        self.logical_monitors
            .iter()
            .position(|lm| lm.connectors.iter().any(|c| c == connector))
    }

    /// Sorted key of the currently connected displays, used to match profiles.
    pub fn topology_key(&self) -> Vec<String> {
        let mut key: Vec<String> = self
            .monitors
            .iter()
            .map(|m| {
                let mode = m.current_mode().map(|m| m.name.clone()).unwrap_or_default();
                format!("{}|{mode}", m.connector)
            })
            .collect();
        key.sort();
        key
    }

    /// `gdctl show`-like summary, used by `--print-current` and the preview pane.
    pub fn summary(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let _ = writeln!(out, "Layout mode: {}", self.layout_mode);
        for (i, lm) in self.logical_monitors.iter().enumerate() {
            let mut names = Vec::new();
            let mut summary = String::new();
            for connector in &lm.connectors {
                names.push(connector.clone());
                if let Some(monitor) = self.monitor(connector) {
                    if let Some(mode) = monitor.current_mode() {
                        if summary.is_empty() {
                            summary = mode.summary();
                        }
                    }
                }
            }
            let _ = writeln!(
                out,
                "Logical monitor #{}: {}  {summary}  scale {}  {} at ({}, {}){}",
                i + 1,
                names.join(" + "),
                lm.scale,
                lm.transform,
                lm.x,
                lm.y,
                if lm.is_primary { "  primary" } else { "" }
            );
        }
        for monitor in &self.monitors {
            if self.group_of(&monitor.connector).is_none() {
                let state = if monitor.is_for_lease {
                    "leased"
                } else {
                    "off"
                };
                let _ = writeln!(out, "Monitor {}: {state}", monitor.connector);
            }
        }
        out
    }
}
