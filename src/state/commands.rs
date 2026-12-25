use crate::commands::{Command, WorkspaceTarget};
use crate::layout::{
    center_column, center_visible_columns, claim_column_width, consume_or_expel_focused_window,
    cycle_width, expand_column_to_available_width, focus_column, focus_window, horizontal_gaps,
    join_focused_window, maximize_column, move_focused_window, remove_window, repair_scroll,
    reset_window_height, scale_pixel_widths, set_width, set_window_height, swap_focused_window,
    switch_preset_window_height, unjoin_focused_window, Column, Direction, FocusLayer, Space,
    WindowId, Workspace, WorkspaceKind,
};

use super::types::{Effects, State, Taken};

impl State {
    pub fn execute(&mut self, command: &Command) -> Effects {
        let mut effects = Effects::default();
        let mi = self.focused_monitor;
        let space = self.space(mi);
        match command {
            Command::ToggleCheatsheet => effects.cheatsheet = true,
            Command::ToggleOverview => {
                effects.notice = Some("The Overview is not part of the Windows version yet.".into());
            }
            Command::OpenSettings => effects.open_settings = true,
            Command::DiagnosticMark => effects.notice = Some(self.diagnostic_text()),
            Command::TogglePause => effects.toggle_pause = true,
            Command::ReloadConfig => effects.reload_config = true,
            Command::Quit => effects.quit = true,
            _ => {
                self.apply_layout_command(mi, &space, command, &mut effects);
                self.settle(&mut effects, true);
            }
        }
        effects
    }

    fn apply_layout_command(&mut self, mi: usize, space: &Space, command: &Command, effects: &mut Effects) {
        match command {
            Command::FocusColumn(direction) => {
                let _ = focus_column(self.active_workspace_mut(mi), *direction, space);
            }
            Command::FocusColumnOrMonitor(direction) => self.focus_column_or_monitor(mi, *direction, space),
            Command::FocusWindow(direction) => {
                let _ = focus_window(self.active_workspace_mut(mi), *direction);
            }
            Command::FocusWindowOrWorkspace(direction) => self.focus_window_or_workspace(mi, *direction),
            Command::FocusWindowPrevious => self.focus_previous_window(),
            Command::CycleWindows(direction) => self.cycle_windows(mi, *direction),
            Command::FocusFloating(direction) => self.focus_floating(mi, *direction),
            Command::ActivateFloating => {
                let ws = self.active_workspace_mut(mi);
                if !ws.floating.is_empty() {
                    ws.focused_layer = FocusLayer::Floating;
                }
            }
            Command::MoveColumn(direction) | Command::MoveWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = move_focused_window(ws, *direction, space);
                });
            }
            Command::MoveColumnOrToMonitor(direction) => self.move_column_or_to_monitor(mi, *direction, space),
            Command::MoveColumnToMonitor(direction) => {
                if let Some(target) = self.monitor_in_direction(mi, *direction) {
                    self.move_column_to_monitor(mi, target, false);
                }
            }
            Command::MoveWindowToMonitor(direction) => {
                if let Some(target) = self.monitor_in_direction(mi, *direction) {
                    self.move_column_to_monitor(mi, target, true);
                }
            }
            Command::FocusMonitor(direction) => {
                if let Some(target) = self.monitor_in_direction(mi, *direction) {
                    self.focused_monitor = target;
                }
            }
            Command::FocusWorkspace(target) => self.focus_workspace(mi, target),
            Command::MoveColumnToWorkspace(target, follow) => self.move_to_workspace(mi, target, *follow, false),
            Command::MoveWindowToWorkspace(target, follow) => self.move_to_workspace(mi, target, *follow, true),
            Command::ReorderWorkspace(direction) => self.reorder_workspace(mi, *direction),
            Command::MoveWorkspaceToMonitor(direction) => self.move_workspace_to_monitor(mi, *direction),
            Command::CycleWidth(direction) => self.cycle_focused_width(mi, *direction, space),
            Command::MaximizeColumn => {
                self.claim_focused_width(mi, space);
                let default = space.settings.default_column_width;
                if let Some(column) = self.focused_column_mut(mi) {
                    maximize_column(column, default);
                }
            }
            Command::SetColumnWidth(change) => {
                self.claim_focused_width(mi, space);
                let (strip_width, gaps) = (space.strip().width, horizontal_gaps(&space.settings));
                if let Some(column) = self.focused_column_mut(mi) {
                    set_width(column, *change, strip_width, gaps);
                }
            }
            Command::ExpandColumnToAvailableWidth => {
                expand_column_to_available_width(self.active_workspace_mut(mi), space);
            }
            Command::SetWindowHeight(change) => {
                let height = space.viewport.height;
                if let Some(column) = self.focused_column_mut(mi) {
                    set_window_height(column, *change, height, &space.settings);
                }
            }
            Command::ResetWindowHeight => {
                if let Some(column) = self.focused_column_mut(mi) {
                    reset_window_height(column);
                }
            }
            Command::SwitchPresetWindowHeight => {
                let presets = space.settings.preset_window_heights.clone();
                if let Some(column) = self.focused_column_mut(mi) {
                    switch_preset_window_height(column, &presets);
                }
            }
            Command::CenterColumn => center_column(self.active_workspace_mut(mi), space),
            Command::CenterVisibleColumns => center_visible_columns(self.active_workspace_mut(mi), space),
            Command::ToggleFloating => self.toggle_floating(mi),
            Command::ToggleFloatApp => {
                if let Some(app_id) = self.focused_app_id().map(str::to_owned) {
                    *effects = self.toggle_float_app_for(&app_id);
                }
            }
            Command::JoinWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = join_focused_window(ws, *direction, space);
                });
            }
            Command::UnjoinWindows => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = unjoin_focused_window(ws, Direction::Right, space);
                });
            }
            Command::ConsumeOrExpelWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = consume_or_expel_focused_window(ws, *direction, space);
                });
            }
            Command::SwapWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = swap_focused_window(ws, *direction, space);
                });
            }
            Command::ToggleCheatsheet
            | Command::ToggleOverview
            | Command::OpenSettings
            | Command::DiagnosticMark
            | Command::TogglePause
            | Command::ReloadConfig
            | Command::Quit => {}
        }
    }

    fn with_tiled_workspace(&mut self, monitor: usize, action: impl FnOnce(&mut Workspace)) {
        let ws = self.active_workspace_mut(monitor);
        if ws.focused_layer == FocusLayer::Tiled {
            action(ws);
        }
    }

    fn focus_column_or_monitor(&mut self, mi: usize, direction: Direction, space: &Space) {
        let ws = self.active_workspace(mi);
        let at_edge = ws.columns.is_empty()
            || (direction == Direction::Left && ws.focused_column == 0)
            || (direction == Direction::Right && ws.focused_column + 1 >= ws.columns.len());
        match self.monitor_in_direction(mi, direction).filter(|_| at_edge) {
            Some(target) => self.focused_monitor = target,
            None => {
                let _ = focus_column(self.active_workspace_mut(mi), direction, space);
            }
        }
    }

    fn focus_window_or_workspace(&mut self, mi: usize, direction: Direction) {
        let ws = self.active_workspace(mi);
        let column = ws.columns.get(ws.focused_column);
        let at_end = ws.focused_layer == FocusLayer::Floating
            || column.is_none_or(|c| match direction {
                Direction::Up => c.focused_window == 0,
                _ => c.focused_window + 1 >= c.windows.len(),
            });
        if at_end {
            self.focus_workspace(mi, &WorkspaceTarget::Relative(direction));
        } else {
            let _ = focus_window(self.active_workspace_mut(mi), direction);
        }
    }

    fn focus_previous_window(&mut self) {
        if let Some(previous) = self.previous_window.filter(|w| self.windows.contains_key(w)) {
            if let Some((pm, pw)) = self.locate(previous) {
                self.activate(pm, pw);
                self.monitors[pm].workspaces[pw].select(previous);
            }
        }
    }

    fn focus_floating(&mut self, mi: usize, direction: Direction) {
        let ws = self.active_workspace_mut(mi);
        if ws.floating.is_empty() {
            return;
        }
        let count = ws.floating.len();
        let was_floating = ws.focused_layer == FocusLayer::Floating;
        ws.focused_layer = FocusLayer::Floating;
        ws.focused_floating = match direction {
            Direction::First => 0,
            Direction::Last => count - 1,
            _ if !was_floating => ws.focused_floating.min(count - 1),
            Direction::Next | Direction::Right | Direction::Down => (ws.focused_floating + 1) % count,
            _ => (ws.focused_floating + count - 1) % count,
        };
    }

    fn move_column_or_to_monitor(&mut self, mi: usize, direction: Direction, space: &Space) {
        let ws = self.active_workspace(mi);
        let at_edge = (direction == Direction::Left && ws.focused_column == 0)
            || (direction == Direction::Right && ws.focused_column + 1 >= ws.columns.len());
        match self.monitor_in_direction(mi, direction).filter(|_| at_edge && !ws.columns.is_empty()) {
            Some(target) => self.move_column_to_monitor(mi, target, false),
            None => {
                let _ = move_focused_window(self.active_workspace_mut(mi), direction, space);
            }
        }
    }

    fn reorder_workspace(&mut self, mi: usize, direction: Direction) {
        let monitor = &mut self.monitors[mi];
        let index = monitor.active_index();
        let target = match direction {
            Direction::Up => index.checked_sub(1),
            _ => Some(index + 1),
        };
        if let Some(target) = target.filter(|t| *t < monitor.workspaces.len()) {
            let movable = |ws: &Workspace| ws.kind != WorkspaceKind::Trailing;
            if movable(&monitor.workspaces[index]) && movable(&monitor.workspaces[target]) {
                monitor.workspaces.swap(index, target);
            }
        }
    }

    fn move_workspace_to_monitor(&mut self, mi: usize, direction: Direction) {
        let Some(target) = self.monitor_in_direction(mi, direction) else { return };
        let index = self.monitors[mi].active_index();
        let ws = &self.monitors[mi].workspaces[index];
        if ws.kind == WorkspaceKind::Trailing && ws.is_empty() {
            return;
        }
        let ws = self.monitors[mi].workspaces.remove(index);
        let fallback = index.min(self.monitors[mi].workspaces.len() - 1);
        self.monitors[mi].active = self.monitors[mi].workspaces[fallback].id.clone();
        let at = self.monitors[target].workspaces.len().saturating_sub(1);
        let id = ws.id.clone();
        // Moved on purpose: it no longer goes back to a monitor that left.
        for departed in &mut self.departed {
            departed.workspaces.retain(|w| *w != id);
        }
        self.departed.retain(|d| !d.workspaces.is_empty());
        self.monitors[target].workspaces.insert(at, ws);
        let m = &mut self.monitors[target];
        m.previous_workspace = Some(std::mem::replace(&mut m.active, id));
        self.focused_monitor = target;
    }

    fn cycle_focused_width(&mut self, mi: usize, direction: Direction, space: &Space) {
        self.claim_focused_width(mi, space);
        let strip_width = space.strip().width;
        let extra = self
            .active_workspace(mi)
            .selected_tiled_window()
            .and_then(|w| self.windows.get(&w))
            .and_then(|w| w.extra_cycle_width);
        let mut presets = space.settings.preset_column_widths.clone();
        if let Some(extra) = extra {
            if !presets.iter().any(|p| (p - extra).abs() < f64::EPSILON) {
                presets.push(extra);
                presets.sort_by(|a, b| a.partial_cmp(b).unwrap());
            }
        }
        if let Some(column) = self.focused_column_mut(mi) {
            cycle_width(column, direction, &presets, Some(strip_width));
        }
    }

    /// The windows of a monitor's shown desktop in cycling order: columns left to right,
    /// each top to bottom, then the floating windows.
    pub fn desktop_windows(&self, monitor: usize) -> Vec<WindowId> {
        let ws = self.active_workspace(monitor);
        ws.columns.iter().flat_map(|c| c.windows.iter().copied()).chain(ws.floating.iter().copied()).collect()
    }

    fn cycle_windows(&mut self, monitor: usize, direction: Direction) {
        let order = self.desktop_windows(monitor);
        if order.is_empty() {
            return;
        }
        let ws = self.active_workspace(monitor);
        let current = match ws.focused_layer {
            FocusLayer::Floating => ws.selected_floating_window(),
            FocusLayer::Tiled => ws.selected_tiled_window(),
        };
        let count = order.len();
        let index = current.and_then(|w| order.iter().position(|&id| id == w));
        let next = match (index, direction) {
            (None, Direction::Previous) => count - 1,
            (None, _) => 0,
            (Some(i), Direction::Previous) => (i + count - 1) % count,
            (Some(i), _) => (i + 1) % count,
        };
        self.focused_monitor = monitor;
        self.active_workspace_mut(monitor).select(order[next]);
    }

    /// Cycling with the mouse wheel acts on the desktop under the pointer.
    pub fn cycle_windows_at(&mut self, x: f64, y: f64, direction: Direction) -> Effects {
        if let Some(monitor) = self.monitor_at(x, y) {
            self.focused_monitor = monitor;
        }
        let effects = self.execute(&Command::CycleWindows(direction));
        // The pointer is on the wheel; moving it would fight the next turn.
        Effects { warp_pointer: false, ..effects }
    }

    /// A window picked from the tray's window list.
    pub fn choose_window(&mut self, window: WindowId) -> Effects {
        let mut effects = Effects::default();
        if let Some((mi, wi)) = self.locate(window) {
            self.activate(mi, wi);
            self.monitors[mi].workspaces[wi].select(window);
            self.settle(&mut effects, true);
        }
        effects
    }

    fn claim_focused_width(&mut self, monitor: usize, space: &Space) {
        let ws = self.active_workspace_mut(monitor);
        if ws.focused_layer == FocusLayer::Tiled {
            let index = ws.focused_column;
            claim_column_width(ws, index, space);
        }
    }

    fn focused_column_mut(&mut self, monitor: usize) -> Option<&mut Column> {
        let ws = self.active_workspace_mut(monitor);
        if ws.focused_layer == FocusLayer::Floating {
            return None;
        }
        let index = ws.focused_column;
        ws.columns.get_mut(index)
    }

    fn resolve_target(&self, monitor: usize, target: &WorkspaceTarget) -> Option<(usize, usize)> {
        let m = &self.monitors[monitor];
        let index = m.active_index();
        match target {
            WorkspaceTarget::Relative(Direction::Up) => index.checked_sub(1).map(|wi| (monitor, wi)),
            WorkspaceTarget::Relative(_) => (index + 1 < m.workspaces.len()).then_some((monitor, index + 1)),
            WorkspaceTarget::Position(position) => Some((monitor, (position - 1).min(m.workspaces.len() - 1))),
            WorkspaceTarget::Named(name) => self.find_workspace(name),
            WorkspaceTarget::LastActive => m
                .previous_workspace
                .as_ref()
                .and_then(|id| m.workspaces.iter().position(|ws| &ws.id == id))
                .map(|wi| (monitor, wi)),
        }
    }

    fn focus_workspace(&mut self, monitor: usize, target: &WorkspaceTarget) {
        if let Some((mi, wi)) = self.resolve_target(monitor, target) {
            self.activate(mi, wi);
        }
    }

    /// Takes the focused column, or only its focused window, out of a monitor's active
    /// workspace, with the width it had on that monitor.
    pub(super) fn take_focused(&mut self, monitor: usize, window_only: bool) -> Option<Taken> {
        let space = self.space(monitor);
        let ws = self.active_workspace_mut(monitor);
        if ws.focused_layer == FocusLayer::Floating {
            let window = ws.selected_floating_window()?;
            remove_window(ws, window, &space);
            return Some(Taken::Floating(window));
        }
        let index = ws.focused_column;
        if index >= ws.columns.len() {
            return None;
        }
        let column = if window_only && ws.columns[index].windows.len() > 1 {
            let source = &ws.columns[index];
            let window = source.focused_window_id()?;
            let carried = Column { automatic_width: source.automatic_width, ..Column::new(window, source.width) };
            remove_window(ws, window, &space);
            carried
        } else {
            let column = ws.columns.remove(index);
            ws.focused_column = ws.focused_column.min(ws.columns.len().saturating_sub(1));
            repair_scroll(ws, &space);
            column
        };
        Some(Taken::Column(column, space.strip().width))
    }

    pub(super) fn put(&mut self, monitor: usize, workspace: usize, taken: Taken, focus: bool) -> Option<WindowId> {
        let space = self.space(monitor);
        let ws = &mut self.monitors[monitor].workspaces[workspace];
        match taken {
            Taken::Floating(window) => {
                ws.floating.push(window);
                if focus {
                    ws.focused_floating = ws.floating.len() - 1;
                    ws.focused_layer = FocusLayer::Floating;
                }
                Some(window)
            }
            Taken::Column(mut column, source_width) => {
                scale_pixel_widths(&mut column, space.strip().width / source_width.max(1.0));
                let window = column.focused_window_id();
                let index = if ws.columns.is_empty() { 0 } else { (ws.focused_column + 1).min(ws.columns.len()) };
                ws.columns.insert(index, column);
                if focus || ws.columns.len() == 1 {
                    ws.focused_column = index;
                    ws.focused_layer = FocusLayer::Tiled;
                } else if index <= ws.focused_column {
                    ws.focused_column += 1;
                }
                repair_scroll(ws, &space);
                window
            }
        }
    }

    fn move_to_workspace(&mut self, monitor: usize, target: &WorkspaceTarget, follow: bool, window_only: bool) {
        let Some((tm, tw)) = self.resolve_target(monitor, target) else { return };
        if (tm, tw) == (monitor, self.monitors[monitor].active_index()) {
            return;
        }
        let target_id = self.monitors[tm].workspaces[tw].id.clone();
        let Some(taken) = self.take_focused(monitor, window_only) else { return };
        // Taking a column may not remove workspaces, so the target index still holds.
        let tw = self.monitors[tm].workspaces.iter().position(|ws| ws.id == target_id).unwrap_or(tw);
        self.put(tm, tw, taken, follow);
        if follow {
            self.activate(tm, tw);
        }
    }

    fn move_column_to_monitor(&mut self, monitor: usize, target: usize, window_only: bool) {
        let Some(taken) = self.take_focused(monitor, window_only) else { return };
        let tw = self.monitors[target].active_index();
        self.put(target, tw, taken, true);
        self.focused_monitor = target;
    }
}
