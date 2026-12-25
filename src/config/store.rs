//! Validated reading, writing, and targeted `toml_edit` updates for `config.toml`.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::Path;

use toml_edit::{Array, DocumentMut, Item, Value};

use crate::classify::same_executable_name;
use crate::config::Config;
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
