//! Defi's settings window, drawn with Rune, and a command line for scripts and agents.
//!
//! `defi-settings` opens the window. `--get` prints every setting as JSON and `--set id=value`
//! writes settings without a window, so a harness or a remote agent (over SSH, say) can read
//! and change the config with no GPU. Rune's own flags (`--snap`, `--tree`, `--script`,
//! `--scene`) drive the window headless; each control's key is its setting's id.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod studio;
mod ui;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use defi::config::{store, Config};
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
                    general, layout, mouse, animation, workspaces, shortcuts, studio
  --theme dark|light, --size WxH, --at SECONDS
  A control's key is its setting's id (layout.gaps); the sidebar's are group-NAME
  (including group-studio), and the buttons are save, revert and open-file.";

static PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn config_path() -> &'static Path {
    PATH.get().expect("config path is set before the window opens")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Settings(usize),
    Studio,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Saved,
    Error(String),
}

pub struct App {
    pub page: Page,
    /// The values as last loaded or saved, one per field.
    pub saved: Vec<String>,
    /// Toggle and choice values; the text fields keep theirs in `edits`.
    pub values: Vec<String>,
    pub edits: Vec<TextEdit>,
    pub studio: studio::StudioState,
    pub status: Status,
}

impl App {
    fn new() -> App {
        let live_monitors = {
            #[cfg(windows)]
            {
                defi::platform::monitors()
            }
            #[cfg(not(windows))]
            {
                Vec::new()
            }
        };
        let (config, source, status) = match store::load_with_source(config_path()) {
            Ok((config, source)) => (config, source, Status::Idle),
            Err(error) => (Config::default(), String::new(), Status::Error(error)),
        };
        let values = settings::values(&config, &source);
        let studio = studio::StudioState::new(config, live_monitors);
        let mut app = App {
            page: Page::Settings(0),
            saved: Vec::new(),
            values: Vec::new(),
            edits: Vec::new(),
            studio,
            status,
        };
        app.reset_to(values);
        app
    }

    pub fn open_studio_scene(&mut self) {
        self.page = Page::Studio;
        self.studio.use_simulated_displays();
    }

    fn reset_to(&mut self, values: Vec<String>) {
        self.edits = values.iter().map(TextEdit::new).collect();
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

    fn field_dirty(&self, index: usize) -> bool {
        let now = match FIELDS[index].kind {
            Kind::Toggle | Kind::Choice(_) => &self.values[index],
            _ => &self.edits[index].text,
        };
        now.trim() != self.saved[index].trim()
    }

    fn refresh_saved_settings(&mut self, values: Vec<String>) {
        for (i, value) in values.into_iter().enumerate() {
            if !self.field_dirty(i) {
                self.values[i] = value.clone();
                self.edits[i] = TextEdit::new(&value);
            }
            self.saved[i] = value;
        }
    }

    pub fn dirty(&self) -> bool {
        (0..FIELDS.len()).any(|i| self.field_dirty(i))
    }

    pub fn any_dirty(&self) -> bool {
        self.dirty() || self.studio.dirty()
    }

    /// Writes what changed since the last load into the file as it is now, so edits made
    /// elsewhere meanwhile stay. Defi notices the file change and reloads.
    pub fn save(&mut self) {
        self.save_to(config_path());
    }

    fn save_to(&mut self, path: &Path) {
        let settings_dirty = self.dirty();
        let studio_dirty = self.studio.dirty();
        if !settings_dirty && !studio_dirty {
            return;
        }
        let studio_patch = if studio_dirty {
            match self.studio.build_draft_patch() {
                Ok(patch) => patch,
                Err(error) => {
                    self.status = Status::Error(error);
                    return;
                }
            }
        } else {
            None
        };
        let current = self.current();
        let settings_diff = settings_dirty.then_some((self.saved.as_slice(), current.as_slice()));
        if settings_diff.is_none() && studio_patch.is_none() {
            return;
        }
        match store::save_settings_and_studio(path, settings_diff, studio_patch.as_ref()) {
            Ok((config, text)) => {
                self.reset_to(settings::values(&config, &text));
                self.studio.sync_config(config);
                self.status = Status::Saved;
            }
            Err(error) => {
                self.status = Status::Error(error);
            }
        }
    }

    pub fn save_layout(&mut self) {
        self.save_layout_to(config_path());
    }

    fn save_layout_to(&mut self, path: &Path) {
        match self.studio.save_named_layout(path) {
            Ok((config, text)) => {
                self.refresh_saved_settings(settings::values(&config, &text));
                self.status = Status::Saved;
            }
            Err(error) => self.status = Status::Error(error),
        }
    }

    pub fn activate_layout(&mut self, name: &str) {
        self.activate_layout_to(config_path(), name);
    }

    fn activate_layout_to(&mut self, path: &Path, name: &str) {
        match self.studio.activate_layout(path, name) {
            Ok((config, text)) => {
                self.refresh_saved_settings(settings::values(&config, &text));
                self.status = Status::Saved;
            }
            Err(error) => self.status = Status::Error(error),
        }
    }

    pub fn revert(&mut self) {
        let saved = self.saved.clone();
        self.reset_to(saved);
        self.studio.revert();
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
    let outcome = if get {
        store::load_with_source(path)
    } else {
        store::set_settings(path, assignments)
    };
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
            ("general", |s| s.page = Page::Settings(group("General"))),
            ("layout", |s| s.page = Page::Settings(group("Layout"))),
            ("mouse", |s| s.page = Page::Settings(group("Mouse"))),
            ("animation", |s| s.page = Page::Settings(group("Animation"))),
            ("workspaces", |s| s.page = Page::Settings(group("Workspaces"))),
            ("shortcuts", |s| s.page = Page::Settings(group("Shortcuts"))),
            ("studio", |s| s.open_studio_scene()),
            ("edited", |s| {
                s.page = Page::Settings(group("Layout"));
                let i = FIELDS.iter().position(|f| f.id() == "layout.gaps").unwrap_or(0);
                s.edits[i] = TextEdit::new("12");
            }),
            ("error", |s| {
                s.page = Page::Settings(group("Layout"));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "defi-app-test-{label}-{}-{}",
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

    fn app_from(path: &Path) -> App {
        let (config, source) = store::load_with_source(path).unwrap();
        let values = settings::values(&config, &source);
        let mut app = App {
            page: Page::Settings(0),
            saved: Vec::new(),
            values: Vec::new(),
            edits: Vec::new(),
            studio: studio::StudioState::new(config, Vec::new()),
            status: Status::Idle,
        };
        app.reset_to(values);
        app
    }

    fn field_index(id: &str) -> usize {
        FIELDS.iter().position(|f| f.id() == id).unwrap()
    }

    #[test]
    fn saving_layout_fill_percent_keeps_studio_clean_and_avoids_display_override() {
        let dir = TempDir::new("fill-sync");
        let path = dir.path("config.toml");
        std::fs::write(&path, "").unwrap();
        let mut app = app_from(&path);

        let fill_idx = field_index("layout.fill_percent");
        app.edits[fill_idx] = TextEdit::new("80");
        app.save_to(&path);

        assert_eq!(app.status, Status::Saved);
        assert!(!app.dirty());
        assert!(!app.studio.dirty());
        assert_eq!(app.studio.fill_edit.text, "80");

        let text = std::fs::read_to_string(&path).unwrap();
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.layout.fill_percent, 80.0);
        assert!(config.displays.is_empty(), "must not create [displays.*] override: {text}");
    }

    #[test]
    fn invalid_studio_fill_with_dirty_settings_writes_nothing() {
        let dir = TempDir::new("atomic-reject");
        let path = dir.path("config.toml");
        let initial = "[layout]\ngaps = 8\n";
        std::fs::write(&path, initial).unwrap();
        let mut app = app_from(&path);

        let gaps_idx = field_index("layout.gaps");
        app.edits[gaps_idx] = TextEdit::new("16");
        app.studio.fill_edit = TextEdit::new("0");
        app.save_to(&path);

        assert!(matches!(app.status, Status::Error(ref e) if e.contains("Display Fill")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);
    }

    #[test]
    fn save_and_activate_layout_preserve_unsaved_settings_edits() {
        let dir = TempDir::new("preserve-edits");
        let path = dir.path("config.toml");
        std::fs::write(&path, "").unwrap();
        let mut app = app_from(&path);

        let gaps_idx = field_index("layout.gaps");
        app.edits[gaps_idx] = TextEdit::new("20");
        app.studio.layout_name = TextEdit::new("First");
        app.save_layout_to(&path);
        assert_eq!(app.status, Status::Saved);
        assert_eq!(app.edits[gaps_idx].text, "20");
        assert!(app.dirty());

        app.studio.adjust_fill(-10.0);
        app.studio.layout_name = TextEdit::new("Second");
        app.save_layout_to(&path);
        assert_eq!(app.edits[gaps_idx].text, "20");

        app.activate_layout_to(&path, "First");
        assert_eq!(app.status, Status::Saved);
        assert_eq!(app.edits[gaps_idx].text, "20");
        assert!(app.dirty());
        assert_eq!(Config::load(&path).unwrap().layout.gaps, 8.0);
    }
}
