use crate::commands::{Command, WorkspaceTarget};
use crate::layout::{Direction, FocusLayer, Space, WindowId, Workspace, WorkspaceKind};

use super::types::{Effects, State, Taken};

impl State {
    pub fn execute(&mut self, command: &Command) -> Effects {
        if !matches!(command, Command::CycleWindows(_)) {
            self.cycle_snapshot = None;
        }
        let mut effects = Effects::default();
        let mi = self.focused_monitor;
        let space = self.space(mi);
        match command {
            Command::FocusColumn(direction) => {
                let _ = self.active_workspace_mut(mi).focus_column(*direction, &space);
                self.promote_focused_on(mi);
            }
            Command::FocusColumnOrMonitor(direction) => {
                self.focus_column_or_monitor(mi, *direction, &space);
                self.promote_focused_on(self.focused_monitor);
            }
            Command::FocusWindow(direction) => {
                let _ = self.active_workspace_mut(mi).focus_window(*direction);
            }
            Command::FocusWindowOrWorkspace(direction) => self.focus_window_or_workspace(mi, *direction),
            Command::FocusWindowPrevious => {
                self.focus_previous_window();
                self.promote_focused_on(self.focused_monitor);
            }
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
                    let _ = ws.move_focused_window(*direction, &space);
                });
            }
            Command::MoveColumnOrToMonitor(direction) => self.move_column_or_to_monitor(mi, *direction, &space),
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
            Command::CycleWidth(direction) => self.cycle_focused_width(mi, *direction, &space),
            Command::MaximizeColumn => self.active_workspace_mut(mi).maximize_focused_column(&space),
            Command::SetColumnWidth(change) => self.active_workspace_mut(mi).set_focused_column_width(*change, &space),
            Command::ExpandColumnToAvailableWidth => self.active_workspace_mut(mi).expand_focused_column(&space),
            Command::SetWindowHeight(change) => self.active_workspace_mut(mi).set_focused_window_height(*change, &space),
            Command::ResetWindowHeight => self.active_workspace_mut(mi).reset_focused_window_height(),
            Command::SwitchPresetWindowHeight => self.active_workspace_mut(mi).switch_preset_window_height(&space),
            Command::CenterColumn => self.active_workspace_mut(mi).center_focused_column(&space),
            Command::CenterVisibleColumns => self.active_workspace_mut(mi).center_visible_columns(&space),
            Command::ToggleFloating => self.toggle_floating(mi),
            Command::ToggleFloatApp => {
                if let Some(app_id) = self.focused_app_id().map(str::to_owned) {
                    effects = self.toggle_float_app_for(&app_id);
                }
            }
            Command::JoinWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = ws.join_focused_window(*direction, &space);
                });
            }
            Command::UnjoinWindows => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = ws.unjoin_focused_window(Direction::Right, &space);
                });
            }
            Command::ConsumeOrExpelWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = ws.consume_or_expel_focused_window(*direction, &space);
                });
            }
            Command::SwapWindow(direction) => {
                self.with_tiled_workspace(mi, |ws| {
                    let _ = ws.swap_focused_window(*direction, &space);
                });
            }
            Command::ToggleCheatsheet => {
                effects.cheatsheet = true;
                return effects;
            }
            Command::ToggleOverview => {
                effects.notice = Some("The Overview is not part of the Windows version yet.".into());
                return effects;
            }
            Command::OpenSettings => {
                effects.open_settings = true;
                return effects;
            }
            Command::DiagnosticMark => {
                effects.notice = Some(self.diagnostic_text());
                return effects;
            }
            Command::TogglePause => {
                effects.toggle_pause = true;
                return effects;
            }
            Command::ReloadConfig => {
                effects.reload_config = true;
                return effects;
            }
            Command::Quit => {
                effects.quit = true;
                return effects;
            }
        }
        self.settle(&mut effects, true);
        effects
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
                let _ = self.active_workspace_mut(mi).focus_column(direction, space);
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
            let _ = self.active_workspace_mut(mi).focus_window(direction);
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
                let _ = self.active_workspace_mut(mi).move_focused_window(direction, space);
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
        let extra = self
            .active_workspace(mi)
            .selected_tiled_window()
            .and_then(|w| self.windows.get(&w))
            .and_then(|w| w.extra_cycle_width);
        self.active_workspace_mut(mi).cycle_focused_width(direction, extra, space);
    }

    /// The windows of a monitor's shown desktop in cycling order: columns left to right,
    /// each top to bottom, then the floating windows.
    pub fn desktop_windows(&self, monitor: usize) -> Vec<WindowId> {
        let ws = self.active_workspace(monitor);
        ws.columns
            .iter()
            .flat_map(|c| c.windows.iter().copied())
            .chain(ws.floating.iter().copied())
            .filter(|id| !self.windows.get(id).is_some_and(|w| w.minimized))
            .collect()
    }

    fn cycle_windows(&mut self, monitor: usize, direction: Direction) {
        let current_order = self.desktop_windows(monitor);
        if current_order.is_empty() {
            self.cycle_snapshot = None;
            return;
        }
        let ws_id = self.active_workspace(monitor).id.clone();
        let reuse = self.cycle_snapshot.as_ref().is_some_and(|(m, id, snap)| {
            *m == monitor
                && id == &ws_id
                && snap.len() == current_order.len()
                && snap.iter().all(|w| current_order.contains(w))
        });
        if !reuse {
            self.cycle_snapshot = Some((monitor, ws_id, current_order));
        }
        let order = self.cycle_snapshot.as_ref().unwrap().2.clone();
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
        self.promote_focused_on(monitor);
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
        self.cycle_snapshot = None;
        let mut effects = Effects::default();
        if let Some((mi, wi)) = self.locate(window) {
            self.activate(mi, wi);
            self.monitors[mi].workspaces[wi].select(window);
            self.promote_focused_on(mi);
            self.settle(&mut effects, true);
        }
        effects
    }

    /// A window clicked in the Window Rail: restores and focuses minimized windows,
    /// otherwise activates and selects the window.
    pub fn activate_from_rail(&mut self, window: WindowId) -> Effects {
        if self.windows.get(&window).is_some_and(|w| w.minimized) {
            let mut effects = self.window_restored(window);
            if effects.relayout {
                effects.restore = Some(window);
            }
            effects
        } else {
            self.choose_window(window)
        }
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
            ws.remove_window(window, &space);
            return Some(Taken::Floating(window));
        }
        let source_strip_width = ws.strip(&space).width;
        let column = ws.take_focused_column(window_only, &space)?;
        Some(Taken::Column(column, source_strip_width))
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
            Taken::Column(column, source_width) => ws.insert_taken_column(column, source_width, focus, &space),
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
