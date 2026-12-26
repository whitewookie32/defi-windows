//! The settings window's form: reading values and writing only what changed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use defi::config::{store, Config, EXAMPLE_CONFIG};
use defi::settings::{apply, describe, groups, set, values, FIELDS};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "defi-settings-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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

#[test]
fn apply_rejects_invalid_toggle_values() {
    let before = form("");
    for bad in ["maybe", "yes", "off", "1", ""] {
        let mut after = before.clone();
        after[index("fill_single_window")] = bad.into();
        let error = apply("", &before, &after).unwrap_err();
        assert!(error.contains("A lone window fills the screen"), "{bad:?} gave {error:?}");
        assert!(error.contains("true or false"), "{bad:?} gave {error:?}");
    }
}

#[test]
fn store_read_and_load_handle_missing_files_and_real_io_errors() {
    let dir = TempDir::new("read");
    let missing = dir.path("missing.toml");
    assert_eq!(store::read_source(&missing).unwrap(), "");
    let (config, source) = store::load_with_source(&missing).unwrap();
    assert_eq!(source, "");
    assert_eq!(config.mod_value, Config::default().mod_value);

    let read_err = store::read_source(&dir.0).unwrap_err();
    assert!(read_err.contains("cannot read"), "{read_err}");
    let load_err = store::load_with_source(&dir.0).unwrap_err();
    assert!(load_err.contains("cannot read"), "{load_err}");

    let broken = dir.path("broken.toml");
    std::fs::write(&broken, "[layout\ngaps = 4").unwrap();
    let parse_err = store::load_with_source(&broken).unwrap_err();
    assert!(parse_err.contains("broken.toml"), "{parse_err}");
    assert!(parse_err.contains("invalid TOML"), "{parse_err}");
}

#[test]
fn store_write_validated_rejects_invalid_text_without_touching_disk() {
    let dir = TempDir::new("write");
    let nested = dir.path("nested/config.toml");
    assert!(store::write_validated(&nested, "[layout]\ngaps = 999\n").is_err());
    assert!(!dir.path("nested").exists(), "invalid write must not create parent dirs");

    let existing = dir.path("config.toml");
    let original = "# Keep me\n[layout]\ngaps = 8\n";
    std::fs::write(&existing, original).unwrap();
    assert!(store::write_validated(&existing, "[layout\ngaps =").is_err());
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), original);

    let written = store::write_validated(&nested, "[layout]\ngaps = 12\n").unwrap();
    assert_eq!(written.layout.gaps, 12.0);
    assert_eq!(std::fs::read_to_string(&nested).unwrap(), "[layout]\ngaps = 12\n");
}

#[test]
fn store_save_and_set_write_minimal_files_and_preserve_comments_and_rules() {
    let dir = TempDir::new("save-set");
    let missing = dir.path("nested/config.toml");
    let before = form("");
    let mut after = before.clone();
    after[index("mod")] = "alt".into();
    let (config, text) = store::save_settings(&missing, &before, &after).unwrap();
    assert_eq!(config.mod_value, "alt");
    assert!(!text.contains("[layout]"));
    assert_eq!(std::fs::read_to_string(&missing).unwrap(), text);

    let set_missing = dir.path("set-missing.toml");
    let err = store::set_settings(&set_missing, &assign(&[("layout.gaps", "999")])).unwrap_err();
    assert!(err.contains("layout.gaps"), "{err}");
    assert!(!set_missing.exists(), "invalid set must not create file");

    let (set_cfg, set_text) = store::set_settings(&set_missing, &assign(&[("layout.gaps", "10")])).unwrap();
    assert_eq!(set_cfg.layout.gaps, 10.0);
    assert!(!set_text.contains("[animation]"));
    assert_eq!(std::fs::read_to_string(&set_missing).unwrap(), set_text);

    let existing = dir.path("existing.toml");
    let original = "# Keep this comment.\n[layout]\ngaps = 8\n[[rules]]\napp_id = \"Code.exe\"\nwindow = \"force-tiled\"\n";
    std::fs::write(&existing, original).unwrap();
    assert!(store::set_settings(&existing, &assign(&[("layout.gaps", "wide")])).is_err());
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), original);

    let (updated, updated_text) = store::set_settings(&existing, &assign(&[("layout.gaps", "14")])).unwrap();
    assert_eq!(updated.layout.gaps, 14.0);
    assert!(updated_text.contains("# Keep this comment."));
    assert!(updated_text.contains("force-tiled"));
    assert_eq!(updated.rules.len(), 1);

    let dir_err = store::save_settings(&dir.0, &before, &after).unwrap_err();
    assert!(dir_err.contains("cannot read"), "{dir_err}");
}

#[test]
fn store_persist_floating_apps_writes_minimal_file_and_deduplicates_names() {
    let dir = TempDir::new("floating");
    let missing = dir.path("missing.toml");
    let saved = store::persist_floating_apps(&missing, &["  Alpha.exe  ".into(), "alpha.exe".into(), "   ".into()]).unwrap();
    assert_eq!(saved.floating_apps, vec!["Alpha.exe"]);
    let raw = std::fs::read_to_string(&missing).unwrap();
    assert!(!raw.contains("[layout]"));
    assert!(!raw.contains("[[rules]]"));

    let existing = dir.path("existing.toml");
    let original = "# Keep comment\nfloating_apps = [\"  KeepMe.exe \", \"KEEPME.EXE\", \"RemoveMe.exe\"]\n[layout]\ngaps = 8\n[[rules]]\napp_id = \"Code.exe\"\nwindow = \"force-tiled\"\n";
    std::fs::write(&existing, original).unwrap();
    let updated = store::persist_floating_apps(
        &existing,
        &[" C:\\Tools\\keepme.exe ".into(), "NewApp.exe".into(), "newapp.exe".into(), "".into()],
    )
    .unwrap();
    assert_eq!(updated.floating_apps.len(), 2);
    assert!(updated.is_floating_app("keepme.exe"));
    assert!(updated.is_floating_app("NewApp.exe"));
    assert!(!updated.is_floating_app("RemoveMe.exe"));
    let updated_raw = std::fs::read_to_string(&existing).unwrap();
    assert!(updated_raw.contains("# Keep comment"));
    assert!(updated_raw.contains("force-tiled"));
    assert_eq!(updated.rules.len(), 1);

    let cleared = store::persist_floating_apps(&existing, &[]).unwrap();
    assert!(cleared.floating_apps.is_empty());
    let reloaded = Config::load(&existing).unwrap();
    assert!(reloaded.floating_apps.is_empty());

    let invalid = dir.path("invalid.toml");
    let bad = "[layout]\ngaps = 999\n";
    std::fs::write(&invalid, bad).unwrap();
    assert!(store::persist_floating_apps(&invalid, &["Alpha.exe".into()]).is_err());
    assert_eq!(std::fs::read_to_string(&invalid).unwrap(), bad);

    let broken = dir.path("broken.toml");
    let broken_raw = "[layout\ngaps = 4";
    std::fs::write(&broken, broken_raw).unwrap();
    assert!(store::persist_floating_apps(&broken, &["Alpha.exe".into()]).is_err());
    assert_eq!(std::fs::read_to_string(&broken).unwrap(), broken_raw);
}

#[test]
fn store_ensure_starter_file_seeds_example_config_without_overwriting() {
    let dir = TempDir::new("starter");
    let starter = dir.path("nested/config.toml");
    store::ensure_starter_file(&starter).unwrap();
    let created = std::fs::read_to_string(&starter).unwrap();
    assert_eq!(created, EXAMPLE_CONFIG);
    Config::parse(&created).unwrap();

    let custom = "# User config\n[layout]\ngaps = 12\n";
    std::fs::write(&starter, custom).unwrap();
    store::ensure_starter_file(&starter).unwrap();
    assert_eq!(std::fs::read_to_string(&starter).unwrap(), custom);
}

#[test]
fn layout_fill_and_split_fields_round_trip_through_settings() {
    let json = describe(&Config::default(), "");
    let fields = json["fields"].as_array().unwrap();
    for (id, expected) in [
        ("layout.fill_percent", "100"),
        ("layout.two_window_split", "0.5"),
        ("layout.three_window_center", "0.6"),
    ] {
        let field = fields.iter().find(|f| f["id"] == id).unwrap();
        assert_eq!(field["value"], expected, "{id}");
    }

    let dir = TempDir::new("layout-fields");
    let path = dir.path("config.toml");
    let (cfg, text) = store::set_settings(
        &path,
        &assign(&[
            ("layout.fill_percent", "80"),
            ("layout.two_window_split", "0.6"),
            ("layout.three_window_center", "0.55"),
        ]),
    )
    .unwrap();
    assert_eq!(cfg.layout.fill_percent, 80.0);
    assert_eq!(cfg.layout.two_window_split, 0.6);
    assert_eq!(cfg.layout.three_window_center, 0.55);
    assert!(!text.contains("[animation]"));
    assert!(store::set_settings(&path, &assign(&[("layout.fill_percent", "0")])).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn store_saved_layouts_and_display_layouts_preserve_comments_rules_and_other_setups() {
    use std::collections::BTreeMap;
    use defi::config::{DisplayLayoutConfig, SavedLayoutConfig};

    let dir = TempDir::new("saved-layouts");
    let path = dir.path("config.toml");
    let initial = r#"# Keep this comment.
[layout]
gaps = 8

[[rules]]
app_id = "Code.exe"
window = "force-tiled"

[[saved_layouts]]
name = "Laptop Default"
setup = "DISPLAY1"
active = true

[saved_layouts.displays.DISPLAY1]
fill_percent = 90
"#;
    std::fs::write(&path, initial).unwrap();

    // Invalid display update leaves disk untouched.
    let bad_display = DisplayLayoutConfig { fill_percent: Some(0.0), ..Default::default() };
    assert!(store::update_display_layout(&path, "DISPLAY1", &bad_display).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);

    // Valid display update matches case-insensitively / strips \\.\ prefix.
    let d1 = DisplayLayoutConfig { fill_percent: Some(85.0), two_window_split: Some(0.55), three_window_center: None };
    let cfg = store::update_display_layout(&path, r"\\.\display1", &d1).unwrap();
    assert_eq!(cfg.displays.get("DISPLAY1"), Some(&d1));

    // Upsert a docked layout; laptop layout stays active and untouched.
    let docked_daily = SavedLayoutConfig {
        name: "Daily".into(),
        setup: "DISPLAY2+DISPLAY1".into(),
        active: false,
        displays: BTreeMap::from([(
            "DISPLAY2".into(),
            DisplayLayoutConfig { fill_percent: Some(80.0), two_window_split: Some(0.6), three_window_center: Some(0.5) },
        )]),
    };
    let cfg = store::upsert_saved_layout(&path, "DISPLAY2+DISPLAY1", &docked_daily).unwrap();
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Laptop Default" && l.active));
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Daily" && l.setup == "DISPLAY1+DISPLAY2" && l.active));

    // Upsert a second docked layout: Daily becomes inactive, Focus becomes active, Laptop stays active.
    let docked_focus = SavedLayoutConfig {
        name: "Focus".into(),
        setup: "DISPLAY1+DISPLAY2".into(),
        active: false,
        displays: BTreeMap::from([(
            "DISPLAY2".into(),
            DisplayLayoutConfig { fill_percent: Some(65.0), two_window_split: None, three_window_center: None },
        )]),
    };
    let cfg = store::upsert_saved_layout(&path, "DISPLAY1+DISPLAY2", &docked_focus).unwrap();
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Laptop Default" && l.active));
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Daily" && !l.active));
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Focus" && l.active));

    // Activate Daily again; Focus deactivates, Laptop stays active.
    let cfg = store::activate_saved_layout(&path, "DISPLAY2+DISPLAY1", "daily").unwrap();
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Laptop Default" && l.active));
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Daily" && l.active));
    assert!(cfg.saved_layouts.iter().any(|l| l.name == "Focus" && !l.active));

    // Updating an existing saved layout updates it in place instead of duplicating it.
    let daily_updated = SavedLayoutConfig {
        name: "Daily".into(),
        setup: "DISPLAY1+DISPLAY2".into(),
        active: true,
        displays: BTreeMap::from([(
            "DISPLAY2".into(),
            DisplayLayoutConfig { fill_percent: Some(75.0), two_window_split: Some(0.5), three_window_center: Some(0.6) },
        )]),
    };
    let cfg = store::upsert_saved_layout(&path, "DISPLAY1+DISPLAY2", &daily_updated).unwrap();
    assert_eq!(cfg.saved_layouts.len(), 3);
    assert_eq!(cfg.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (75.0, 0.5, 0.6));

    // Unknown layout activation and invalid upsert reject without modifying disk.
    let snapshot = std::fs::read_to_string(&path).unwrap();
    assert!(snapshot.contains("# Keep this comment."));
    assert!(snapshot.contains("force-tiled"));
    assert_eq!(cfg.rules.len(), 1);
    assert!(store::activate_saved_layout(&path, "DISPLAY1+DISPLAY2", "Missing").is_err());
    let bad_layout = SavedLayoutConfig {
        name: "Bad".into(),
        setup: "DISPLAY1".into(),
        active: true,
        displays: BTreeMap::from([(
            "DISPLAY1".into(),
            DisplayLayoutConfig { fill_percent: Some(150.0), ..Default::default() },
        )]),
    };
    assert!(store::upsert_saved_layout(&path, "DISPLAY1", &bad_layout).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), snapshot);

    // Clearing all optional display fields removes the empty display entry.
    let cleared = store::update_display_layout(&path, "DISPLAY1", &DisplayLayoutConfig::default()).unwrap();
    assert!(!cleared.displays.contains_key("DISPLAY1"));
}

#[test]
fn rail_settings_round_trip_and_validate_edge() {
    let config = Config::default();
    let json = describe(&config, "");
    let fields = json["fields"].as_array().unwrap();
    let enabled = fields.iter().find(|f| f["id"] == "rail.enabled").unwrap();
    assert_eq!(enabled["kind"], "toggle");
    assert_eq!(enabled["value"], "true");
    let edge = fields.iter().find(|f| f["id"] == "rail.edge").unwrap();
    assert_eq!(edge["kind"], "choice");
    assert_eq!(edge["options"], serde_json::json!(["left", "right"]));
    assert_eq!(edge["value"], "left");

    let updated = set(&config, "", &assign(&[("rail.enabled", "off"), ("rail.edge", "right")])).unwrap();
    let parsed = Config::parse(&updated).unwrap();
    assert!(!parsed.rail.enabled);
    assert_eq!(parsed.rail.edge, "right");
    assert!(set(&config, "", &assign(&[("rail.edge", "top")])).is_err());
}

#[test]
fn inline_tables_and_saved_layout_comments_are_preserved() {
    use std::collections::BTreeMap;
    use defi::config::{DisplayLayoutConfig, SavedLayoutConfig};

    let dir = TempDir::new("inline-comments");
    let path = dir.path("config.toml");
    let initial = r#"layout = { gaps = 8, fill_percent = 90 }
displays = { DISPLAY1 = { fill_percent = 80, two_window_split = 0.6 }, DISPLAY2 = { fill_percent = 75 } }

[[saved_layouts]]
name = "Daily"
setup = "DISPLAY1"
active = true

[saved_layouts.displays.'\\.\display1']
# Keep this display comment.
fill_percent = 85 # Keep trailing note.
two_window_split = 0.55
"#;
    std::fs::write(&path, initial).unwrap();

    // settings::apply preserves inline [layout] table and sibling keys.
    let cfg = Config::load(&path).unwrap();
    let updated_text = set(&cfg, initial, &assign(&[("layout.fill_percent", "70")])).unwrap();
    let parsed = Config::parse(&updated_text).unwrap();
    assert_eq!(parsed.layout.gaps, 8.0);
    assert_eq!(parsed.layout.fill_percent, 70.0);
    assert!(updated_text.contains("gaps = 8"), "{updated_text}");

    // update_display_layout preserves sibling entries and untouched fields in inline tables.
    let d1 = DisplayLayoutConfig { fill_percent: Some(65.0), two_window_split: Some(0.6), three_window_center: None };
    let cfg = store::update_display_layout(&path, "DISPLAY1", &d1).unwrap();
    assert_eq!(cfg.displays.get("DISPLAY1").and_then(|d| d.fill_percent), Some(65.0));
    assert_eq!(cfg.displays.get("DISPLAY1").and_then(|d| d.two_window_split), Some(0.6));
    assert_eq!(cfg.displays.get("DISPLAY2").and_then(|d| d.fill_percent), Some(75.0));

    // upsert_saved_layout patches non-canonical key in place and preserves comments.
    let layout = SavedLayoutConfig {
        name: "Daily".into(),
        setup: "DISPLAY1".into(),
        active: true,
        displays: BTreeMap::from([(
            "DISPLAY1".into(),
            DisplayLayoutConfig { fill_percent: Some(72.0), two_window_split: Some(0.55), three_window_center: None },
        )]),
    };
    let cfg = store::upsert_saved_layout(&path, "DISPLAY1", &layout).unwrap();
    assert_eq!(cfg.effective_display_layout("DISPLAY1", "DISPLAY1"), (72.0, 0.55, 0.6));
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(raw.contains("# Keep this display comment."), "{raw}");
    assert!(raw.contains("# Keep trailing note."), "{raw}");
    assert!(raw.contains("DISPLAY2"), "{raw}");
}

#[test]
fn focus_to_largest_round_trips_through_settings() {
    let config = Config::default();
    assert_eq!(values(&config, "")[index("focus_to_largest")], "true");
    let updated = set(&config, "", &assign(&[("layout.focus_to_largest", "off")])).unwrap();
    let parsed = Config::parse(&updated).unwrap();
    assert!(!parsed.layout.focus_to_largest);
    assert_eq!(values(&parsed, &updated)[index("focus_to_largest")], "false");
}
