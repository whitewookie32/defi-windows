use regex::Regex;

use crate::classify::{executable_name, same_executable_name};

use super::schema::{Config, Rule, RuleDecision};

impl Config {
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
        !executable_name(app_id).is_empty()
            && self.floating_apps.iter().any(|name| same_executable_name(name, app_id))
    }
}

pub(super) fn default_floating_apps() -> Vec<String> {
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
