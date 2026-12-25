use crate::config::display_setup_key_from_names;
use crate::layout::{Direction, Workspace, WorkspaceKind};

use super::types::{DepartedMonitor, Monitor, MonitorInfo, State};

impl State {
    /// Canonical key for the currently connected **Display Setup**.
    pub fn display_setup_key(&self) -> String {
        display_setup_key_from_names(self.monitors.iter().map(|m| m.info.name.as_str()))
    }

    /// Switches the active **Saved Layout** for the current **Display Setup** without
    /// modifying presets belonging to other setups.
    pub fn activate_saved_layout(&mut self, name: &str) -> bool {
        let setup = self.display_setup_key();
        let Some(selected) = self.config.find_saved_layout(&setup, Some(name)).map(|l| l.name.trim().to_string()) else {
            return false;
        };
        self.active_saved_layouts.insert(setup, selected);
        self.repair_all();
        true
    }
    /// Displays came or went: surviving monitors keep their workspaces, and the
    /// workspaces of a vanished one move to the primary monitor.
    /// The monitors changed. A monitor that went away hands its workspaces to the
    /// primary and is remembered; when it comes back (same device name, or the same
    /// position and size if Windows renumbered it after waking), those workspaces and
    /// their windows return to it, with the workspace it was showing active again.
    pub fn set_monitors(&mut self, infos: Vec<MonitorInfo>) {
        if infos.is_empty() {
            return;
        }
        let focused_id = self.monitors.get(self.focused_monitor).map(|m| m.info.id.clone());
        let mut infos = infos;
        infos.sort_by(|a, b| (a.frame.x, a.frame.y).partial_cmp(&(b.frame.x, b.frame.y)).unwrap());
        let mut old = std::mem::take(&mut self.monitors);
        let mut monitors: Vec<Monitor> = Vec::new();
        let mut returning: Vec<(usize, DepartedMonitor)> = Vec::new();

        for info in infos {
            if let Some(index) = old.iter().position(|m| m.info.id == info.id) {
                let mut monitor = old.remove(index);
                monitor.info = info;
                monitors.push(monitor);
            } else {
                let by_id = self.departed.iter().position(|d| d.info.id == info.id);
                let by_frame = || self.departed.iter().position(|d| d.info.frame == info.frame);
                if let Some(index) = by_id.or_else(by_frame) {
                    returning.push((monitors.len(), self.departed.remove(index)));
                }
                let id = self.new_workspace_id();
                monitors.push(Monitor {
                    info,
                    workspaces: vec![Workspace::new(id.clone(), WorkspaceKind::Trailing)],
                    active: id,
                    previous_workspace: None,
                });
            }
        }

        let primary = monitors.iter().position(|m| m.info.primary).unwrap_or(0);
        for orphan in old {
            let active = orphan.active.clone();
            let mut handed = Vec::new();
            for ws in orphan.workspaces.into_iter().filter(|ws| !ws.is_empty() || ws.kind == WorkspaceKind::Named) {
                handed.push(ws.id.clone());
                let target = &mut monitors[primary].workspaces;
                let at = target.len().saturating_sub(1);
                target.insert(at, ws);
            }
            if !handed.is_empty() {
                self.departed.retain(|d| d.info.id != orphan.info.id);
                self.departed.push(DepartedMonitor { info: orphan.info, workspaces: handed, active });
            }
        }

        for (index, departed) in returning {
            restore_departed_monitor(&mut monitors, index, departed);
        }

        self.monitors = monitors;
        self.focused_monitor = focused_id
            .and_then(|id| self.monitors.iter().position(|m| m.info.id == id))
            .unwrap_or(self.focused_monitor)
            .min(self.monitors.len() - 1);
        self.maintain_workspaces();
        self.repair_all();
    }

    pub fn monitor_at(&self, x: f64, y: f64) -> Option<usize> {
        self.monitors.iter().position(|m| m.info.frame.contains_point(x, y))
    }

    /// The nearest monitor whose centre lies in that direction.
    pub fn monitor_in_direction(&self, from: usize, direction: Direction) -> Option<usize> {
        let origin = self.monitors[from].info.frame;
        let (ox, oy) = (origin.center_x(), origin.center_y());
        self.monitors
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != from)
            .filter_map(|(index, m)| {
                let (dx, dy) = (m.info.frame.center_x() - ox, m.info.frame.center_y() - oy);
                let ahead = match direction {
                    Direction::Left => dx < 0.0 && dx.abs() >= dy.abs() * 0.5,
                    Direction::Right => dx > 0.0 && dx.abs() >= dy.abs() * 0.5,
                    Direction::Up => dy < 0.0 && dy.abs() >= dx.abs() * 0.5,
                    Direction::Down => dy > 0.0 && dy.abs() >= dx.abs() * 0.5,
                    _ => false,
                };
                ahead.then_some((index, dx * dx + dy * dy))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(index, _)| index)
    }
}

fn restore_departed_monitor(monitors: &mut [Monitor], index: usize, departed: DepartedMonitor) {
    for id in &departed.workspaces {
        let Some(from) = monitors.iter().position(|m| m.workspaces.iter().any(|ws| &ws.id == id)) else {
            continue;
        };
        if from == index {
            continue;
        }
        let at = monitors[from].workspaces.iter().position(|ws| &ws.id == id).unwrap();
        let ws = monitors[from].workspaces.remove(at);
        if monitors[from].active == *id {
            let fallback = monitors[from]
                .previous_workspace
                .clone()
                .filter(|p| monitors[from].workspaces.iter().any(|w| &w.id == p));
            monitors[from].active = fallback.unwrap_or_else(|| monitors[from].workspaces[0].id.clone());
        }
        let target = &mut monitors[index].workspaces;
        let at = target.len().saturating_sub(1);
        target.insert(at, ws);
    }
    let monitor = &mut monitors[index];
    monitor.active = if monitor.workspaces.iter().any(|ws| ws.id == departed.active) {
        departed.active
    } else {
        monitor.workspaces[0].id.clone()
    };
}
