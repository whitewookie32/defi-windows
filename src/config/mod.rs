//! The TOML configuration, mirroring Defi's `config.example.toml` and
//! `CONFIGURATION.md`. Defaults and accepted ranges follow `ConfigModels.swift` and
//! `Config.swift`. On Windows the file lives at `%APPDATA%\defi\config.toml`.

mod rules;
mod schema;
pub mod store;
mod validate;

use std::path::{Path, PathBuf};

use crate::keys::{hotkey_parts, normalized_accelerator};
use crate::layout::{CenterFocusedColumn, LayoutSettings};

pub use validate::parse_border_color;
pub use schema::{
    AnimationConfig, Binding, BordersConfig, Config, DecorationsConfig, DisplayLayoutConfig,
    InputConfig, LayoutConfig, MenuBarConfig, OverviewConfig, RailConfig, Rule, RuleDecision,
    SavedLayoutConfig, WorkspacesConfig, DEFAULT_MOD, DYNAMIC_WORKSPACE_PREFIX,
};

pub(super) fn normalize_display_name(name: &str) -> String {
    let trimmed = name.trim();
    trimmed.strip_prefix(r"\\.\").unwrap_or(trimmed).to_ascii_uppercase()
}

pub(super) fn normalize_setup_key(setup: &str) -> String {
    display_setup_key_from_names(setup.split('+'))
}

/// Canonical display-setup key: sorted normalized monitor names joined by `+`
/// (for example `"DISPLAY1"` or `"DISPLAY1+DISPLAY2"`).
pub fn display_setup_key_from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut normalized: Vec<String> = names
        .into_iter()
        .map(normalize_display_name)
        .filter(|name| !name.is_empty())
        .collect();
    normalized.sort();
    normalized.join("+")
}

fn find_display_layout<'a>(
    displays: &'a std::collections::BTreeMap<String, DisplayLayoutConfig>,
    display_name: &str,
) -> Option<&'a DisplayLayoutConfig> {
    let target = normalize_display_name(display_name);
    if target.is_empty() {
        return None;
    }
    displays.iter().find(|(key, _)| normalize_display_name(key) == target).map(|(_, cfg)| cfg)
}

use rules::default_floating_apps;
use schema::RawConfig;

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
        store::read_source(path).and_then(|source| Config::parse(&source))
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
            displays: raw.displays,
            saved_layouts: raw.saved_layouts,
            animation: raw.animation,
            overview: raw.overview,
            decorations: raw.decorations,
            menu_bar: raw.menu_bar,
            rail: raw.rail,
            workspaces: raw.workspaces,
            rules: raw.rules,
            rule_expressions: Vec::new(),
            bindings: Vec::new(),
        };
        config.validate(&raw.keys)?;
        Ok(config)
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
            display_fill_percent: layout.fill_percent,
            two_window_split: layout.two_window_split,
            three_window_center: layout.three_window_center,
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

    pub(crate) fn find_saved_layout(&self, setup: &str, active_name: Option<&str>) -> Option<&SavedLayoutConfig> {
        let target_setup = normalize_setup_key(setup);
        if target_setup.is_empty() {
            return None;
        }
        let target_count = target_setup.split('+').count();
        let matches_name = |layout: &&SavedLayoutConfig, name: &str| {
            layout.name.trim().eq_ignore_ascii_case(name.trim())
        };
        let is_exact = |layout: &&SavedLayoutConfig| normalize_setup_key(&layout.setup) == target_setup;
        let is_same_count = |layout: &&SavedLayoutConfig| {
            let key = normalize_setup_key(&layout.setup);
            !key.is_empty() && key.split('+').count() == target_count
        };
        if let Some(name) = active_name {
            return self
                .saved_layouts
                .iter()
                .find(|l| is_exact(l) && matches_name(l, name))
                .or_else(|| self.saved_layouts.iter().find(|l| is_same_count(l) && matches_name(l, name)));
        }
        self.saved_layouts
            .iter()
            .find(|l| l.active && is_exact(l))
            .or_else(|| self.saved_layouts.iter().find(|l| l.active && is_same_count(l)))
    }

    pub(crate) fn resolve_display_layout(
        &self,
        setup: &str,
        active_name: Option<&str>,
        display_name: &str,
    ) -> (f64, f64, f64) {
        let saved = self
            .find_saved_layout(setup, active_name)
            .and_then(|layout| find_display_layout(&layout.displays, display_name));
        let display = find_display_layout(&self.displays, display_name);
        let fill_percent = saved
            .and_then(|c| c.fill_percent)
            .or_else(|| display.and_then(|c| c.fill_percent))
            .unwrap_or(self.layout.fill_percent);
        let two_window_split = saved
            .and_then(|c| c.two_window_split)
            .or_else(|| display.and_then(|c| c.two_window_split))
            .unwrap_or(self.layout.two_window_split);
        let three_window_center = saved
            .and_then(|c| c.three_window_center)
            .or_else(|| display.and_then(|c| c.three_window_center))
            .unwrap_or(self.layout.three_window_center);
        (fill_percent, two_window_split, three_window_center)
    }

    /// Resolves `(fill_percent, two_window_split, three_window_center)` from:
    /// active **Saved Layout** for `setup` (exact match, else fallback by monitor count)
    /// -> `[displays.<name>]` (case-insensitive) -> `[layout]` defaults.
    pub fn effective_display_layout(&self, setup: &str, display_name: &str) -> (f64, f64, f64) {
        self.resolve_display_layout(setup, None, display_name)
    }
}

/// The commented starting config `--print-default-config` writes, mirroring the
/// original's `config.example.toml` with Windows app names.
pub const EXAMPLE_CONFIG: &str = include_str!("../../config.example.toml");
