//! `--self-test`: drives the simulated desktop with shortcuts the way a person would and
//! measures, from the window manager's own state, that each part of the core loop works.

use serde::Serialize;

use crate::classify::Classification;
use crate::config::Config;
use crate::demo::Desktop;
use crate::layout::{ColumnWidth, FocusLayer};
use crate::demo::{DEMO_HEIGHT, DEMO_TASKBAR};
use crate::geometry::Rect;
use crate::preview::HUD_WIDTH;

#[derive(Serialize)]
pub struct Step {
    pub step: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Serialize)]
pub struct Report {
    pub version: u32,
    pub steps: Vec<Step>,
}

fn step(name: &str, passed: bool, detail: String) -> Step {
    Step { step: name.into(), passed, detail }
}

pub fn run() -> Report {
    let mut steps = Vec::new();
    let mut desktop = Desktop::new(Config::default());

    // New windows add columns to the right of the focused one.
    let first = desktop.open("WindowsTerminal.exe", "Terminal");
    let second = desktop.open("Code.exe", "Code");
    let third = desktop.open("msedge.exe", "Edge");
    let fourth = desktop.open("Obsidian.exe", "Notes");
    desktop.animate(60);
    let columns = desktop.state.active_workspace(0).columns.len();
    let order: Vec<u64> = desktop.state.active_workspace(0).columns.iter().map(|c| c.windows[0]).collect();
    steps.push(step(
        "open",
        columns == 4 && order == vec![first, second, third, fourth],
        format!("4 windows opened, {columns} columns in order {order:?}"),
    ));

    // Move: focus moves left and the strip scrolls with it.
    let offset_before = desktop.state.active_workspace(0).scroll_offset;
    let first_parked_before = desktop.is_parked(first);
    for _ in 0..3 {
        desktop.press("mod-left");
    }
    desktop.animate(60);
    let ws = desktop.state.active_workspace(0);
    let offset_after = ws.scroll_offset;
    let focused = ws.selected_window();
    let viewport = desktop.state.space(0).viewport;
    let shown = desktop.frame_of(first).is_some_and(|f| f.x >= viewport.x - 0.5 && f.right() <= viewport.right() + 0.5);
    steps.push(step(
        "move",
        focused == Some(first) && offset_after < offset_before && first_parked_before && shown,
        format!(
            "3 x mod-left: focus {focused:?}, strip scrolled {:.0} px left, first column parked before: {first_parked_before}, fully shown after: {shown}",
            (offset_before - offset_after) * desktop.state.space(0).strip().width
        ),
    ));

    // Act: width presets, stacking, maximize, and focus that scrolls an off-screen window in.
    let mut details = Vec::new();
    let mut passed = true;
    desktop.press("mod-equal");
    let width = desktop.state.active_workspace(0).columns[0].width;
    passed &= width == ColumnWidth::Fraction(0.33);
    details.push(format!("cycle-width next from 0.80 -> {width:?}"));
    desktop.press("mod-right");
    desktop.press("mod-quote");
    let ws = desktop.state.active_workspace(0);
    let stacked = ws.columns.iter().find(|c| c.windows.len() == 2).map(|c| c.windows.clone());
    passed &= stacked == Some(vec![third, second]) && ws.columns.len() == 3;
    details.push(format!("join-window right stacks {stacked:?}"));
    let heights: Vec<f64> = desktop
        .state
        .plan()
        .iter()
        .filter(|p| p.window == second || p.window == third)
        .map(|p| p.frame.height)
        .collect();
    passed &= heights.len() == 2 && (heights[0] - heights[1]).abs() < 1.0;
    desktop.press("mod-f");
    let maximized = desktop.state.active_workspace(0).columns[desktop.state.active_workspace(0).focused_column].width;
    passed &= maximized == ColumnWidth::Fraction(1.0);
    details.push(format!("maximize-column -> {maximized:?}"));
    desktop.press("mod-f");
    // Three columns auto-share the strip, so widen the middle column to 0.80 to push column 4 off-screen.
    desktop.press("mod-equal");
    desktop.press("mod-equal");
    desktop.press("mod-home");
    desktop.animate(60);
    let parked = desktop.is_parked(fourth);
    let effects = desktop.state.window_focused(fourth);
    desktop.animate(60);
    let revealed = !desktop.is_parked(fourth);
    passed &= parked && revealed && effects.relayout;
    details.push(format!("native focus on parked window: parked {parked} -> shown {revealed}"));
    desktop.press("mod-v");
    let floated = desktop.state.active_workspace(0).focused_layer == FocusLayer::Floating;
    desktop.press("mod-v");
    passed &= floated;
    details.push(format!("toggle-floating floated: {floated}"));
    let dialog = desktop.open_as("notepad.exe", "Save As", Classification::Float);
    passed &= desktop.state.active_workspace(0).floating.contains(&dialog);
    steps.push(step("act", passed, details.join("; ")));

    // Workspaces: a column moves down to a new workspace and focus follows.
    let before = desktop.state.monitors[0].workspaces.len();
    desktop.press("mod-shift-v");
    desktop.press("mod-left");
    let selected = desktop.state.selected_window();
    desktop.press("mod-cmd-u");
    let active = desktop.state.monitors[0].active_index();
    let moved = desktop.state.active_workspace(0).selected_window();
    desktop.press("mod-i");
    let back = desktop.state.monitors[0].active_index();
    steps.push(step(
        "workspaces",
        moved == selected && active == 1 && back == 0 && desktop.state.monitors[0].workspaces.len() == before + 1,
        format!("move-column-to-workspace down: now on workspace {}, {} workspaces, back up to {}", active + 1, before + 1, back + 1),
    ));

    // HUD: the status the tray tooltip shows, and the preview's workspace and strip map.
    let status = desktop.state.status_line();
    let canvas = desktop.render();
    let hud_pixels = canvas.distinct_pixels(Rect::new(0.0, DEMO_HEIGHT - DEMO_TASKBAR, HUD_WIDTH, DEMO_TASKBAR));
    steps.push(step(
        "hud",
        status.contains("column") && hud_pixels > 500,
        format!("tray tooltip \"{status}\", workspace chips and strip map drawn ({hud_pixels} px)"),
    ));

    // Config: the original's example file parses, with its workspaces and shortcuts.
    let example = Config::parse(crate::config::EXAMPLE_CONFIG);
    let detail = match &example {
        Ok(config) => format!(
            "example config: mod {}, {} workspaces, {} rules, {} shortcuts",
            config.mod_value,
            config.workspaces.names.len(),
            config.rules.len(),
            config.bindings.len()
        ),
        Err(error) => error.clone(),
    };
    steps.push(step("config", example.is_ok(), detail));

    Report { version: 1, steps }
}
