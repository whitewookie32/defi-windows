//! The settings window's form: reading values and writing only what changed.

use defi::config::{Config, EXAMPLE_CONFIG};
use defi::settings::{apply, describe, groups, set, values, FIELDS};

fn index(key: &str) -> usize {
    FIELDS.iter().position(|f| f.key == key).unwrap()
}

fn form(source: &str) -> Vec<String> {
    values(&Config::parse(source).unwrap(), source)
}

#[test]
fn an_unchanged_form_leaves_the_file_as_it_was() {
    let before = form(EXAMPLE_CONFIG);
    assert_eq!(apply(EXAMPLE_CONFIG, &before, &before).unwrap(), EXAMPLE_CONFIG);
}

#[test]
fn values_show_the_effective_settings() {
    let shown = form(EXAMPLE_CONFIG);
    assert_eq!(shown[index("mod")], "ctrl+alt");
    assert_eq!(shown[index("gaps")], "4");
    assert_eq!(shown[index("fill_single_window")], "true");
    assert_eq!(shown[index("preset_column_widths")], "0.33, 0.5, 0.66, 0.8");
    assert_eq!(shown[index("names")], "dev, web, dev-secondary, tools");
    assert_eq!(shown[index("floating_apps")], "Raycast.exe, Skry.exe, Scry.exe, Taskmgr.exe");
    assert_eq!(shown[index("keys")], "mod-d = diagnostic-mark");
}

#[test]
fn changed_fields_are_written_and_comments_kept() {
    let before = form(EXAMPLE_CONFIG);
    let mut after = before.clone();
    after[index("gaps")] = "12".into();
    after[index("fill_single_window")] = "false".into();
    after[index("cycle_wheel_modifier")] = "cmd+shift".into();
    after[index("preset_column_widths")] = "0.25, 0.5, 1".into();
    after[index("keys")] = "mod-d = diagnostic-mark\r\nmod-p = toggle-pause".into();
    let text = apply(EXAMPLE_CONFIG, &before, &after).unwrap();
    assert!(text.contains("# Dev"), "comments survive");
    let config = Config::parse(&text).unwrap();
    assert_eq!(config.layout.gaps, 12.0);
    assert!(!config.layout.fill_single_window);
    assert_eq!(config.input.cycle_wheel_modifier, "cmd+shift");
    assert_eq!(config.layout.preset_column_widths, vec![0.25, 0.5, 1.0]);
    assert!(config.bindings.iter().any(|b| b.accelerator == "mod-p" && b.command_text == "toggle-pause"));
    assert_eq!(config.rules.len(), Config::parse(EXAMPLE_CONFIG).unwrap().rules.len());
}

#[test]
fn an_empty_file_gets_only_the_changed_settings() {
    let before = form("");
    let mut after = before.clone();
    after[index("mod")] = "alt".into();
    after[index("focus_follows_mouse_delay_ms")] = "120".into();
    let text = apply("", &before, &after).unwrap();
    let config = Config::parse(&text).unwrap();
    assert_eq!(config.mod_value, "alt");
    assert_eq!(config.input.focus_follows_mouse_delay_ms, 120);
    assert!(!text.contains("[layout]"));
}

#[test]
fn invalid_input_is_refused_with_the_field_named() {
    let before = form("");
    let mut after = before.clone();
    after[index("gaps")] = "wide".into();
    assert!(apply("", &before, &after).unwrap_err().starts_with("Gap between windows"));
    let mut after = before.clone();
    after[index("default_column_width")] = "3".into();
    assert!(apply("", &before, &after).unwrap_err().contains("default_column_width"));
    let mut after = before.clone();
    after[index("keys")] = "mod-x = fly-away".into();
    assert!(apply("", &before, &after).is_err());
}

fn assign(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(id, value)| (id.to_string(), value.to_string())).collect()
}

#[test]
fn every_field_has_a_unique_id_and_help() {
    let ids: Vec<_> = FIELDS.iter().map(|f| f.id()).collect();
    for (i, id) in ids.iter().enumerate() {
        assert!(!ids[..i].contains(id), "{id} repeats");
    }
    assert!(ids.contains(&"layout.gaps".to_string()) && ids.contains(&"mod".to_string()) && ids.contains(&"keys".to_string()));
    assert!(FIELDS.iter().all(|f| !f.help.is_empty()));
    assert_eq!(groups(), ["General", "Layout", "Mouse", "Animation", "Workspaces", "Shortcuts"]);
}

#[test]
fn describe_lists_ids_kinds_and_values() {
    let config = Config::parse(EXAMPLE_CONFIG).unwrap();
    let json = describe(&config, EXAMPLE_CONFIG);
    let gaps = json["fields"].as_array().unwrap().iter().find(|f| f["id"] == "layout.gaps").unwrap();
    assert_eq!(gaps["kind"], "number");
    assert_eq!(gaps["value"], "4");
    let center = json["fields"].as_array().unwrap().iter().find(|f| f["id"] == "layout.center_focused_column").unwrap();
    assert_eq!(center["options"], serde_json::json!(["never", "always", "on-overflow"]));
    let floating = json["fields"].as_array().unwrap().iter().find(|f| f["id"] == "floating_apps").unwrap();
    assert_eq!(floating["kind"], "names");
    assert_eq!(floating["value"], "Raycast.exe, Skry.exe, Scry.exe, Taskmgr.exe");
}

#[test]
fn floating_apps_round_trip_preserves_comments_and_rules() {
    let source = r#"# Keep this note.
[layout]
gaps = 8
[[rules]]
app_id = "Code.exe"
window = "force-tiled"
"#;
    let config = Config::parse(source).unwrap();
    let before = values(&config, source);
    let mut after = before.clone();
    after[index("floating_apps")] = "Raycast.exe, Example.exe".into();

    let written = apply(source, &before, &after).unwrap();
    assert!(written.contains("# Keep this note."));
    assert!(written.contains("force-tiled"));
    let parsed = Config::parse(&written).unwrap();
    assert_eq!(parsed.floating_apps, vec!["Raycast.exe".to_string(), "Example.exe".to_string()]);
    assert_eq!(parsed.rules.len(), 1);

    let cli_text = set(&config, source, &assign(&[("floating_apps", "Another.exe, Last.exe")])).unwrap();
    let cli_config = Config::parse(&cli_text).unwrap();
    assert_eq!(cli_config.floating_apps, vec!["Another.exe".to_string(), "Last.exe".to_string()]);
    assert!(cli_text.contains("# Keep this note."));
    assert_eq!(cli_config.rules.len(), 1);
}

#[test]
fn set_writes_by_id_and_rejects_bad_input() {
    let config = Config::parse(EXAMPLE_CONFIG).unwrap();
    let text = set(&config, EXAMPLE_CONFIG, &assign(&[("layout.gaps", "16"), ("layout.fill_single_window", "off"), ("keys", "mod-d = diagnostic-mark;mod-p = toggle-pause")])).unwrap();
    let written = Config::parse(&text).unwrap();
    assert_eq!(written.layout.gaps, 16.0);
    assert!(!written.layout.fill_single_window);
    assert!(text.contains("\"mod-p\" = \"toggle-pause\"") || text.contains("mod-p = \"toggle-pause\""));

    assert!(set(&config, EXAMPLE_CONFIG, &assign(&[("layout.gapz", "1")])).unwrap_err().contains("layout.gaps"));
    assert!(set(&config, EXAMPLE_CONFIG, &assign(&[("animation.enabled", "maybe")])).is_err());
    assert!(set(&config, EXAMPLE_CONFIG, &assign(&[("layout.center_focused_column", "sometimes")])).is_err());
    assert!(set(&config, EXAMPLE_CONFIG, &assign(&[("layout.gaps", "wide")])).unwrap_err().contains("not a number"));
}
