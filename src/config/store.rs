//! Validated reading, writing, and targeted `toml_edit` updates for `config.toml`.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::Path;

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value};

use crate::classify::same_executable_name;
use crate::config::{normalize_display_name, normalize_setup_key, Config, DisplayLayoutConfig, SavedLayoutConfig};
use crate::settings;

const STARTER_CONFIG: &str = "\
# Defi for Windows configuration.
# Add only the settings and rules you want to change.
# See config.example.toml in the install directory (or run `defi --print-default-config`) for the full example.
";

fn create_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    Ok(())
}

/// Reads the config file text, returning an empty string when the file does not exist yet.
/// Real I/O errors are returned so callers never overwrite an unreadable config.
pub fn read_source(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(source) => Ok(source),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Reads and parses the config file, returning both the parsed [`Config`] and raw source.
pub fn load_with_source(path: &Path) -> Result<(Config, String), String> {
    let source = read_source(path)?;
    let config = Config::parse(&source).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((config, source))
}

/// Validates `text` with [`Config::parse`] before creating directories or writing `path`.
pub fn write_validated(path: &Path, text: &str) -> Result<Config, String> {
    let config = Config::parse(text)?;
    create_parent_dir(path)?;
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(config)
}

/// Applies form edits against the file as it currently exists on disk and validates before writing.
pub fn save_settings(path: &Path, before: &[String], after: &[String]) -> Result<(Config, String), String> {
    let source = read_source(path)?;
    let text = settings::apply(&source, before, after)?;
    let config = write_validated(path, &text)?;
    Ok((config, text))
}

/// Applies `id=value` assignments against the file as it currently exists on disk and validates before writing.
pub fn set_settings(path: &Path, assignments: &[(String, String)]) -> Result<(Config, String), String> {
    let (config, source) = load_with_source(path)?;
    let text = settings::set(&config, &source, assignments)?;
    let config = write_validated(path, &text)?;
    Ok((config, text))
}

/// Updates `floating_apps` through `toml_edit`, preserving comments and rules.
/// A missing file starts empty so only `floating_apps` is written.
pub fn persist_floating_apps(path: &Path, floating_apps: &[String]) -> Result<Config, String> {
    let source = read_source(path)?;
    let mut document: DocumentMut = source.parse().map_err(|error| format!("invalid TOML: {error}"))?;
    let desired: Vec<&str> = floating_apps.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if let Some(array) = document.get_mut("floating_apps").and_then(Item::as_array_mut) {
        let mut kept: Vec<String> = Vec::new();
        let mut index = 0;
        while index < array.len() {
            let entry = array.get(index).and_then(Value::as_str);
            let keep = entry.is_some_and(|name| {
                desired.iter().any(|app| same_executable_name(app, name))
                    && !kept.iter().any(|seen| same_executable_name(seen, name))
            });
            if keep {
                if let Some(name) = entry {
                    kept.push(name.to_owned());
                }
                index += 1;
            } else {
                array.remove(index);
            }
        }
        for app in desired {
            if !kept.iter().any(|seen| same_executable_name(seen, app)) {
                array.push(app);
                kept.push(app.to_owned());
            }
        }
    } else {
        let mut array = Array::new();
        let mut added: Vec<&str> = Vec::new();
        for app in desired {
            if !added.iter().any(|seen| same_executable_name(seen, app)) {
                array.push(app);
                added.push(app);
            }
        }
        document["floating_apps"] = toml_edit::value(array);
    }
    write_validated(path, &document.to_string())
}

/// Creates a minimal starter `config.toml` pointing to `config.example.toml` if `path` does not exist.
pub fn ensure_starter_file(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    create_parent_dir(path)?;
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file
            .write_all(STARTER_CONFIG.as_bytes())
            .map_err(|error| format!("cannot write {}: {error}", path.display())),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(format!("cannot create {}: {error}", path.display())),
    }
}

fn number_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

fn set_optional_number(table: &mut Table, key: &str, value: Option<f64>) {
    match value {
        Some(v) => {
            table.insert(key, toml_edit::value(number_value(v)));
        }
        None => {
            table.remove(key);
        }
    }
}

fn apply_display_layout_fields(table: &mut Table, cfg: &DisplayLayoutConfig) {
    set_optional_number(table, "fill_percent", cfg.fill_percent);
    set_optional_number(table, "two_window_split", cfg.two_window_split);
    set_optional_number(table, "three_window_center", cfg.three_window_center);
}

/// Updates `[displays.<display_name>]` via `toml_edit` (matching normalized names) and
/// validates before writing. Clears the display subtable when all fields are `None`.
pub fn update_display_layout(path: &Path, display_name: &str, cfg: &DisplayLayoutConfig) -> Result<Config, String> {
    let target = normalize_display_name(display_name);
    if target.is_empty() {
        return Err("invalid value: displays".into());
    }
    let source = read_source(path)?;
    let mut document: DocumentMut = source.parse().map_err(|error| format!("invalid TOML: {error}"))?;
    let is_empty = cfg.fill_percent.is_none() && cfg.two_window_split.is_none() && cfg.three_window_center.is_none();
    if is_empty {
        if let Some(displays) = document.get_mut("displays").and_then(Item::as_table_mut) {
            let existing_key = displays.iter().find(|(k, _)| normalize_display_name(k) == target).map(|(k, _)| k.to_owned());
            if let Some(key) = existing_key {
                displays.remove(&key);
            }
            if displays.is_empty() {
                document.remove("displays");
            }
        }
        return write_validated(path, &document.to_string());
    }
    if !document.contains_table("displays") {
        let mut displays = Table::new();
        displays.set_implicit(true);
        document["displays"] = Item::Table(displays);
    }
    let displays = document["displays"].as_table_mut().ok_or_else(|| "[displays] is not a table in the file".to_string())?;
    let key = displays
        .iter()
        .find(|(k, _)| normalize_display_name(k) == target)
        .map(|(k, _)| k.to_owned())
        .unwrap_or(target);
    if !displays.contains_table(&key) {
        displays.insert(&key, Item::Table(Table::new()));
    }
    let entry = displays[&key].as_table_mut().ok_or_else(|| format!("[displays.{key}] is not a table in the file"))?;
    apply_display_layout_fields(entry, cfg);
    write_validated(path, &document.to_string())
}

fn build_saved_displays_table(displays: &std::collections::BTreeMap<String, DisplayLayoutConfig>) -> Table {
    let mut table = Table::new();
    table.set_implicit(true);
    for (name, cfg) in displays {
        if cfg.fill_percent.is_none() && cfg.two_window_split.is_none() && cfg.three_window_center.is_none() {
            continue;
        }
        let mut entry = Table::new();
        apply_display_layout_fields(&mut entry, cfg);
        let key = normalize_display_name(name);
        table.insert(if key.is_empty() { name.as_str() } else { key.as_str() }, Item::Table(entry));
    }
    table
}

/// Inserts or updates a **Saved Layout** for `setup`, setting `active = true` on the
/// upserted entry and `active = false` on other entries for the same `setup`. Comments,
/// rules, and layouts belonging to other setups are preserved.
pub fn upsert_saved_layout(path: &Path, setup: &str, layout: &SavedLayoutConfig) -> Result<Config, String> {
    let target_setup = normalize_setup_key(setup);
    if setup.trim().is_empty() || target_setup.is_empty() {
        return Err("invalid value: saved_layouts.setup".into());
    }
    let target_name = layout.name.trim();
    if target_name.is_empty() {
        return Err("invalid value: saved_layouts.name".into());
    }
    let source = read_source(path)?;
    let mut document: DocumentMut = source.parse().map_err(|error| format!("invalid TOML: {error}"))?;
    if document.get("saved_layouts").is_none() {
        document["saved_layouts"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let layouts = document["saved_layouts"]
        .as_array_of_tables_mut()
        .ok_or_else(|| "[[saved_layouts]] is not an array of tables in the file".to_string())?;
    let mut updated = false;
    for table in layouts.iter_mut() {
        let entry_setup = table.get("setup").and_then(Item::as_str).map(normalize_setup_key).unwrap_or_default();
        if entry_setup != target_setup {
            continue;
        }
        let entry_name = table.get("name").and_then(Item::as_str).map(str::trim).unwrap_or_default();
        if entry_name.eq_ignore_ascii_case(target_name) {
            table.insert("name", toml_edit::value(target_name));
            table.insert("setup", toml_edit::value(target_setup.as_str()));
            table.insert("active", toml_edit::value(true));
            let displays_table = build_saved_displays_table(&layout.displays);
            if displays_table.is_empty() {
                table.remove("displays");
            } else {
                table.insert("displays", Item::Table(displays_table));
            }
            updated = true;
        } else {
            table.insert("active", toml_edit::value(false));
        }
    }
    if !updated {
        let mut table = Table::new();
        table.insert("name", toml_edit::value(target_name));
        table.insert("setup", toml_edit::value(target_setup.as_str()));
        table.insert("active", toml_edit::value(true));
        let displays_table = build_saved_displays_table(&layout.displays);
        if !displays_table.is_empty() {
            table.insert("displays", Item::Table(displays_table));
        }
        layouts.push(table);
    }
    write_validated(path, &document.to_string())
}

/// Marks `name` active for `setup` and deactivates other entries for the same `setup`,
/// preserving comments, rules, and other setups.
pub fn activate_saved_layout(path: &Path, setup: &str, name: &str) -> Result<Config, String> {
    let target_setup = normalize_setup_key(setup);
    if setup.trim().is_empty() || target_setup.is_empty() {
        return Err("invalid value: saved_layouts.setup".into());
    }
    let target_name = name.trim();
    if target_name.is_empty() {
        return Err("invalid value: saved_layouts.name".into());
    }
    let source = read_source(path)?;
    let mut document: DocumentMut = source.parse().map_err(|error| format!("invalid TOML: {error}"))?;
    let Some(layouts) = document.get_mut("saved_layouts").and_then(Item::as_array_of_tables_mut) else {
        return Err(format!("unknown saved layout: {target_name} for setup {target_setup}"));
    };
    let mut found = false;
    for table in layouts.iter_mut() {
        let entry_setup = table.get("setup").and_then(Item::as_str).map(normalize_setup_key).unwrap_or_default();
        if entry_setup != target_setup {
            continue;
        }
        let entry_name = table.get("name").and_then(Item::as_str).map(str::trim).unwrap_or_default();
        let is_target = entry_name.eq_ignore_ascii_case(target_name);
        if is_target {
            found = true;
        }
        table.insert("active", toml_edit::value(is_target));
    }
    if !found {
        return Err(format!("unknown saved layout: {target_name} for setup {target_setup}"));
    }
    write_validated(path, &document.to_string())
}
