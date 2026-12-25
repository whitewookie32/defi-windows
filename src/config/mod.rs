//! The TOML configuration, mirroring Defi's `config.example.toml` and
//! `CONFIGURATION.md`. Defaults and accepted ranges follow `ConfigModels.swift` and
//! `Config.swift`. On Windows the file lives at `%APPDATA%\defi\config.toml`.

mod rules;
mod schema;
mod validate;

use std::path::{Path, PathBuf};

use crate::keys::{hotkey_parts, normalized_accelerator};
use crate::layout::{CenterFocusedColumn, LayoutSettings};

pub use validate::parse_border_color;
pub use schema::{
    AnimationConfig, Binding, BordersConfig, Config, DecorationsConfig, InputConfig, LayoutConfig, MenuBarConfig,
    OverviewConfig, Rule, RuleDecision, WorkspacesConfig, DEFAULT_MOD, DYNAMIC_WORKSPACE_PREFIX,
};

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
}

/// The commented starting config `--print-default-config` writes, mirroring the
/// original's `config.example.toml` with Windows app names.
pub const EXAMPLE_CONFIG: &str = include_str!("../../config.example.toml");
