use std::collections::{BTreeMap, HashSet};
use std::ops::RangeInclusive;

use regex::{Regex, RegexBuilder};

use crate::commands::{parse_command, Command, WorkspaceTarget};
use crate::keys::{default_keys, merging_key_bindings, normalized_accelerator};

use super::schema::{Binding, Config, DisplayLayoutConfig, DYNAMIC_WORKSPACE_PREFIX};
use super::{
    normalize_display_name, normalize_setup_key, FILL_PERCENT_RANGE, THREE_WINDOW_CENTER_RANGE,
    TWO_WINDOW_SPLIT_RANGE,
};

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

fn invalid<T>(key: &str) -> Result<T, String> {
    Err(format!("invalid value: {key}"))
}

fn check_range<T: PartialOrd>(value: &T, range: RangeInclusive<T>, key: &str) -> Result<(), String> {
    if range.contains(value) {
        Ok(())
    } else {
        invalid(key)
    }
}

impl Config {
    pub(super) fn validate(&mut self, key_overrides: &BTreeMap<String, String>) -> Result<(), String> {
        self.validate_scalars()?;
        self.validate_display_layouts()?;
        self.validate_workspaces()?;
        self.bindings = self.validate_bindings(key_overrides)?;
        self.rule_expressions = self.validate_rules()?;
        Ok(())
    }

    fn validate_scalars(&self) -> Result<(), String> {
        if normalized_accelerator("mod-a", &self.mod_value).is_none() {
            return invalid("mod");
        }
        let input = &self.input;
        check_range(&input.focus_follows_mouse_max_scroll_amount, 0.0..=1.0, "input.focus_follows_mouse_max_scroll_amount")?;
        if input.focus_follows_mouse_delay_ms > 1_000 {
            return invalid("input.focus_follows_mouse_delay_ms");
        }
        check_range(&input.scroll_gesture_fingers, 2..=4, "input.scroll_gesture_fingers")?;
        check_range(&input.scroll_gesture_speed, 0.25..=4.0, "input.scroll_gesture_speed")?;
        if self.cycle_wheel_modifiers().is_none() {
            return invalid("input.cycle_wheel_modifier");
        }

        let layout = &self.layout;
        check_range(&layout.default_column_width, 0.05..=1.0, "layout.default_column_width")?;
        if layout.preset_column_widths.is_empty() || !layout.preset_column_widths.iter().all(|w| (0.05..=1.0).contains(w)) {
            return invalid("layout.preset_column_widths");
        }
        if layout.preset_window_heights.is_empty() || !layout.preset_window_heights.iter().all(|h| (0.05..=0.95).contains(h)) {
            return invalid("layout.preset_window_heights");
        }
        if !["never", "always", "on-overflow"].contains(&layout.center_focused_column.as_str()) {
            return invalid("layout.center_focused_column");
        }
        check_range(&layout.fill_percent, FILL_PERCENT_RANGE, "layout.fill_percent")?;
        check_range(&layout.two_window_split, TWO_WINDOW_SPLIT_RANGE, "layout.two_window_split")?;
        check_range(&layout.three_window_center, THREE_WINDOW_CENTER_RANGE, "layout.three_window_center")?;
        check_range(&layout.gaps, 0.0..=256.0, "layout.gaps")?;
        for (key, value) in [
            ("layout.outer_top_gap", layout.outer_top_gap),
            ("layout.outer_right_gap", layout.outer_right_gap),
            ("layout.outer_bottom_gap", layout.outer_bottom_gap),
            ("layout.outer_left_gap", layout.outer_left_gap),
        ] {
            if let Some(value) = value {
                check_range(&value, 0.0..=256.0, key)?;
            }
        }
        check_range(&layout.reserved_top, 0.0..=512.0, "layout.reserved_top")?;
        check_range(&layout.reserved_bottom, 0.0..=512.0, "layout.reserved_bottom")?;

        check_range(&self.animation.stiffness, 100.0..=2_000.0, "animation.stiffness")?;
        check_range(&self.animation.damping_ratio, 0.5..=1.0, "animation.damping_ratio")?;
        check_range(&self.overview.zoom, 0.0..=0.75, "overview.zoom")?;
        check_range(&self.overview.window_corner_radius, 0.0..=64.0, "overview.window_corner_radius")?;

        let borders = &self.decorations.borders;
        check_range(&borders.width, 0.0..=64.0, "decorations.borders.width")?;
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
        if !["left", "right"].contains(&self.rail.edge.as_str()) {
            return invalid("rail.edge");
        }
        Ok(())
    }

    fn validate_display_layouts(&self) -> Result<(), String> {
        let mut seen_display_keys = HashSet::new();
        for (name, cfg) in &self.displays {
            let norm = normalize_display_name(name);
            if norm.is_empty() {
                return invalid("displays");
            }
            if !seen_display_keys.insert(norm) {
                return Err(format!("duplicate display layout: {name}"));
            }
            validate_display_layout(&format!("displays.{name}"), cfg)?;
        }
        let mut seen_layouts = HashSet::new();
        let mut active_setups = HashSet::new();
        for layout in &self.saved_layouts {
            let name = layout.name.trim();
            if name.is_empty() {
                return invalid("saved_layouts.name");
            }
            if layout.setup.trim().is_empty() {
                return invalid("saved_layouts.setup");
            }
            let mut seen_setup_displays = HashSet::new();
            for token in layout.setup.split('+') {
                let norm = normalize_display_name(token);
                if norm.is_empty() || !seen_setup_displays.insert(norm) {
                    return invalid("saved_layouts.setup");
                }
            }
            let setup = normalize_setup_key(&layout.setup);
            if !seen_layouts.insert((setup.clone(), name.to_ascii_lowercase())) {
                return Err(format!("duplicate saved layout: {name} for setup {setup}"));
            }
            if layout.active && !active_setups.insert(setup.clone()) {
                return Err(format!("multiple active saved layouts for setup {setup}"));
            }
            let mut seen_saved_displays = HashSet::new();
            for (display_name, cfg) in &layout.displays {
                let norm = normalize_display_name(display_name);
                if norm.is_empty() {
                    return invalid(&format!("saved_layouts.{name}.displays"));
                }
                if !seen_saved_displays.insert(norm) {
                    return Err(format!("duplicate display layout in saved layout {name}: {display_name}"));
                }
                validate_display_layout(&format!("saved_layouts.{name}.displays.{display_name}"), cfg)?;
            }
        }
        Ok(())
    }

    fn has_workspace(&self, name: &str) -> bool {
        self.workspaces.names.iter().any(|n| n == name)
    }

    fn validate_workspaces(&self) -> Result<(), String> {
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
        if let Some(default) = &workspaces.default_name {
            if !self.has_workspace(default) {
                return Err(format!("unknown workspace: {default}"));
            }
        }
        for (name, icon) in &workspaces.icons {
            if !self.has_workspace(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if icon.is_empty() {
                return invalid(&format!("workspaces.icons.{name}"));
            }
        }
        for (name, monitor) in &workspaces.monitors {
            if !self.has_workspace(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if *monitor == 0 {
                return invalid(&format!("workspaces.monitors.{name}"));
            }
        }
        for (name, id) in &workspaces.monitor_ids {
            if !self.has_workspace(name) {
                return Err(format!("unknown workspace: {name}"));
            }
            if id.is_empty() || workspaces.monitors.contains_key(name) {
                return invalid(&format!("workspaces.monitor_ids.{name}"));
            }
        }
        Ok(())
    }

    fn validate_bindings(&self, key_overrides: &BTreeMap<String, String>) -> Result<Vec<Binding>, String> {
        let m = &self.mod_value;
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for accelerator in key_overrides.keys() {
            let chord = normalized_accelerator(accelerator, m).ok_or_else(|| format!("invalid value: keys.{accelerator}"))?;
            if let Some(existing) = seen.insert(chord, accelerator.clone()) {
                return Err(format!("conflicting key bindings: {existing} and {accelerator}"));
            }
        }
        let mut disabled = Vec::new();
        for accelerator in &self.disabled_keys {
            let chord =
                normalized_accelerator(accelerator, m).ok_or_else(|| format!("invalid value: disabled_keys.{accelerator}"))?;
            if disabled.contains(&chord) {
                return Err(format!("invalid value: disabled_keys.{accelerator}"));
            }
            disabled.push(chord);
        }
        let mut defaults = default_keys(&self.workspaces.names, m);
        defaults.retain(|accelerator, _| {
            normalized_accelerator(accelerator, m).is_none_or(|chord| !disabled.contains(&chord))
        });
        let merged = merging_key_bindings(&defaults, key_overrides, m);
        let mut bindings = Vec::new();
        for (accelerator, command_text) in merged {
            let chord = normalized_accelerator(&accelerator, m).ok_or_else(|| format!("invalid value: keys.{accelerator}"))?;
            let command = parse_command(&command_text).map_err(|_| format!("invalid command: {command_text}"))?;
            let named = match &command {
                Command::FocusWorkspace(WorkspaceTarget::Named(name))
                | Command::MoveColumnToWorkspace(WorkspaceTarget::Named(name), _)
                | Command::MoveWindowToWorkspace(WorkspaceTarget::Named(name), _) => Some(name.clone()),
                _ => None,
            };
            if let Some(name) = named {
                if !self.has_workspace(&name) {
                    return Err(format!("unknown workspace: {name}"));
                }
            }
            bindings.push(Binding { accelerator, chord, command_text, command });
        }
        bindings.sort_by(|a, b| a.chord.cmp(&b.chord));
        Ok(bindings)
    }

    fn validate_rules(&self) -> Result<Vec<Option<Regex>>, String> {
        let mut expressions = Vec::with_capacity(self.rules.len());
        for rule in &self.rules {
            if rule.app_id.is_none() && rule.title.is_none() && rule.title_regex.is_none() && rule.role.is_none() {
                return Err("a rule needs at least one of app_id, title, title_regex, or role".into());
            }
            if rule.app_id.as_ref().is_some_and(|app_id| app_id.trim().is_empty()) {
                return invalid("rules.app_id");
            }
            if let Some(width) = rule.initial_column_width {
                check_range(&width, 0.05..=1.0, "rules.initial_column_width")?;
            }
            if let Some(workspace) = &rule.workspace {
                if !self.has_workspace(workspace) {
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
        Ok(expressions)
    }
}

fn validate_display_layout(prefix: &str, cfg: &DisplayLayoutConfig) -> Result<(), String> {
    if let Some(fill_percent) = cfg.fill_percent {
        check_range(&fill_percent, FILL_PERCENT_RANGE, &format!("{prefix}.fill_percent"))?;
    }
    if let Some(two_window_split) = cfg.two_window_split {
        check_range(&two_window_split, TWO_WINDOW_SPLIT_RANGE, &format!("{prefix}.two_window_split"))?;
    }
    if let Some(three_window_center) = cfg.three_window_center {
        check_range(&three_window_center, THREE_WINDOW_CENTER_RANGE, &format!("{prefix}.three_window_center"))?;
    }
    Ok(())
}
