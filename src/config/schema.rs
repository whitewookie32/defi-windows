use std::collections::BTreeMap;

use regex::Regex;
use serde::Deserialize;

use crate::commands::Command;

pub const DEFAULT_MOD: &str = "ctrl+alt";
/// Prefix of workspaces Defi creates on its own; configured names cannot use it.
pub const DYNAMIC_WORKSPACE_PREFIX: &str = "~";

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct InputConfig {
    pub focus_follows_mouse: bool,
    pub focus_follows_mouse_max_scroll_amount: f64,
    pub focus_follows_mouse_delay_ms: u32,
    pub mouse_follows_focus: bool,
    pub scroll_gestures: bool,
    pub scroll_gesture_modifier: Option<String>,
    pub scroll_gesture_fingers: u32,
    pub scroll_gesture_speed: f64,
    pub scroll_gesture_snap: bool,
    /// Turning the mouse wheel while holding `cycle_wheel_modifier` cycles through the
    /// windows of the desktop under the pointer.
    pub cycle_wheel: bool,
    /// Modifiers such as `mod`, `alt` or `cmd+shift`.
    pub cycle_wheel_modifier: String,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            focus_follows_mouse: false,
            focus_follows_mouse_max_scroll_amount: 0.0,
            focus_follows_mouse_delay_ms: 50,
            mouse_follows_focus: false,
            scroll_gestures: false,
            scroll_gesture_modifier: None,
            scroll_gesture_fingers: 2,
            scroll_gesture_speed: 1.0,
            scroll_gesture_snap: true,
            cycle_wheel: true,
            cycle_wheel_modifier: "mod".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayoutConfig {
    pub default_column_width: f64,
    pub preset_column_widths: Vec<f64>,
    pub preset_window_heights: Vec<f64>,
    pub center_focused_column: String,
    pub always_center_single_column: bool,
    /// A lone window fills the screen until a second one opens beside it.
    pub fill_single_window: bool,
    /// Percentage of a monitor's usable width allocated to two or more columns.
    pub fill_percent: f64,
    /// Share of the strip given to the first of two automatic columns.
    pub two_window_split: f64,
    /// Share of the strip given to the center of three automatic columns.
    pub three_window_center: f64,
    /// Swap a newly focused tiled window into the largest active auto-split section.
    pub focus_to_largest: bool,
    pub gaps: f64,
    pub outer_top_gap: Option<f64>,
    pub outer_right_gap: Option<f64>,
    pub outer_bottom_gap: Option<f64>,
    pub outer_left_gap: Option<f64>,
    pub reserved_top: f64,
    pub reserved_bottom: f64,
    /// Keep each monitor's windows on that monitor: partly scrolled columns are trimmed
    /// at a shared edge, and parked windows never wait on a neighbouring monitor.
    pub contain_to_monitor: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            default_column_width: 0.80,
            preset_column_widths: vec![0.33, 0.50, 0.66, 0.80],
            preset_window_heights: vec![0.33, 0.50, 0.66],
            center_focused_column: "never".into(),
            always_center_single_column: false,
            fill_single_window: true,
            fill_percent: 100.0,
            two_window_split: 0.50,
            three_window_center: 0.60,
            focus_to_largest: true,
            gaps: 8.0,
            outer_top_gap: None,
            outer_right_gap: None,
            outer_bottom_gap: None,
            outer_left_gap: None,
            reserved_top: 0.0,
            reserved_bottom: 0.0,
            contain_to_monitor: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct AnimationConfig {
    pub enabled: bool,
    /// Spring stiffness for a unit mass: higher moves faster.
    pub stiffness: f64,
    /// 1 is critically damped; below 1 the motion arrives sooner and overshoots slightly.
    pub damping_ratio: f64,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self { enabled: true, stiffness: 800.0, damping_ratio: 0.9 }
    }
}

/// Accepted for compatibility with macOS configs; the Overview is not ported.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverviewConfig {
    pub zoom: f64,
    pub window_previews: bool,
    pub window_corner_radius: f64,
}

impl Default for OverviewConfig {
    fn default() -> Self {
        Self { zoom: 0.5, window_previews: true, window_corner_radius: 12.0 }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct DecorationsConfig {
    pub borders: BordersConfig,
}

/// Accepted for compatibility; the colours also tint the `--screenshot` preview.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct BordersConfig {
    pub enabled: bool,
    pub width: f64,
    pub color: String,
    pub inactive_enabled: bool,
    pub inactive_color: String,
    pub capture_enabled: bool,
    pub placement: String,
}

impl Default for BordersConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            width: 4.0,
            color: "#FFC099FF".into(),
            inactive_enabled: false,
            inactive_color: "#66C099FF".into(),
            capture_enabled: false,
            placement: "outside".into(),
        }
    }
}

/// Accepted for compatibility; on Windows the tray icon plays the menu bar item's part.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct MenuBarConfig {
    pub enabled: bool,
    pub workspace_style: String,
}

impl Default for MenuBarConfig {
    fn default() -> Self {
        Self { enabled: true, workspace_style: "name".into() }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct RailConfig {
    pub enabled: bool,
    pub edge: String,
}

impl Default for RailConfig {
    fn default() -> Self {
        Self { enabled: true, edge: "left".into() }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorkspacesConfig {
    pub names: Vec<String>,
    pub icons: BTreeMap<String, String>,
    #[serde(rename = "default")]
    pub default_name: Option<String>,
    /// Workspace name to 1-based monitor position, left to right.
    pub monitors: BTreeMap<String, usize>,
    /// Workspace name to a Windows display device name such as `\\.\DISPLAY2`.
    pub monitor_ids: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rule {
    /// Executable name (`Code.exe` or `code`), case-insensitive; full-path app IDs may
    /// match a configured executable suffix.
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub title_regex: Option<String>,
    /// The window class name, the Windows counterpart of an Accessibility role.
    pub role: Option<String>,
    pub workspace: Option<String>,
    pub monitor: Option<String>,
    pub follow_focus: bool,
    pub open_focused: Option<bool>,
    pub window: Option<String>,
    pub intrinsic_size: bool,
    pub initial_column_width: Option<f64>,
    pub include_initial_width_in_cycle: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleDecision {
    pub workspace: Option<String>,
    pub monitor: Option<String>,
    pub follow_focus: bool,
    pub open_focused: Option<bool>,
    pub floating: bool,
    pub force_tiling: bool,
    /// The final matching explicit `window` rule: true forces floating, false forces tiled.
    pub window_override: Option<bool>,
    pub intrinsic_size: bool,
    pub initial_column_width: Option<f64>,
    pub include_initial_width_in_cycle: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct DisplayLayoutConfig {
    pub fill_percent: Option<f64>,
    pub two_window_split: Option<f64>,
    pub three_window_center: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SavedLayoutConfig {
    pub name: String,
    pub setup: String,
    pub active: bool,
    pub displays: BTreeMap<String, DisplayLayoutConfig>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct RawConfig {
    #[serde(rename = "mod")]
    pub mod_value: Option<String>,
    pub show_cheatsheet_on_modifier_hold: Option<bool>,
    pub disabled_keys: Vec<String>,
    pub floating_apps: Option<Vec<String>>,
    pub keys: BTreeMap<String, String>,
    pub input: InputConfig,
    pub layout: LayoutConfig,
    pub displays: BTreeMap<String, DisplayLayoutConfig>,
    pub saved_layouts: Vec<SavedLayoutConfig>,
    pub animation: AnimationConfig,
    pub overview: OverviewConfig,
    pub decorations: DecorationsConfig,
    pub menu_bar: MenuBarConfig,
    pub rail: RailConfig,
    pub workspaces: WorkspacesConfig,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug)]
pub struct Binding {
    /// As written in the config or the defaults, such as `mod-shift-left`.
    pub accelerator: String,
    /// Sorted modifiers and key, such as `alt-ctrl-shift-left`.
    pub chord: String,
    pub command_text: String,
    pub command: Command,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mod_value: String,
    pub show_cheatsheet_on_modifier_hold: bool,
    pub disabled_keys: Vec<String>,
    /// Executable names that should start as floating windows.
    pub floating_apps: Vec<String>,
    pub input: InputConfig,
    pub layout: LayoutConfig,
    pub displays: BTreeMap<String, DisplayLayoutConfig>,
    pub saved_layouts: Vec<SavedLayoutConfig>,
    pub animation: AnimationConfig,
    pub overview: OverviewConfig,
    pub decorations: DecorationsConfig,
    pub menu_bar: MenuBarConfig,
    pub rail: RailConfig,
    pub workspaces: WorkspacesConfig,
    pub rules: Vec<Rule>,
    pub(super) rule_expressions: Vec<Option<Regex>>,
    pub bindings: Vec<Binding>,
}
