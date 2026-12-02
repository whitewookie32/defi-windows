//! Defi's settings window, drawn with Rune, and a command line for scripts and agents.
//!
//! `defi-settings` opens the window. `--get` prints every setting as JSON and `--set id=value`
//! writes settings without a window, so a harness or a remote agent (over SSH, say) can read
//! and change the config with no GPU. Rune's own flags (`--snap`, `--tree`, `--script`,
//! `--scene`) drive the window headless; each control's key is its setting's id.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use defi::config::Config;
use defi::settings::{self, FIELDS, Kind};
use rune::{AppSpec, KeyEvent, TextEdit, Tx};

const HELP: &str = "usage: defi-settings [--config PATH] [--get | --set ID=VALUE ...] [window flags]
  (no flags)        open the settings window
  --config PATH     the config file (default: DEFI_CONFIG, else Defi's own config path)
  --get             print every setting as JSON: id, group, label, help, kind, options, value
  --set ID=VALUE    change settings and save, e.g. --set layout.gaps=12 --set animation.enabled=off;
                    prints the new settings as JSON, or {\"error\": ...} and exits 1
window flags (Rune's, for driving the window with no screen):
  --snap out.png    render the window to a PNG       --tree out.json   its element tree as JSON
  --script in.json  replay taps, typing and keys     --scene GROUP     open on a group:
                    general, layout, mouse, animation, workspaces, shortcuts
  --theme dark|light, --size WxH, --at SECONDS
  A control's key is its setting's id (layout.gaps); the sidebar's are group-NAME,
  and the buttons are save, revert and open-file.";

static PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn config_path() -> &'static Path {
    PATH.get().expect("config path is set before the window opens")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Saved,
    Error(String),
}

pub struct App {
    pub group: usize,
    /// The values as last loaded or saved, one per field.
    pub saved: Vec<String>,
    /// Toggle and choice values; the text fields keep theirs in `edits`.
    pub values: Vec<String>,
    pub edits: Vec<TextEdit>,
    pub status: Status,
}

/// The file's text, or empty when it does not exist yet.
fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

fn load(path: &Path) -> Result<(Config, String), String> {
    let source = read(path)?;
    let config = Config::parse(&source).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((config, source))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

impl App {
    fn new() -> App {
        let (values, status) = match load(config_path()) {
            Ok((config, source)) => (settings::values(&config, &source), Status::Idle),
            Err(error) => (settings::values(&Config::default(), ""), Status::Error(error)),
        };
        let mut app = App { group: 0, saved: Vec::new(), values: Vec::new(), edits: Vec::new(), status };
        app.reset_to(values);
        app
    }

    fn reset_to(&mut self, values: Vec<String>) {
        self.edits = values.iter().map(|value| TextEdit::new(value)).collect();
        self.saved = values.clone();
        self.values = values;
    }

    /// The form as it stands: toggles and choices from `values`, the rest from their fields.
    pub fn current(&self) -> Vec<String> {
        FIELDS
            .iter()
            .enumerate()
            .map(|(i, field)| match field.kind {
                Kind::Toggle | Kind::Choice(_) => self.values[i].clone(),
                _ => self.edits[i].text.clone(),
            })
            .collect()
    }

    pub fn dirty(&self) -> bool {
        self.current().iter().zip(&self.saved).any(|(now, was)| now.trim() != was.trim())
    }

    /// Writes what changed since the last load into the file as it is now, so edits made
    /// elsewhere meanwhile stay. Defi notices the file change and reloads.
    pub fn save(&mut self) {
        let path = config_path();
        let result = read(path)
            .and_then(|source| settings::apply(&source, &self.saved, &self.current()))
            .and_then(|text| write(path, &text).map(|()| text));
        match result.and_then(|text| Config::parse(&text).map(|config| settings::values(&config, &text))) {
            Ok(values) => {
                self.reset_to(values);
                self.status = Status::Saved;
            }
            Err(error) => self.status = Status::Error(error),
        }
    }

    pub fn revert(&mut self) {
        let saved = self.saved.clone();
        self.reset_to(saved);
        self.status = Status::Idle;
    }

    /// Flips a toggle or picks a choice; the status clears once the form changes.
    pub fn set_value(&mut self, index: usize, value: &str) {
        self.values[index] = value.to_string();
        self.status = Status::Idle;
    }
}

fn on_key(app: &mut App, key: &KeyEvent, _tx: &mut Tx) -> bool {
    if key.is_command('s') {
        app.save();
        return true;
    }
    false
}

fn group(name: &'static str) -> usize {
    settings::groups().iter().position(|g| *g == name).unwrap_or(0)
}

/// `--get` and `--set` answer as JSON on stdout. A Windows GUI program has no console of its
/// own, so it borrows the one it was started from; a pipe needs nothing.
fn print(text: &str) {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
    println!("{text}");
}

fn print_json(value: &serde_json::Value) {
    print(&serde_json::to_string_pretty(value).unwrap_or_default());
}

fn cli(path: &Path, get: bool, assignments: &[(String, String)]) -> i32 {
    let outcome = load(path).and_then(|(config, source)| {
        if get {
            return Ok((config, source));
        }
        let text = settings::set(&config, &source, assignments)?;
        write(path, &text)?;
        Ok((Config::parse(&text)?, text))
    });
    match outcome {
        Ok((config, source)) => {
            let mut json = settings::describe(&config, &source);
            json["path"] = path.display().to_string().into();
            print_json(&json);
            0
        }
        Err(error) => {
            print_json(&serde_json::json!({ "error": error, "path": path.display().to_string() }));
            1
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut path = std::env::var_os("DEFI_CONFIG").map(PathBuf::from);
    let (mut get, mut assignments) = (false, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print(HELP);
                return;
            }
            "--config" => path = args.next().map(PathBuf::from),
            "--get" => get = true,
            "--set" => match args.next().as_deref().and_then(|a| a.split_once('=')) {
                Some((id, value)) => assignments.push((id.trim().to_string(), value.to_string())),
                None => {
                    print_json(&serde_json::json!({ "error": "--set takes ID=VALUE" }));
                    std::process::exit(2);
                }
            },
            _ => {}
        }
    }
    let path = path.unwrap_or_else(Config::default_path);
    let path = std::path::absolute(&path).unwrap_or(path);
    if get || !assignments.is_empty() {
        std::process::exit(cli(&path, get && assignments.is_empty(), &assignments));
    }
    PATH.set(path).ok();
    rune::run(AppSpec {
        title: "Defi Settings",
        size: (880.0, 620.0),
        min_size: Some((760.0, 480.0)),
        init: App::new,
        view: ui::view,
        scenes: &[
            ("general", |s| s.group = group("General")),
            ("layout", |s| s.group = group("Layout")),
            ("mouse", |s| s.group = group("Mouse")),
            ("animation", |s| s.group = group("Animation")),
            ("workspaces", |s| s.group = group("Workspaces")),
            ("shortcuts", |s| s.group = group("Shortcuts")),
            ("edited", |s| {
                s.group = group("Layout");
                let i = FIELDS.iter().position(|f| f.id() == "layout.gaps").unwrap_or(0);
                s.edits[i] = TextEdit::new("12");
            }),
            ("error", |s| {
                s.group = group("Layout");
                let i = FIELDS.iter().position(|f| f.id() == "layout.gaps").unwrap_or(0);
                s.edits[i] = TextEdit::new("wide");
                s.save();
            }),
        ],
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        setup: None,
        poll: None,
        on_key: Some(on_key),
    });
}
