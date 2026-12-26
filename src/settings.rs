//! The settings window's form: the options it shows, their current values, and how
//! edits go back into the TOML file. Only the options that changed are written, with
//! `toml_edit`, so comments, rules and everything else in the file stay as they were.

use toml_edit::{Array, DocumentMut, Item, Table, Value};

use crate::config::{store, Config};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Toggle,
    Number,
    /// Comma-separated numbers.
    Numbers,
    /// Comma-separated names.
    Names,
    Text,
    /// One of these values.
    Choice(&'static [&'static str]),
    /// One of these values or anything typed.
    Suggest(&'static [&'static str]),
    /// `accelerator = command`, one per line: the whole `[keys]` table.
    Shortcuts,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub group: &'static str,
    /// The TOML section, or `""` for a top-level key.
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    /// One line on what the option does, for the settings window and `--get`.
    pub help: &'static str,
    pub kind: Kind,
}

const fn field(group: &'static str, section: &'static str, key: &'static str, label: &'static str, help: &'static str, kind: Kind) -> Field {
    Field { group, section, key, label, help, kind }
}

impl Field {
    /// `section.key`, or the bare key at the top level: `layout.gaps`, `mod`, `keys`.
    pub fn id(&self) -> String {
        if self.section.is_empty() { self.key.to_string() } else { format!("{}.{}", self.section, self.key) }
    }
}

/// The groups in the order the fields list them.
pub fn groups() -> Vec<&'static str> {
    let mut groups: Vec<&'static str> = Vec::new();
    for field in FIELDS {
        if !groups.contains(&field.group) {
            groups.push(field.group);
        }
    }
    groups
}

const MODIFIERS: &[&str] = &["ctrl+alt", "alt", "cmd", "ctrl+shift", "cmd+alt", "cmd+ctrl"];

pub const FIELDS: &[Field] = &[
    field("General", "", "mod", "Modifier keys (mod)", "Held for every Defi shortcut that says mod, e.g. ctrl+alt.", Kind::Suggest(MODIFIERS)),
    field("General", "", "floating_apps", "Floating apps", "Executable names that always open as floating windows, comma-separated.", Kind::Names),
    field("Layout", "layout", "fill_single_window", "A lone window fills the screen", "With one window it fills the screen; two or three automatic windows share the Display Fill strip instead of scrolling.", Kind::Toggle),
    field("Layout", "layout", "fill_percent", "Display fill (%)", "Percentage of a monitor's usable width used for two or more columns (1 to 100).", Kind::Number),
    field("Layout", "layout", "two_window_split", "Two-window split ratio (0.25 to 0.75)", "Share of the strip given to the first of two automatic columns.", Kind::Number),
    field("Layout", "layout", "three_window_center", "Three-window center share (0.40 to 0.70)", "Share of the strip given to the center of three automatic columns.", Kind::Number),
    field("Layout", "layout", "focus_to_largest", "Move focused window to largest section", "When focusing a window in a smaller auto-split section, swap it into the largest section (such as the center of a 3-window split).", Kind::Toggle),
    field("Layout", "layout", "default_column_width", "New window width (0.05 to 1)", "Width of a new window as a share of the screen.", Kind::Number),
    field("Layout", "layout", "preset_column_widths", "Width presets", "Widths the resize shortcut steps through, comma-separated.", Kind::Numbers),
    field("Layout", "layout", "center_focused_column", "Center the focused column", "When the focused window scrolls to the middle of the screen.", Kind::Choice(&["never", "always", "on-overflow"])),
    field("Layout", "layout", "always_center_single_column", "Center a single column", "Center a lone window that does not fill the screen.", Kind::Toggle),
    field("Layout", "layout", "gaps", "Gap between windows (px)", "Space between windows and around the screen edge.", Kind::Number),
    field("Layout", "layout", "reserved_top", "Space kept free at top (px)", "Pixels left free at the top, for a bar or dock.", Kind::Number),
    field("Layout", "layout", "reserved_bottom", "Space kept free at bottom (px)", "Pixels left free at the bottom, for a bar or dock.", Kind::Number),
    field("Layout", "layout", "contain_to_monitor", "Keep windows on their own monitor", "Windows stay on the monitor they belong to instead of scrolling across.", Kind::Toggle),
    field("Layout", "rail", "enabled", "Show Window Rail", "Show an edge notch that expands into a list of workspace and minimized windows.", Kind::Toggle),
    field("Layout", "rail", "edge", "Window Rail edge", "Which monitor edge hosts the Window Rail notch.", Kind::Choice(&["left", "right"])),
    field("Mouse", "input", "focus_follows_mouse", "Focus follows the mouse", "Hovering over a window focuses it.", Kind::Toggle),
    field("Mouse", "input", "focus_follows_mouse_delay_ms", "Focus delay (ms)", "How long the pointer rests before focus moves.", Kind::Number),
    field("Mouse", "input", "mouse_follows_focus", "Mouse follows focus", "The pointer jumps to the window that gains focus.", Kind::Toggle),
    field("Mouse", "input", "cycle_wheel", "Wheel + modifier cycles windows", "Holding the wheel modifier and scrolling switches windows on that monitor.", Kind::Toggle),
    field("Mouse", "input", "cycle_wheel_modifier", "Wheel modifier", "Keys held while scrolling to switch windows; mod means the modifier keys above.", Kind::Suggest(&["mod", "alt", "cmd", "ctrl+shift", "cmd+shift"])),
    field("Animation", "animation", "enabled", "Animate window movement", "Windows slide into place instead of jumping.", Kind::Toggle),
    field("Animation", "animation", "stiffness", "Speed (stiffness)", "Higher is faster.", Kind::Number),
    field("Animation", "animation", "damping_ratio", "Damping (below 1 bounces)", "1 settles without bouncing; lower bounces.", Kind::Number),
    field("Workspaces", "workspaces", "names", "Workspace names", "Named workspaces, comma-separated.", Kind::Names),
    field("Workspaces", "workspaces", "default", "Default workspace", "Workspace new windows open on.", Kind::Text),
    field("Shortcuts", "", "keys", "Shortcuts", "Accelerator = command, one per line. Built-in shortcuts stay unless you override them.", Kind::Shortcuts),
];

fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn numbers(values: &[f64]) -> String {
    values.iter().map(|v| number(*v)).collect::<Vec<_>>().join(", ")
}

fn flag(value: bool) -> String {
    value.to_string()
}

/// The text each field shows: effective values from the parsed config, and the file's
/// own `[keys]` entries for the shortcuts.
pub fn values(config: &Config, source: &str) -> Vec<String> {
    FIELDS.iter().map(|field| value(config, source, field)).collect()
}

fn value(config: &Config, source: &str, field: &Field) -> String {
    let (layout, input, animation) = (&config.layout, &config.input, &config.animation);
    match (field.section, field.key) {
        ("", "mod") => config.mod_value.clone(),
        ("", "floating_apps") => config.floating_apps.join(", "),
        ("layout", "fill_single_window") => flag(layout.fill_single_window),
        ("layout", "fill_percent") => number(layout.fill_percent),
        ("layout", "two_window_split") => number(layout.two_window_split),
        ("layout", "three_window_center") => number(layout.three_window_center),
        ("layout", "focus_to_largest") => flag(layout.focus_to_largest),
        ("layout", "default_column_width") => number(layout.default_column_width),
        ("layout", "preset_column_widths") => numbers(&layout.preset_column_widths),
        ("layout", "center_focused_column") => layout.center_focused_column.clone(),
        ("layout", "always_center_single_column") => flag(layout.always_center_single_column),
        ("layout", "gaps") => number(layout.gaps),
        ("layout", "reserved_top") => number(layout.reserved_top),
        ("layout", "reserved_bottom") => number(layout.reserved_bottom),
        ("layout", "contain_to_monitor") => flag(layout.contain_to_monitor),
        ("rail", "enabled") => flag(config.rail.enabled),
        ("rail", "edge") => config.rail.edge.clone(),
        ("input", "focus_follows_mouse") => flag(input.focus_follows_mouse),
        ("input", "focus_follows_mouse_delay_ms") => input.focus_follows_mouse_delay_ms.to_string(),
        ("input", "mouse_follows_focus") => flag(input.mouse_follows_focus),
        ("input", "cycle_wheel") => flag(input.cycle_wheel),
        ("input", "cycle_wheel_modifier") => input.cycle_wheel_modifier.clone(),
        ("animation", "enabled") => flag(animation.enabled),
        ("animation", "stiffness") => number(animation.stiffness),
        ("animation", "damping_ratio") => number(animation.damping_ratio),
        ("workspaces", "names") => config.workspaces.names.join(", "),
        ("workspaces", "default") => config.workspaces.default_name.clone().unwrap_or_default(),
        ("", "keys") => shortcut_lines(source),
        _ => String::new(),
    }
}

fn shortcut_lines(source: &str) -> String {
    let Ok(document) = source.parse::<DocumentMut>() else { return String::new() };
    let Some(keys) = document.get("keys").and_then(Item::as_table_like) else { return String::new() };
    keys.iter()
        .filter_map(|(accelerator, command)| Some(format!("{accelerator} = {}", command.as_str()?)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes the fields whose text changed from `before` to `after` into `document`.
pub(crate) fn apply_to_document(document: &mut DocumentMut, before: &[String], after: &[String]) -> Result<(), String> {
    for ((field, old), new) in FIELDS.iter().zip(before).zip(after) {
        if normalize(old) == normalize(new) {
            continue;
        }
        let item = item(field, new.trim()).map_err(|error| format!("{}: {error}", field.label))?;
        let table = if field.section.is_empty() {
            document.as_table_mut()
        } else {
            if document.get(field.section).is_none() {
                document[field.section] = Item::Table(Table::new());
            }
            document
                .get_mut(field.section)
                .and_then(Item::as_table_like_mut)
                .ok_or_else(|| format!("[{}] is not a table in the file", field.section))?
        };
        match item {
            Some(item) => {
                table.insert(field.key, item);
            }
            None => {
                table.remove(field.key);
            }
        }
    }
    Ok(())
}

/// Writes the fields whose text changed from `before` to `after` into `source`, and
/// returns the new file only when Defi accepts it.
pub fn apply(source: &str, before: &[String], after: &[String]) -> Result<String, String> {
    let mut document: DocumentMut = source.parse().map_err(|error| format!("The config file is not valid TOML:\n{error}"))?;
    apply_to_document(&mut document, before, after)?;
    let text = document.to_string();
    Config::parse(&text)?;
    Ok(text)
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

/// The TOML item for a field's text; `None` removes the key.
fn item(field: &Field, text: &str) -> Result<Option<Item>, String> {
    let parse_number = |part: &str| -> Result<f64, String> {
        part.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("\"{}\" is not a number", part.trim()))
    };
    Ok(Some(match field.kind {
        Kind::Toggle => Item::Value(Value::from(match text {
            "true" => true,
            "false" => false,
            _ => return Err(format!("\"{text}\" is not true or false")),
        })),
        Kind::Number => Item::Value(store::number_value(parse_number(text)?)),
        Kind::Numbers => {
            let mut array = Array::new();
            for part in text.split(',').filter(|p| !p.trim().is_empty()) {
                array.push(store::number_value(parse_number(part)?));
            }
            Item::Value(Value::Array(array))
        }
        Kind::Names => {
            let mut array = Array::new();
            for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                array.push(part);
            }
            Item::Value(Value::Array(array))
        }
        Kind::Text | Kind::Choice(_) | Kind::Suggest(_) => {
            if text.is_empty() {
                return Ok(None);
            }
            Item::Value(Value::from(text))
        }
        Kind::Shortcuts => {
            let mut table = Table::new();
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                let (accelerator, command) =
                    line.split_once('=').ok_or_else(|| format!("\"{line}\" needs the form accelerator = command"))?;
                let unquote = |s: &str| s.trim().trim_matches('"').trim().to_string();
                let (accelerator, command) = (unquote(accelerator), unquote(command));
                if accelerator.is_empty() || command.is_empty() {
                    return Err(format!("\"{line}\" needs the form accelerator = command"));
                }
                table.insert(&accelerator, Item::Value(Value::from(command)));
            }
            if table.is_empty() {
                return Ok(None);
            }
            Item::Table(table)
        }
    }))
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Toggle => "toggle",
            Kind::Number => "number",
            Kind::Numbers => "numbers",
            Kind::Names => "names",
            Kind::Text => "text",
            Kind::Choice(_) => "choice",
            Kind::Suggest(_) => "suggest",
            Kind::Shortcuts => "shortcuts",
        }
    }

    pub fn options(self) -> &'static [&'static str] {
        match self {
            Kind::Choice(options) | Kind::Suggest(options) => options,
            _ => &[],
        }
    }
}

/// Every field with its id, description and current value, as JSON for scripts and agents.
pub fn describe(config: &Config, source: &str) -> serde_json::Value {
    let fields: Vec<_> = FIELDS
        .iter()
        .zip(values(config, source))
        .map(|(field, value)| {
            serde_json::json!({
                "id": field.id(),
                "group": field.group,
                "label": field.label,
                "help": field.help,
                "kind": field.kind.name(),
                "options": field.kind.options(),
                "value": value,
            })
        })
        .collect();
    serde_json::json!({ "fields": fields })
}

/// Sets fields by id (`layout.gaps=12`) and returns the new file, as `apply` does. A toggle
/// takes true/false, on/off, yes/no or 1/0; a choice must be one of its options.
pub fn set(config: &Config, source: &str, assignments: &[(String, String)]) -> Result<String, String> {
    let before = values(config, source);
    let mut after = before.clone();
    for (id, value) in assignments {
        let Some(index) = FIELDS.iter().position(|field| field.id() == *id) else {
            let ids: Vec<_> = FIELDS.iter().map(Field::id).collect();
            return Err(format!("No setting \"{id}\". Settings: {}", ids.join(", ")));
        };
        let field = &FIELDS[index];
        let value = value.trim();
        after[index] = match field.kind {
            Kind::Toggle => match value.to_ascii_lowercase().as_str() {
                "true" | "on" | "yes" | "1" => "true".into(),
                "false" | "off" | "no" | "0" => "false".into(),
                _ => return Err(format!("{id}: \"{value}\" is not true or false")),
            },
            Kind::Choice(options) if !options.contains(&value) => {
                return Err(format!("{id}: \"{value}\" is not one of {}", options.join(", ")));
            }
            Kind::Shortcuts => value.replace("\\n", "\n").replace(';', "\n"),
            _ => value.to_string(),
        };
    }
    apply(source, &before, &after)
}
