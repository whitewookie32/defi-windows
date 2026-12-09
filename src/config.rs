//! The TOML configuration, mirroring Defi's `config.example.toml` and
//! `CONFIGURATION.md`. Defaults and accepted ranges follow `ConfigModels.swift` and
//! `Config.swift`. On Windows the file lives at `%APPDATA%\defi\config.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::{Regex, RegexBuilder};
use serde::Deserialize;

use crate::commands::{parse_command, Command, WorkspaceTarget};
use crate::keys::{default_keys, hotkey_parts, merging_key_bindings, normalized_accelerator};
use crate::layout::{CenterFocusedColumn, LayoutSettings};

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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct RawConfig {
    #[serde(rename = "mod")]
    mod_value: Option<String>,
    show_cheatsheet_on_modifier_hold: Option<bool>,
    disabled_keys: Vec<String>,
    floating_apps: Option<Vec<String>>,
    keys: BTreeMap<String, String>,
    input: InputConfig,
    layout: LayoutConfig,
    animation: AnimationConfig,
    overview: OverviewConfig,
    decorations: DecorationsConfig,
    menu_bar: MenuBarConfig,
    workspaces: WorkspacesConfig,
    rules: Vec<Rule>,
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
    pub animation: AnimationConfig,
    pub overview: OverviewConfig,
    pub decorations: DecorationsConfig,
    pub menu_bar: MenuBarConfig,
    pub workspaces: WorkspacesConfig,
    pub rules: Vec<Rule>,
    rule_expressions: Vec<Option<Regex>>,
    pub bindings: Vec<Binding>,
}

impl Default for Config {
    fn default() -> Self {
        Config::from_raw(RawConfig::default()).expect("the built-in defaults are valid")
    }
}

impl Config {
    pub fn parse(source: &str) -> Result<Config, String> {
        let raw: RawConfig = toml::from_str(source).map_err(|error| format!("invalid TOML: {error}"))?;
        Config::from_raw(raw)
    }

    /// A missing file gives the built-in defaults, as in the original.
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(source) => Config::parse(&source),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(error) => Err(format!("cannot read {}: {error}", path.display())),
        }
    }

    /// `%APPDATA%\defi\config.toml`, or `~/.config/defi/config.toml` off Windows.
    pub fn default_path() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("defi").join("config.toml");
        }
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
        PathBuf::from(home).join(".config").join("defi").join("config.toml")
    }

    fn from_raw(mut raw: RawConfig) -> Result<Config, String> {
        if raw.workspaces.default_name.is_none() {
            raw.workspaces.default_name = raw.workspaces.names.first().cloned();
        }
        let mod_value = raw.mod_value.unwrap_or_else(|| DEFAULT_MOD.to_string());
        let mut config = Config {
            mod_value,
            show_cheatsheet_on_modifier_hold: raw.show_cheatsheet_on_modifier_hold.unwrap_or(true),
            disabled_keys: raw.disabled_keys,
            floating_apps: raw.floating_apps.unwrap_or_else(default_floating_apps),
            input: raw.input,
            layout: raw.layout,
            animation: raw.animation,
            overview: raw.overview,
            decorations: raw.decorations,
            menu_bar: raw.menu_bar,
            workspaces: raw.workspaces,
            rules: raw.rules,
            rule_expressions: Vec::new(),
            bindings: Vec::new(),
        };
        config.validate(&raw.keys)?;
        Ok(config)
    }

    fn validate(&mut self, key_overrides: &BTreeMap<String, String>) -> Result<(), String> {
        let invalid = |key: &str| Err(format!("invalid value: {key}"));
        let m = self.mod_value.clone();
        if normalized_accelerator("mod-a", &m).is_none() {
            return invalid("mod");
        }
        let input = &self.input;
        if !(0.0..=1.0).contains(&input.focus_follows_mouse_max_scroll_amount) {
            return invalid("input.focus_follows_mouse_max_scroll_amount");
        }
        if input.focus_follows_mouse_delay_ms > 1_000 {
            return invalid("input.focus_follows_mouse_delay_ms");
        }
        if !(2..=4).contains(&input.scroll_gesture_fingers) {
            return invalid("input.scroll_gesture_fingers");
        }
        if !(0.25..=4.0).contains(&input.scroll_gesture_speed) {
            return invalid("input.scroll_gesture_speed");
        }
        if self.cycle_wheel_modifiers().is_none() {
            return invalid("input.cycle_wheel_modifier");
        }
        let layout = &self.layout;
        if !(0.05..=1.0).contains(&layout.default_column_width) {
            return invalid("layout.default_column_width");
        }
        if layout.preset_column_widths.is_empty() || !layout.preset_column_widths.iter().all(|w| (0.05..=1.0).contains(w)) {
            return invalid("layout.preset_column_widths");
        }
        if layout.preset_window_heights.is_empty() || !layout.preset_window_heights.iter().all(|h| (0.05..=0.95).contains(h)) {
            return invalid("layout.preset_window_heights");
        }
        if !["never", "always", "on-overflow"].contains(&layout.center_focused_column.as_str()) {
            return invalid("layout.center_focused_column");
        }
        if !(0.0..=256.0).contains(&layout.gaps) {
            return invalid("layout.gaps");
        }
        for (key, value) in [
            ("outer_top_gap", layout.outer_top_gap),
            ("outer_right_gap", layout.outer_right_gap),
            ("outer_bottom_gap", layout.outer_bottom_gap),
            ("outer_left_gap", layout.outer_left_gap),
        ] {
            if value.is_some_and(|v| !(0.0..=256.0).contains(&v)) {
                return invalid(&format!("layout.{key}"));
            }
        }
        if !(0.0..=512.0).contains(&layout.reserved_top) {
            return invalid("layout.reserved_top");
        }
        if !(0.0..=512.0).contains(&layout.reserved_bottom) {
            return invalid("layout.reserved_bottom");
        }
        if !(100.0..=2_000.0).contains(&self.animation.stiffness) {
            return invalid("animation.stiffness");
        }
        if !(0.5..=1.0).contains(&self.animation.damping_ratio) {
            return invalid("animation.damping_ratio");
        }
        if !(0.0..=0.75).contains(&self.overview.zoom) {
            return invalid("overview.zoom");
        }
        if !(0.0..=64.0).contains(&self.overview.window_corner_radius) {
            return invalid("overview.window_corner_radius");
        }
        let borders = &self.decorations.borders;
        if !(0.0..=64.0).contains(&borders.width) {
            return invalid("decorations.borders.width");
        }
        if parse_border_color(&borders.color).is_none() {
            return invalid("decorations.borders.color");
        }
        if parse_border_color(&borders.inactive_color).is_none() {
            return invalid("decorations.borders.inactive_color");
        }
        if !["inside", "outside"].contains(&borders.placement.as_str()) {
            return invalid("decorations.borders.placement");
        }
        if !["name", "icon", "icon_and_name"].contains(&self.menu_bar.workspace_style.as_str()) {
            return invalid("menu_bar.workspace_style");
        }

        let workspaces = &self.workspaces;
        let mut unique = workspaces.names.clone();
        unique.sort();
        unique.dedup();
        if unique.len() != workspaces.names.len()
            || workspaces
                .names
                .iter()
                .any(|n| n.is_empty() || n.starts_with(DYNAMIC_WORKSPACE_PREFIX) || n.chars().any(char::is_whitespace))
        {
            return Err("workspace names must be unique, contain no whitespace, and not use Defi's reserved prefix".into());
        }
        let known = |name: &str| workspaces.names.iter().any(|n| n == name);
        if let Some(default) = &workspaces.default_name {
            if !known(default) {
                return Err(format!("unknown workspace: {default}"));
            }
        }
        for (name, icon) in &workspaces.icons {
            if !known(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if icon.is_empty() {
                return invalid(&format!("workspaces.icons.{name}"));
            }
        }
        for (name, monitor) in &workspaces.monitors {
            if !known(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if *monitor == 0 {
                return invalid(&format!("workspaces.monitors.{name}"));
            }
        }
        for (name, id) in &workspaces.monitor_ids {
            if !known(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if id.is_empty() || workspaces.monitors.contains_key(name) {
                return invalid(&format!("workspaces.monitor_ids.{name}"));
            }
        }

        // Key bindings: overrides must be well formed and distinct.
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for accelerator in key_overrides.keys() {
            let chord = normalized_accelerator(accelerator, &m).ok_or_else(|| format!("invalid value: keys.{accelerator}"))?;
            if let Some(existing) = seen.insert(chord, accelerator.clone()) {
                return Err(format!("conflicting key bindings: {existing} and {accelerator}"));
            }
        }
        let mut disabled = Vec::new();
        for accelerator in &self.disabled_keys {
            let chord =
                normalized_accelerator(accelerator, &m).ok_or_else(|| format!("invalid value: disabled_keys.{accelerator}"))?;
            if disabled.contains(&chord) {
                return Err(format!("invalid value: disabled_keys.{accelerator}"));
            }
            disabled.push(chord);
        }
        let mut defaults = default_keys(&self.workspaces.names, &m);
        defaults.retain(|accelerator, _| {
            normalized_accelerator(accelerator, &m).is_none_or(|chord| !disabled.contains(&chord))
        });
        let merged = merging_key_bindings(&defaults, key_overrides, &m);
        let mut bindings = Vec::new();
        for (accelerator, command_text) in merged {
            let chord = normalized_accelerator(&accelerator, &m).ok_or_else(|| format!("invalid value: keys.{accelerator}"))?;
            let command = parse_command(&command_text).map_err(|_| format!("invalid command: {command_text}"))?;
            let named = match &command {
                Command::FocusWorkspace(WorkspaceTarget::Named(name))
                | Command::MoveColumnToWorkspace(WorkspaceTarget::Named(name), _)
                | Command::MoveWindowToWorkspace(WorkspaceTarget::Named(name), _) => Some(name.clone()),
                _ => None,
            };
            if let Some(name) = named {
                if !known(&name) {
                    return Err(format!("unknown workspace: {name}"));
                }
            }
            bindings.push(Binding { accelerator, chord, command_text, command });
        }
        bindings.sort_by(|a, b| a.chord.cmp(&b.chord));

        let mut expressions = Vec::new();
        for rule in &self.rules {
            if rule.app_id.is_none() && rule.title.is_none() && rule.title_regex.is_none() && rule.role.is_none() {
                return Err("a rule needs at least one of app_id, title, title_regex, or role".into());
            }
            if rule.app_id.as_ref().is_some_and(|app_id| app_id.trim().is_empty()) {
                return invalid("rules.app_id");
            }
            if rule.initial_column_width.is_some_and(|w| !(0.05..=1.0).contains(&w)) {
                return invalid("rules.initial_column_width");
            }
            if let Some(workspace) = &rule.workspace {
                if !known(workspace) {
                    return Err(format!("unknown workspace: {workspace}"));
                }
            }
            if let Some(window) = &rule.window {
                if !["force-floating", "force-tiled"].contains(&window.as_str()) {
                    return invalid("rules.window");
                }
            }
            if let Some(monitor) = &rule.monitor {
                if monitor.is_empty() {
                    return invalid("rules.monitor");
                }
                if rule.workspace.is_some() {
                    return Err("invalid value: rules.monitor cannot be combined with rules.workspace".into());
                }
            }
            expressions.push(match &rule.title_regex {
                Some(pattern) => Some(
                    RegexBuilder::new(pattern)
                        .case_insensitive(true)
                        .build()
                        .map_err(|_| "invalid value: rules.title_regex".to_string())?,
                ),
                None => None,
            });
        }
        self.rule_expressions = expressions;
        self.bindings = bindings;
        Ok(())
    }

    /// Logical-pixel layout settings: inner gaps are half the configured gap on each
    /// side of a window, outer gaps the whole gap (`RuntimeState.swift`, borders aside).
    pub fn layout_settings(&self) -> LayoutSettings {
        let layout = &self.layout;
        let gaps = layout.gaps;
        LayoutSettings {
            default_column_width: layout.default_column_width,
            preset_column_widths: layout.preset_column_widths.clone(),
            preset_window_heights: layout.preset_window_heights.clone(),
            center_focused_column: match layout.center_focused_column.as_str() {
                "always" => CenterFocusedColumn::Always,
                "on-overflow" => CenterFocusedColumn::OnOverflow,
                _ => CenterFocusedColumn::Never,
            },
            always_center_single_column: layout.always_center_single_column,
            fill_single_window: layout.fill_single_window,
            inner_horizontal_gap: gaps / 2.0,
            inner_vertical_gap: gaps / 2.0,
            outer_top_gap: layout.outer_top_gap.unwrap_or(gaps),
            outer_right_gap: layout.outer_right_gap.unwrap_or(gaps),
            outer_bottom_gap: layout.outer_bottom_gap.unwrap_or(gaps),
            outer_left_gap: layout.outer_left_gap.unwrap_or(gaps),
        }
    }

    /// The `RegisterHotKey`-style modifier flags of `cycle_wheel_modifier`.
    pub fn cycle_wheel_modifiers(&self) -> Option<u32> {
        let chord = normalized_accelerator(&format!("{}-a", self.input.cycle_wheel_modifier), &self.mod_value)?;
        Some(hotkey_parts(&chord).0)
    }

    pub fn binding_for_chord(&self, chord: &str) -> Option<&Binding> {
        self.bindings.iter().find(|binding| binding.chord == chord)
    }

    /// Combines every matching rule in file order: the last workspace or monitor wins,
    /// the last `window`, `initial_column_width` and set `open_focused` win, and booleans
    /// combine with OR.
    pub fn decision(&self, app_id: &str, title: &str, role: &str) -> RuleDecision {
        // App defaults are the baseline. A matching explicit `window` rule below
        // overrides this, with the last matching rule retaining the existing behavior.
        let mut result = RuleDecision { floating: self.is_floating_app(app_id), ..RuleDecision::default() };
        for (rule, expression) in self.rules.iter().zip(&self.rule_expressions) {
            if !rule_matches(rule, expression.as_ref(), app_id, title, role) {
                continue;
            }
            if let Some(workspace) = &rule.workspace {
                result.workspace = Some(workspace.clone());
                result.monitor = None;
            }
            if let Some(monitor) = &rule.monitor {
                result.monitor = Some(monitor.clone());
                result.workspace = None;
            }
            if rule.open_focused.is_some() {
                result.open_focused = rule.open_focused;
            }
            if rule.initial_column_width.is_some() {
                result.initial_column_width = rule.initial_column_width;
            }
            result.follow_focus |= rule.follow_focus;
            if let Some(window) = &rule.window {
                result.floating = window == "force-floating";
                result.force_tiling = window == "force-tiled";
                result.window_override = Some(result.floating);
            }
            result.intrinsic_size |= rule.intrinsic_size;
            result.include_initial_width_in_cycle |= rule.include_initial_width_in_cycle;
        }
        result
    }

    /// Whether `app_id` is configured as a default floating app. App IDs are executable
    /// names on Windows; compare case-insensitively and accept a full path from callers.
    pub fn is_floating_app(&self, app_id: &str) -> bool {
        let actual = app_id.rsplit(['\\', '/']).next().unwrap_or(app_id);
        !actual.is_empty()
            && self.floating_apps.iter().any(|name| {
                let configured = name.rsplit(['\\', '/']).next().unwrap_or(name);
                !configured.is_empty() && configured.eq_ignore_ascii_case(actual)
            })
    }
}

fn default_floating_apps() -> Vec<String> {
    ["Raycast.exe", "Skry.exe", "Scry.exe", "Taskmgr.exe"].into_iter().map(str::to_string).collect()
}

fn rule_matches(rule: &Rule, expression: Option<&Regex>, app_id: &str, title: &str, role: &str) -> bool {
    if let Some(candidate) = &rule.app_id {
        let candidate = candidate.to_lowercase();
        let actual = app_id.to_lowercase();
        // Protected processes may not expose their executable name. Do not let an
        // empty result match a rule through suffix handling.
        if actual.trim().is_empty() {
            return false;
        }
        let trimmed = |s: &str| s.strip_suffix(".exe").unwrap_or(s).to_string();
        let (candidate_bare, actual_bare) = (trimmed(&candidate), trimmed(&actual));
        let matches = |a: &str, c: &str| a == c || a.ends_with(c);
        if !(matches(&actual, &candidate) || matches(&actual_bare, &candidate_bare)) {
            return false;
        }
    }
    if let Some(fragment) = &rule.title {
        if !title.to_lowercase().contains(&fragment.to_lowercase()) {
            return false;
        }
    }
    if rule.title_regex.is_some() && !expression.is_some_and(|re| re.is_match(title)) {
        return false;
    }
    if let Some(expected) = &rule.role {
        if expected != role {
            return false;
        }
    }
    rule.app_id.is_some() || rule.title.is_some() || rule.title_regex.is_some() || rule.role.is_some()
}

/// `#AARRGGBB` or `0xAARRGGBB`.
pub fn parse_border_color(value: &str) -> Option<u32> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .or_else(|| value.strip_prefix('#'))?;
    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

/// The commented starting config `--print-default-config` writes, mirroring the
/// original's `config.example.toml` with Windows app names.
pub const EXAMPLE_CONFIG: &str = include_str!("../config.example.toml");
