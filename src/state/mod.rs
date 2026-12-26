//! Monitors, their workspace stacks, managed windows, and the command reducer. Ported
//! in spirit from Defi's `DefiRuntime` (`RuntimeState.swift`, `CommandReducer.swift`,
//! `WorkspaceCommands.swift`); platform code feeds it native events and applies the
//! placements it plans.

mod commands;
mod events;
mod monitors;
mod plan;
mod types;

pub use plan::Placement;
pub use types::{
    DepartedMonitor, Effects, ManagedWindow, Monitor, MonitorInfo, NewWindow, State,
};

use std::collections::{HashMap, HashSet};

use crate::config::{display_setup_key_from_names, Config, DYNAMIC_WORKSPACE_PREFIX};
use crate::geometry::Rect;
use crate::layout::{Space, WindowId, Workspace, WorkspaceKind};

impl State {
    pub fn new(config: Config, monitors: Vec<MonitorInfo>) -> State {
        let mut infos = monitors;
        if infos.is_empty() {
            infos.push(MonitorInfo {
                id: "default".into(),
                name: "default".into(),
                frame: Rect::new(0.0, 0.0, 1920.0, 1080.0),
                work_area: Rect::new(0.0, 0.0, 1920.0, 1040.0),
                scale: 1.0,
                primary: true,
            });
        }
        infos.sort_by(|a, b| (a.frame.x, a.frame.y).partial_cmp(&(b.frame.x, b.frame.y)).unwrap());
        let primary = infos.iter().position(|m| m.primary).unwrap_or(0);
        let mut monitors: Vec<Monitor> = infos
            .into_iter()
            .map(|info| Monitor { info, workspaces: Vec::new(), active: String::new(), previous_workspace: None })
            .collect();
        for name in &config.workspaces.names {
            let by_position = config.workspaces.monitors.get(name).and_then(|p| p.checked_sub(1)).filter(|i| *i < monitors.len());
            let by_id = config.workspaces.monitor_ids.get(name).and_then(|id| {
                monitors.iter().position(|m| m.info.id.eq_ignore_ascii_case(id) || m.info.name.eq_ignore_ascii_case(id))
            });
            let index = by_position.or(by_id).unwrap_or(primary);
            monitors[index].workspaces.push(Workspace::new(name.clone(), WorkspaceKind::Named));
        }
        let active_saved_layouts = active_saved_layouts_from_config(&config);
        let mut state = State {
            config,
            monitors,
            focused_monitor: primary,
            windows: HashMap::new(),
            focused_window: None,
            previous_window: None,
            departed: Vec::new(),
            active_saved_layouts,
            next_ordinary: 1,
            next_minimized_seq: 1,
            cycle_snapshot: None,
        };
        for index in 0..state.monitors.len() {
            let trailing = state.new_workspace_id();
            let monitor = &mut state.monitors[index];
            monitor.workspaces.push(Workspace::new(trailing, WorkspaceKind::Trailing));
            monitor.active = monitor.workspaces[0].id.clone();
        }
        if let Some(default) = state.config.workspaces.default_name.clone() {
            if let Some((mi, _)) = state.find_workspace(&default) {
                state.monitors[mi].active = default;
                state.focused_monitor = mi;
            }
        }
        state
    }

    /// A reloaded config keeps workspaces, focus, widths and scroll positions; named
    /// workspaces it adds start on the primary monitor.
    pub fn set_config(&mut self, config: Config) {
        self.cycle_snapshot = None;
        self.active_saved_layouts = active_saved_layouts_from_config(&config);
        self.config = config;
        self.reevaluate_windows();
        let primary = self.monitors.iter().position(|m| m.info.primary).unwrap_or(0);
        for name in self.config.workspaces.names.clone() {
            if self.find_workspace(&name).is_none() {
                let workspaces = &mut self.monitors[primary].workspaces;
                let at = workspaces.len().saturating_sub(1);
                workspaces.insert(at, Workspace::new(name, WorkspaceKind::Named));
            }
        }
        self.maintain_workspaces();
        for mi in 0..self.monitors.len() {
            self.promote_focused_on(mi);
        }
        self.repair_all();
    }

    pub(super) fn promote_focused_on(&mut self, monitor: usize) -> bool {
        let space = self.space(monitor);
        self.active_workspace_mut(monitor).promote_focused_to_largest(&space)
    }

    pub fn focused_app_id(&self) -> Option<&str> {
        self.focused_window.and_then(|window| self.windows.get(&window)).map(|window| window.app_id.as_str())
    }

    pub(super) fn new_workspace_id(&mut self) -> String {
        let id = format!("{DYNAMIC_WORKSPACE_PREFIX}{}", self.next_ordinary);
        self.next_ordinary += 1;
        id
    }

    // MARK: Queries

    /// The usable area and gaps of a monitor, in physical pixels.
    pub fn space(&self, monitor: usize) -> Space {
        let info = &self.monitors[monitor].info;
        let layout = &self.config.layout;
        let top = layout.reserved_top * info.scale;
        let bottom = layout.reserved_bottom * info.scale;
        let work = info.work_area;
        let setup = self.display_setup_key();
        let active_name = self.active_saved_layouts.get(&setup).map(String::as_str);
        let (fill_percent, two_window_split, three_window_center) =
            self.config.resolve_display_layout(&setup, active_name, &info.name);
        let mut settings = self.config.layout_settings();
        settings.display_fill_percent = fill_percent;
        settings.two_window_split = two_window_split;
        settings.three_window_center = three_window_center;
        Space {
            viewport: Rect::new(work.x, work.y + top, work.width, (work.height - top - bottom).max(1.0)),
            settings: settings.scaled(info.scale),
        }
    }

    pub fn locate(&self, window: WindowId) -> Option<(usize, usize)> {
        self.monitors.iter().enumerate().find_map(|(mi, monitor)| {
            monitor.workspaces.iter().position(|ws| ws.contains(window)).map(|wi| (mi, wi))
        })
    }

    pub fn find_workspace(&self, id: &str) -> Option<(usize, usize)> {
        self.monitors
            .iter()
            .enumerate()
            .find_map(|(mi, m)| m.workspaces.iter().position(|ws| ws.id == id).map(|wi| (mi, wi)))
    }

    pub fn active_workspace(&self, monitor: usize) -> &Workspace {
        let m = &self.monitors[monitor];
        &m.workspaces[m.active_index()]
    }

    pub(super) fn active_workspace_mut(&mut self, monitor: usize) -> &mut Workspace {
        let m = &mut self.monitors[monitor];
        let index = m.active_index();
        &mut m.workspaces[index]
    }

    pub fn is_active(&self, monitor: usize, workspace: usize) -> bool {
        self.monitors[monitor].workspaces[workspace].id == self.monitors[monitor].active
    }

    /// The window the focused monitor's active workspace selects.
    pub fn selected_window(&self) -> Option<WindowId> {
        self.active_workspace(self.focused_monitor).selected_window()
    }

    /// The label the tray and the preview show: a name, or a position for others.
    pub fn workspace_label(&self, monitor: usize, workspace: usize) -> String {
        let ws = &self.monitors[monitor].workspaces[workspace];
        match ws.kind {
            WorkspaceKind::Named => self.config.workspaces.icons.get(&ws.id).cloned().filter(|_| {
                self.config.menu_bar.workspace_style == "icon"
            }).unwrap_or_else(|| ws.id.clone()),
            _ => (workspace + 1).to_string(),
        }
    }

    pub fn status_line(&self) -> String {
        let mi = self.focused_monitor;
        let wi = self.monitors[mi].active_index();
        let ws = &self.monitors[mi].workspaces[wi];
        let label = self.workspace_label(mi, wi);
        if ws.columns.is_empty() {
            format!("{label} - empty")
        } else {
            format!("{label} - column {}/{}", ws.focused_column + 1, ws.columns.len())
        }
    }

    // MARK: Workspace lifecycle

    /// Each monitor keeps one empty trailing workspace at the bottom; other ordinary
    /// workspaces disappear once empty and inactive.
    pub fn maintain_workspaces(&mut self) {
        let has_minimized: HashSet<String> = self
            .windows
            .values()
            .filter(|w| w.minimized)
            .filter_map(|w| w.minimized_workspace.clone())
            .collect();
        for mi in 0..self.monitors.len() {
            let active = self.monitors[mi].active.clone();
            let workspaces = &mut self.monitors[mi].workspaces;
            let last = workspaces.len().saturating_sub(1);
            for (index, ws) in workspaces.iter_mut().enumerate() {
                if ws.kind == WorkspaceKind::Trailing && (!ws.is_empty() || index != last) {
                    ws.kind = WorkspaceKind::Ordinary;
                }
            }
            workspaces.retain(|ws| {
                !(ws.kind == WorkspaceKind::Ordinary
                    && ws.is_empty()
                    && ws.id != active
                    && !has_minimized.contains(&ws.id))
            });
            let needs_trailing = workspaces.last().is_none_or(|ws| !(ws.kind == WorkspaceKind::Trailing && ws.is_empty()));
            if needs_trailing {
                // An empty ordinary workspace at the bottom becomes the trailing one.
                if let Some(ws) = workspaces.last_mut().filter(|ws| ws.kind == WorkspaceKind::Ordinary && ws.is_empty()) {
                    ws.kind = WorkspaceKind::Trailing;
                } else {
                    let id = self.new_workspace_id();
                    self.monitors[mi].workspaces.push(Workspace::new(id, WorkspaceKind::Trailing));
                }
            }
            let monitor = &mut self.monitors[mi];
            if !monitor.workspaces.iter().any(|ws| ws.id == monitor.active) {
                monitor.active = monitor.workspaces[0].id.clone();
            }
        }
        self.focused_monitor = self.focused_monitor.min(self.monitors.len() - 1);
    }

    pub(super) fn activate(&mut self, monitor: usize, workspace: usize) {
        let id = self.monitors[monitor].workspaces[workspace].id.clone();
        let m = &mut self.monitors[monitor];
        if m.active != id {
            m.previous_workspace = Some(std::mem::replace(&mut m.active, id));
        }
        self.focused_monitor = monitor;
    }

    pub(super) fn repair_all(&mut self) {
        for mi in 0..self.monitors.len() {
            let space = self.space(mi);
            for ws in &mut self.monitors[mi].workspaces {
                ws.repair_scroll(&space);
            }
        }
    }

    pub(super) fn note_focus(&mut self, window: Option<WindowId>) {
        if window.is_some() && window != self.focused_window {
            if self.focused_window.is_some_and(|w| self.windows.contains_key(&w)) {
                self.previous_window = self.focused_window;
            }
            self.focused_window = window;
        }
    }

    /// Finishes a change: workspace upkeep, scroll repair, and focus on the selection.
    pub(super) fn settle(&mut self, effects: &mut Effects, move_focus: bool) {
        self.maintain_workspaces();
        self.repair_all();
        effects.relayout = true;
        if move_focus {
            let selected = self.selected_window();
            if selected.is_some() && selected != self.focused_window {
                effects.warp_pointer = self.config.input.mouse_follows_focus;
            }
            effects.focus = selected;
            self.note_focus(selected);
        }
    }

    pub fn cheatsheet_text(&self) -> String {
        let mut lines = vec![format!("Defi shortcuts (mod = {}; cmd = Windows key)", self.config.mod_value), String::new()];
        for binding in &self.config.bindings {
            lines.push(format!("{:<26} {}", binding.accelerator, binding.command_text));
        }
        lines.join("\n")
    }

    pub fn diagnostic_text(&self) -> String {
        let mut lines = Vec::new();
        for (mi, monitor) in self.monitors.iter().enumerate() {
            lines.push(format!("monitor {} {}{}", mi + 1, monitor.info.id, if mi == self.focused_monitor { " (focused)" } else { "" }));
            for (wi, ws) in monitor.workspaces.iter().enumerate() {
                let marker = if ws.id == monitor.active { "*" } else { " " };
                let columns: Vec<String> = ws
                    .columns
                    .iter()
                    .map(|c| format!("[{}]", c.windows.iter().map(|w| format!("{w:x}")).collect::<Vec<_>>().join(" ")))
                    .collect();
                lines.push(format!(
                    " {marker} {} {} offset {:.3} floating {}",
                    self.workspace_label(mi, wi),
                    columns.join(""),
                    ws.scroll_offset,
                    ws.floating.len()
                ));
            }
        }
        lines.join("\n")
    }
}

fn active_saved_layouts_from_config(config: &Config) -> HashMap<String, String> {
    let mut active = HashMap::new();
    for layout in &config.saved_layouts {
        if layout.active {
            let key = display_setup_key_from_names(layout.setup.split('+'));
            if !key.is_empty() {
                active.insert(key, layout.name.trim().to_string());
            }
        }
    }
    active
}
