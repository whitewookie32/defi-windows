#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use defi::config::{Config, EXAMPLE_CONFIG};

const USAGE: &str = "\
defi - a Niri-inspired scrollable-tiling window manager for Windows

USAGE:
  defi [--config <file>]           run the window manager (Windows only)
  defi --check-config [--config <file>]
  defi --print-default-config      print a starting config.toml
  defi --screenshot <file.png>     draw the layout preview and save it
  defi --self-test <file.json>     drive a simulated desktop and report
  defi --version | --help

The config file defaults to %APPDATA%\\defi\\config.toml.";

fn main() -> ExitCode {
    #[cfg(windows)]
    if std::env::args().len() > 1 {
        defi::platform::attach_parent_console();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config_path: Option<PathBuf> = None;
    let mut action: Option<(String, Option<String>)> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        let value = args.get(index + 1).cloned();
        match arg {
            "--config" => {
                let Some(value) = value else { return fail("--config needs a file") };
                config_path = Some(PathBuf::from(value));
                index += 1;
            }
            "--screenshot" | "--self-test" => {
                let Some(value) = value else { return fail(&format!("{arg} needs a file")) };
                action = Some((arg.to_string(), Some(value)));
                index += 1;
            }
            "--check-config" | "--print-default-config" | "--version" | "--help" | "-h" => {
                action = Some((arg.to_string(), None));
            }
            other => return fail(&format!("unknown argument: {other}\n\n{USAGE}")),
        }
        index += 1;
    }
    let path = config_path.clone().unwrap_or_else(Config::default_path);

    match action {
        Some((name, Some(file))) if name == "--screenshot" => {
            let config = match config_path.as_ref().map(|p| Config::load(p)).unwrap_or_else(|| Ok(Config::default())) {
                Ok(config) => config,
                Err(error) => return fail(&error),
            };
            let desktop = defi::demo::screenshot_scene(config);
            match desktop.render().save_png(std::path::Path::new(&file)) {
                Ok(()) => {
                    println!("saved {file} after {} frames", desktop.frames_drawn);
                    ExitCode::SUCCESS
                }
                Err(error) => fail(&error),
            }
        }
        Some((_, Some(file))) => {
            let report = defi::selftest::run();
            let json = serde_json::to_string_pretty(&report).expect("the report serializes");
            if let Some(parent) = std::path::Path::new(&file).parent().filter(|p| !p.as_os_str().is_empty()) {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(error) = std::fs::write(&file, &json) {
                return fail(&format!("cannot write {file}: {error}"));
            }
            println!("{json}");
            if report.steps.iter().all(|s| s.passed) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some((name, None)) => match name.as_str() {
            "--check-config" => match Config::load(&path) {
                Ok(config) => {
                    println!(
                        "{}: valid (mod = {}, {} workspaces, {} rules, {} shortcuts)",
                        path.display(),
                        config.mod_value,
                        config.workspaces.names.len(),
                        config.rules.len(),
                        config.bindings.len()
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => fail(&format!("{}: {error}", path.display())),
            },
            "--print-default-config" => {
                print!("{EXAMPLE_CONFIG}");
                ExitCode::SUCCESS
            }
            "--version" => {
                println!("defi {}", env!("CARGO_PKG_VERSION"));
                ExitCode::SUCCESS
            }
            _ => {
                println!("{USAGE}");
                ExitCode::SUCCESS
            }
        },
        None => run(path),
    }
}

#[cfg(windows)]
fn run(path: PathBuf) -> ExitCode {
    match defi::platform::run(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            defi::logging::line(&format!("fatal: {error}"));
            defi::platform::alert(&format!("Defi could not start:\n\n{error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn run(_path: PathBuf) -> ExitCode {
    fail("the window manager itself runs on Windows 10/11; on this system only --screenshot, --self-test, --check-config and the unit tests are available")
}

fn fail(message: &str) -> ExitCode {
    eprintln!("defi: {message}");
    ExitCode::from(2)
}
