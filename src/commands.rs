//! Command strings, as written in `[keys]`. Ported from Defi's `CommandParser.swift`;
//! `toggle-pause`, `reload-config`, `quit` and `cycle-windows` are Windows additions.

use crate::layout::{ColumnWidth, ColumnWidthChange, Direction, WindowHeightChange};

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceTarget {
    Relative(Direction),
    Position(usize),
    Named(String),
    LastActive,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    FocusColumn(Direction),
    FocusColumnOrMonitor(Direction),
    FocusFloating(Direction),
    MoveColumn(Direction),
    MoveWindow(Direction),
    MoveColumnToMonitor(Direction),
    MoveColumnOrToMonitor(Direction),
    MoveWindowToMonitor(Direction),
    FocusWindow(Direction),
    FocusWindowOrWorkspace(Direction),
    FocusWindowPrevious,
    /// Every window of the desktop in turn, left to right and wrapping around.
    CycleWindows(Direction),
    FocusWorkspace(WorkspaceTarget),
    MoveColumnToWorkspace(WorkspaceTarget, bool),
    MoveWindowToWorkspace(WorkspaceTarget, bool),
    ReorderWorkspace(Direction),
    MoveWorkspaceToMonitor(Direction),
    FocusMonitor(Direction),
    CycleWidth(Direction),
    MaximizeColumn,
    SetColumnWidth(ColumnWidthChange),
    ExpandColumnToAvailableWidth,
    SetWindowHeight(WindowHeightChange),
    ResetWindowHeight,
    SwitchPresetWindowHeight,
    CenterColumn,
    CenterVisibleColumns,
    ToggleFloating,
    ToggleFloatApp,
    ActivateFloating,
    JoinWindow(Direction),
    UnjoinWindows,
    ConsumeOrExpelWindow(Direction),
    SwapWindow(Direction),
    ToggleCheatsheet,
    ToggleOverview,
    OpenSettings,
    DiagnosticMark,
    TogglePause,
    ReloadConfig,
    Quit,
}

pub fn parse_command(input: &str) -> Result<Command, String> {
    let parts: Vec<&str> = input.split_whitespace().collect();
    let Some(&name) = parts.first() else {
        return Err("empty command".into());
    };
    let argument = |what: &str| -> Result<&str, String> {
        parts.get(1).copied().ok_or_else(|| format!("{name} needs a {what}"))
    };
    let direction = |allowed: &[Direction]| -> Result<Direction, String> {
        let value = argument("direction")?;
        let direction = Direction::parse(value).ok_or_else(|| format!("invalid direction: {value}"))?;
        if !allowed.is_empty() && !allowed.contains(&direction) {
            return Err(format!("invalid direction for {name}: {value}"));
        }
        Ok(direction)
    };
    use Direction::*;
    const HORIZONTAL: &[Direction] = &[Left, Right];
    const VERTICAL: &[Direction] = &[Up, Down];
    const SPATIAL: &[Direction] = &[Left, Right, Up, Down];
    let workspace_target = |value: &str| -> Result<WorkspaceTarget, String> {
        Ok(match value {
            "up" => WorkspaceTarget::Relative(Up),
            "down" => WorkspaceTarget::Relative(Down),
            name => WorkspaceTarget::Named(name.to_string()),
        })
    };
    let position = || -> Result<WorkspaceTarget, String> {
        let value = argument("position")?;
        match value.parse::<usize>() {
            Ok(position) if position > 0 => Ok(WorkspaceTarget::Position(position)),
            _ => Err(format!("invalid position: {value}")),
        }
    };
    let named = || -> Result<WorkspaceTarget, String> { Ok(WorkspaceTarget::Named(argument("workspace")?.to_string())) };

    Ok(match name {
        "focus-column" => Command::FocusColumn(direction(&[])?),
        "focus-column-or-monitor" => Command::FocusColumnOrMonitor(direction(HORIZONTAL)?),
        "focus-floating" => Command::FocusFloating(direction(&[])?),
        "move-column" => Command::MoveColumn(direction(&[Left, Right, First, Last])?),
        "move-window" => Command::MoveWindow(direction(VERTICAL)?),
        "move-column-to-monitor" => Command::MoveColumnToMonitor(direction(SPATIAL)?),
        "move-column-or-to-monitor" => Command::MoveColumnOrToMonitor(direction(HORIZONTAL)?),
        "move-window-to-monitor" => Command::MoveWindowToMonitor(direction(SPATIAL)?),
        "focus-window" => Command::FocusWindow(direction(&[])?),
        "focus-window-previous" => Command::FocusWindowPrevious,
        "cycle-windows" => Command::CycleWindows(direction(&[Next, Previous])?),
        "focus-window-or-workspace" => Command::FocusWindowOrWorkspace(direction(VERTICAL)?),
        "move-window-to-workspace" => Command::MoveWindowToWorkspace(workspace_target(argument("workspace")?)?, true),
        "send-window-to-workspace" => Command::MoveWindowToWorkspace(workspace_target(argument("workspace")?)?, false),
        "move-column-to-workspace" => Command::MoveColumnToWorkspace(workspace_target(argument("workspace")?)?, true),
        "send-column-to-workspace" => Command::MoveColumnToWorkspace(workspace_target(argument("workspace")?)?, false),
        "move-column-to-workspace-name" => Command::MoveColumnToWorkspace(named()?, true),
        "send-column-to-workspace-name" => Command::MoveColumnToWorkspace(named()?, false),
        "move-window-to-workspace-name" => Command::MoveWindowToWorkspace(named()?, true),
        "send-window-to-workspace-name" => Command::MoveWindowToWorkspace(named()?, false),
        "move-column-to-workspace-position" => Command::MoveColumnToWorkspace(position()?, true),
        "send-column-to-workspace-position" => Command::MoveColumnToWorkspace(position()?, false),
        "move-window-to-workspace-position" => Command::MoveWindowToWorkspace(position()?, true),
        "send-window-to-workspace-position" => Command::MoveWindowToWorkspace(position()?, false),
        "workspace" | "focus-workspace-name" => Command::FocusWorkspace(named()?),
        "focus-workspace" => Command::FocusWorkspace(WorkspaceTarget::Relative(direction(VERTICAL)?)),
        "focus-workspace-position" => Command::FocusWorkspace(position()?),
        "focus-workspace-previous" => Command::FocusWorkspace(WorkspaceTarget::LastActive),
        "reorder-workspace" => Command::ReorderWorkspace(direction(VERTICAL)?),
        "move-workspace-to-monitor" => Command::MoveWorkspaceToMonitor(direction(SPATIAL)?),
        "focus-monitor" => Command::FocusMonitor(direction(SPATIAL)?),
        "cycle-width" => Command::CycleWidth(direction(&[])?),
        "maximize-column" => Command::MaximizeColumn,
        "set-column-width" => Command::SetColumnWidth(parse_column_width_change(argument("width")?)?),
        "expand-column-to-available-width" => Command::ExpandColumnToAvailableWidth,
        "set-window-height" => Command::SetWindowHeight(parse_window_height(argument("height")?)?),
        "reset-window-height" => Command::ResetWindowHeight,
        "switch-preset-window-height" => Command::SwitchPresetWindowHeight,
        "center-column" => Command::CenterColumn,
        "center-visible-columns" => Command::CenterVisibleColumns,
        "toggle-floating" => Command::ToggleFloating,
        "toggle-float-app" => Command::ToggleFloatApp,
        "activate-floating" => Command::ActivateFloating,
        "join-window" => Command::JoinWindow(direction(&[])?),
        "unjoin-windows" => Command::UnjoinWindows,
        "consume-or-expel-window" => Command::ConsumeOrExpelWindow(direction(HORIZONTAL)?),
        "swap-window" => Command::SwapWindow(direction(HORIZONTAL)?),
        "toggle-cheatsheet" => Command::ToggleCheatsheet,
        "toggle-overview" => Command::ToggleOverview,
        "open-settings" => Command::OpenSettings,
        "diagnostic-mark" => Command::DiagnosticMark,
        "toggle-pause" => Command::TogglePause,
        "reload-config" => Command::ReloadConfig,
        "quit" => Command::Quit,
        other => return Err(format!("unknown command: {other}")),
    })
}

/// `+5%`, `-10%`, `60%` or `960`: a signed value adjusts, a `%` counts the usable width.
fn parse_column_width_change(input: &str) -> Result<ColumnWidthChange, String> {
    let invalid = || format!("invalid width: {input}");
    let (sign, rest) = match input.as_bytes().first() {
        Some(b'+') => (Some(1.0), &input[1..]),
        Some(b'-') => (Some(-1.0), &input[1..]),
        _ => (None, input),
    };
    let (digits, percent) = match rest.strip_suffix('%') {
        Some(digits) => (digits, true),
        None => (rest, false),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(invalid());
    }
    let magnitude: f64 = digits.parse().map_err(|_| invalid())?;
    if !magnitude.is_finite() || (sign.is_none() && magnitude <= 0.0) {
        return Err(invalid());
    }
    let value = sign.unwrap_or(1.0) * magnitude;
    let width = if percent { ColumnWidth::Fraction(value / 100.0) } else { ColumnWidth::Pixels(value) };
    Ok(if sign.is_none() { ColumnWidthChange::Set(width) } else { ColumnWidthChange::Adjust(width) })
}

/// `N%` sets a share of the column, `+N%`/`-N%` changes it, and a bare number is pixels.
fn parse_window_height(input: &str) -> Result<WindowHeightChange, String> {
    let invalid = || format!("invalid height: {input}");
    let (sign, body) = match input.as_bytes().first() {
        Some(b'+') => (Some('+'), &input[1..]),
        Some(b'-') => (Some('-'), &input[1..]),
        _ => (None, input),
    };
    let (number, percent) = match body.strip_suffix('%') {
        Some(number) => (number, true),
        None => (body, false),
    };
    if !number.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    let value: f64 = number.parse().map_err(|_| invalid())?;
    if !value.is_finite() || value < 0.0 {
        return Err(invalid());
    }
    match (sign, percent) {
        (Some('+'), true) => Ok(WindowHeightChange::Adjust(value / 100.0)),
        (Some('-'), true) => Ok(WindowHeightChange::Adjust(-value / 100.0)),
        (None, true) if value > 0.0 && value <= 100.0 => Ok(WindowHeightChange::Share(value / 100.0)),
        (None, false) if value > 0.0 => Ok(WindowHeightChange::Pixels(value)),
        _ => Err(invalid()),
    }
}
