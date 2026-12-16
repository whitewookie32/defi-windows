//! Monitors, their workspace stacks, managed windows, and the command reducer. Ported
//! in spirit from Defi's `DefiRuntime` (`RuntimeState.swift`, `CommandReducer.swift`,
//! `WorkspaceCommands.swift`); platform code feeds it native events and applies the
//! placements it plans.

use std::collections::HashMap;

use crate::classify::Classification;
use crate::commands::{Command, WorkspaceTarget};
use crate::config::{Config, DYNAMIC_WORKSPACE_PREFIX};
use crate::geometry::Rect;
use crate::layout::{self, *};
use crate::parking::{clip_to_display, contained_parked_frame, is_parked, parked_frame, Placement};

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Stable identity, the display device name on Windows (`\\.\DISPLAY1`).
    pub id: String,
    pub name: String,
    pub frame: Rect,
    /// The frame minus the taskbar.
    pub work_area: Rect,
    /// Pixels per logical pixel: 1.5 at 144 DPI.
    pub scale: f64,
    pub primary: bool,
}

fn restored_float_frame(original: Rect, viewport: Rect) -> Rect {
    if original.width >= viewport.width * 0.9 || original.height >= viewport.height * 0.9 {
        let width = viewport.width * 0.7;
        let height = viewport.height * 0.7;
        Rect::new(viewport.x + (viewport.width - width) / 2.0, viewport.y + (viewport.height - height) / 2.0, width, height)
    } else {
        original
    }
}

fn app_basename(app_id: &str) -> String {
    app_id.rsplit(['\\', '/']).next().unwrap_or(app_id).trim().to_owned()
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub info: MonitorInfo,
    pub workspaces: Vec<Workspace>,
    pub active: String,
    pub previous_workspace: Option<String>,
}

impl Monitor {
    pub fn active_index(&self) -> usize {
        self.workspaces.iter().position(|ws| ws.id == self.active).unwrap_or(0)
    }
}

/// A monitor that went away (sleep, a cable, a dock): where it was and which of its
/// workspaces were handed to the primary, so they go back when it returns.
#[derive(Clone, Debug, PartialEq)]
pub struct DepartedMonitor {
    pub info: MonitorInfo,
    pub workspaces: Vec<String>,
    pub active: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManagedWindow {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    pub class: String,
    pub original_frame: Rect,
    pub base_floating: bool,
    pub window_rule_override: Option<bool>,
    pub manual_floating_override: Option<bool>,
    pub floating_frame: Option<Rect>,
    /// The window's own size, kept inside its tile under `intrinsic_size`.
    pub intrinsic_size: Option<(f64, f64)>,
    /// A rule's `initial_column_width` that `cycle-width` also steps through.
    pub extra_cycle_width: Option<f64>,
}

/// A window the platform has seen appear.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWindow {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    pub class: String,
    pub frame: Rect,
    pub classification: Classification,
    pub owner: Option<WindowId>,
    /// Whether it has keyboard focus as it appears.
    pub focused: bool,
    /// Found while Defi started, rather than opened later.
    pub at_startup: bool,
}

/// What the platform should do after a change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub relayout: bool,
    /// Give keyboard focus to this window.
    pub focus: Option<WindowId>,
    /// Move the pointer to the focused window (`mouse_follows_focus`).
    pub warp_pointer: bool,
    pub cheatsheet: bool,
    pub notice: Option<String>,
    pub open_settings: bool,
    pub toggle_pause: bool,
    pub reload_config: bool,
    pub toggle_float_app: Option<String>,
    pub quit: bool,
}

pub struct State {
    pub config: Config,
    pub monitors: Vec<Monitor>,
    pub focused_monitor: usize,
    pub windows: HashMap<WindowId, ManagedWindow>,
    pub focused_window: Option<WindowId>,
    pub previous_window: Option<WindowId>,
    pub departed: Vec<DepartedMonitor>,
    next_ordinary: u64,
}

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
        let mut state = State {
            config,
            monitors,
            focused_monitor: primary,
            windows: HashMap::new(),
            focused_window: None,
            previous_window: None,
            departed: Vec::new(),
            next_ordinary: 1,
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
        self.repair_all();
    }

    pub fn focused_app_id(&self) -> Option<&str> {
        self.focused_window.and_then(|window| self.windows.get(&window)).map(|window| window.app_id.as_str())
    }

    pub fn toggle_float_app_for(&mut self, app_id: &str) -> Effects {
        let app_id = app_basename(app_id);
        if app_id.is_empty() { return Effects::default() }
        self.toggle_float_app(&app_id);
        self.maintain_workspaces();
        self.repair_all();
        Effects { relayout: true, toggle_float_app: Some(app_id), ..Effects::default() }
    }

    fn default_floating(&self, window: WindowId) -> bool {
        let Some(managed) = self.windows.get(&window) else { return false };
        let decision = self.config.decision(&managed.app_id, &managed.title, &managed.class);
        decision.window_override.unwrap_or_else(|| self.config.is_floating_app(&managed.app_id) || managed.base_floating)
    }

    fn reevaluate_windows(&mut self) {
        let targets: Vec<(WindowId, bool, Option<bool>, bool)> = self.windows.values().map(|window| {
            let decision = self.config.decision(&window.app_id, &window.title, &window.class);
            let rule_changed = decision.window_override != window.window_rule_override;
            let manual = if rule_changed { None } else { window.manual_floating_override };
            let floating = manual.unwrap_or_else(|| decision.window_override.unwrap_or_else(|| {
                self.config.is_floating_app(&window.app_id) || window.base_floating
            }));
            (window.id, floating, decision.window_override, rule_changed)
        }).collect();
        for (id, floating, window_rule_override, rule_changed) in targets {
            if let Some(window) = self.windows.get_mut(&id) {
                window.window_rule_override = window_rule_override;
                if rule_changed { window.manual_floating_override = None; }
            }
            self.move_window_layer(id, floating);
        }
    }

    fn move_window_layer(&mut self, window: WindowId, floating: bool) {
        let Some((mi, wi)) = self.locate(window) else { return };
        let current_floating = self.monitors[mi].workspaces[wi].floating.contains(&window);
        if current_floating == floating { return }
        let space = self.space(mi);
        let selected = self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        layout::remove_window(&mut self.monitors[mi].workspaces[wi], window, &space);
        if floating {
            let original = self.windows.get(&window).map(|w| w.original_frame).unwrap_or(space.viewport);
            let frame = restored_float_frame(original, space.viewport);
            let ws = &mut self.monitors[mi].workspaces[wi];
            ws.floating.push(window);
            if selected || ws.columns.is_empty() {
                ws.focused_floating = ws.floating.len() - 1;
                ws.focused_layer = FocusLayer::Floating;
            }
            if let Some(managed) = self.windows.get_mut(&window) { managed.floating_frame = Some(frame); }
        } else {
            let ws = &mut self.monitors[mi].workspaces[wi];
            let focus = selected || ws.columns.is_empty();
            insert_new_window(ws, Column::automatic(window, self.config.layout.default_column_width), focus, &space);
            if selected { ws.focused_layer = FocusLayer::Tiled; }
            if let Some(managed) = self.windows.get_mut(&window) { managed.floating_frame = None; }
        }
    }

    fn new_workspace_id(&mut self) -> String {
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
        Space {
            viewport: Rect::new(work.x, work.y + top, work.width, (work.height - top - bottom).max(1.0)),
            settings: self.config.layout_settings().scaled(info.scale),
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

    fn active_workspace_mut(&mut self, monitor: usize) -> &mut Workspace {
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
        for mi in 0..self.monitors.len() {
            let active = self.monitors[mi].active.clone();
            let workspaces = &mut self.monitors[mi].workspaces;
            let last = workspaces.len().saturating_sub(1);
            for (index, ws) in workspaces.iter_mut().enumerate() {
                if ws.kind == WorkspaceKind::Trailing && (!ws.is_empty() || index != last) {
                    ws.kind = WorkspaceKind::Ordinary;
                }
            }
            workspaces.retain(|ws| !(ws.kind == WorkspaceKind::Ordinary && ws.is_empty() && ws.id != active));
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

    fn activate(&mut self, monitor: usize, workspace: usize) {
        let id = self.monitors[monitor].workspaces[workspace].id.clone();
        let m = &mut self.monitors[monitor];
        if m.active != id {
            m.previous_workspace = Some(std::mem::replace(&mut m.active, id));
        }
        self.focused_monitor = monitor;
    }

    fn repair_all(&mut self) {
        for mi in 0..self.monitors.len() {
            let space = self.space(mi);
            for ws in &mut self.monitors[mi].workspaces {
                repair_scroll(ws, &space);
            }
        }
    }

    fn note_focus(&mut self, window: Option<WindowId>) {
        if window.is_some() && window != self.focused_window {
            if self.focused_window.is_some_and(|w| self.windows.contains_key(&w)) {
                self.previous_window = self.focused_window;
            }
            self.focused_window = window;
        }
    }

    /// Finishes a change: workspace upkeep, scroll repair, and focus on the selection.
    fn settle(&mut self, effects: &mut Effects, move_focus: bool) {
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

    // MARK: Native events

    pub fn window_opened(&mut self, new: NewWindow) -> Effects {
        let mut effects = Effects::default();
        if self.windows.contains_key(&new.id) {
            return effects;
        }
        let decision = self.config.decision(&new.app_id, &new.title, &new.class);
        let classification = crate::classify::with_rule(new.classification, decision.floating, decision.force_tiling);
        if !matches!(classification, Classification::Tile | Classification::Float) {
            return effects;
        }
        let owner_location = new.owner.and_then(|owner| self.locate(owner));
        let floating = classification == Classification::Float;
        let (mi, wi) = if let Some(location) = owner_location {
            location
        } else if let Some(location) = decision.workspace.as_deref().and_then(|name| self.find_workspace(name)) {
            location
        } else {
            let by_rule = decision.monitor.as_ref().and_then(|wanted| {
                let wanted = wanted.to_lowercase();
                self.monitors.iter().position(|m| m.info.name.to_lowercase() == wanted || m.info.id.to_lowercase() == wanted)
            });
            let mi = by_rule.or_else(|| self.monitor_at(new.frame.center_x(), new.frame.center_y())).unwrap_or(self.focused_monitor);
            (mi, self.monitors[mi].active_index())
        };
        let space = self.space(mi);
        let focus_new = new.focused && decision.open_focused != Some(false);
        let follow = !self.is_active(mi, wi) && focus_new && (decision.follow_focus || decision.open_focused == Some(true));
        let previous_selection = self.selected_window();

        self.windows.insert(
            new.id,
            ManagedWindow {
                id: new.id,
                app_id: new.app_id.clone(),
                title: new.title.clone(),
                class: new.class.clone(),
                original_frame: new.frame,
                base_floating: new.classification == Classification::Float,
                window_rule_override: decision.window_override,
                manual_floating_override: None,
                floating_frame: floating.then_some(new.frame),
                intrinsic_size: decision.intrinsic_size.then_some((new.frame.width, new.frame.height)),
                extra_cycle_width: decision.initial_column_width.filter(|_| decision.include_initial_width_in_cycle),
            },
        );
        let ws = &mut self.monitors[mi].workspaces[wi];
        if floating {
            ws.floating.push(new.id);
            if focus_new || ws.columns.is_empty() {
                ws.focused_floating = ws.floating.len() - 1;
                if focus_new {
                    ws.focused_layer = FocusLayer::Floating;
                }
            }
        } else {
            let column = if decision.intrinsic_size {
                Column::new(new.id, ColumnWidth::Pixels(new.frame.width + horizontal_gaps(&space.settings)))
            } else if let Some(width) = decision.initial_column_width {
                Column::new(new.id, ColumnWidth::Fraction(width))
            } else {
                Column::automatic(new.id, space.settings.default_column_width)
            };
            if new.at_startup {
                ws.columns.push(column);
                if focus_new {
                    ws.focused_column = ws.columns.len() - 1;
                    ws.focused_layer = FocusLayer::Tiled;
                }
            } else {
                let focus_inserted = focus_new || ws.columns.is_empty();
                insert_new_window(ws, column, focus_inserted, &space);
            }
        }
        if follow {
            self.activate(mi, wi);
        }
        let shown = self.is_active(mi, wi);
        if focus_new && shown {
            self.focused_monitor = mi;
            self.note_focus(Some(new.id));
        }
        self.maintain_workspaces();
        self.repair_all();
        effects.relayout = true;
        if new.focused && (!focus_new || !shown) {
            // Opened without focus, or in the background: focus goes back.
            effects.focus = previous_selection.or_else(|| self.selected_window());
        }
        effects
    }

    pub fn window_closed(&mut self, window: WindowId) -> Effects {
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else {
            self.windows.remove(&window);
            return effects;
        };
        let was_selected = mi == self.focused_monitor
            && self.is_active(mi, wi)
            && self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        let space = self.space(mi);
        layout::remove_window(&mut self.monitors[mi].workspaces[wi], window, &space);
        self.windows.remove(&window);
        if self.focused_window == Some(window) {
            self.focused_window = None;
        }
        if self.previous_window == Some(window) {
            self.previous_window = None;
        }
        self.settle(&mut effects, was_selected);
        effects
    }

    /// Native focus moved to a managed window: show its workspace and scroll it into view.
    pub fn window_focused(&mut self, window: WindowId) -> Effects {
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else { return effects };
        let already = mi == self.focused_monitor
            && self.is_active(mi, wi)
            && self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        self.note_focus(Some(window));
        if already {
            return effects;
        }
        self.activate(mi, wi);
        self.monitors[mi].workspaces[wi].select(window);
        self.maintain_workspaces();
        self.repair_all();
        effects.relayout = true;
        effects
    }

    /// The user resized a window by its edges (`learnTiledWindowWidth`,
    /// ScrollReconciliation.swift): on the active workspace, a column that is not
    /// maximized takes `max(slot + actual - target, 80)` pixels when that moves it by at
    /// least a pixel. A stacked window's dragged edge moves only the neighbour across it.
    pub fn window_resized(&mut self, window: WindowId, frame: Rect) -> Effects {
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else { return effects };
        let intrinsic = match self.windows.get_mut(&window) {
            Some(managed) if managed.floating_frame.is_some() => {
                managed.floating_frame = Some(frame);
                return effects;
            }
            Some(managed) => managed.intrinsic_size.is_some(),
            None => false,
        };
        effects.relayout = true;
        if intrinsic || !self.is_active(mi, wi) {
            return effects;
        }
        let space = self.space(mi);
        let target = compute_layout(&self.monitors[mi].workspaces[wi], &space)
            .into_iter()
            .find(|(id, _)| *id == window)
            .map(|(_, rect)| rect);
        let ws = &mut self.monitors[mi].workspaces[wi];
        let (Some(column_index), Some(target)) = (ws.column_of(window), target) else { return effects };
        let slot = shown_pixel_widths(&ws.columns, &space)[column_index];
        let column = &mut ws.columns[column_index];
        if column.pre_maximized_width.is_none() {
            let learned = (slot + frame.width - target.width).max(MINIMUM_LEARNED_WIDTH);
            if (learned - slot).abs() >= LEARNED_WIDTH_THRESHOLD {
                column.width = ColumnWidth::Pixels(learned);
                column.automatic_width = false;
            }
        }
        let count = column.windows.len();
        if count > 1 && (frame.height - target.height).abs() >= LEARNED_WIDTH_THRESHOLD {
            let index = column.windows.iter().position(|id| *id == window).unwrap_or(0);
            let share = (frame.height + stack_vertical_gaps(index, count, &space.settings)) / space.viewport.height;
            let top_edge = (frame.y - target.y).abs() >= LEARNED_WIDTH_THRESHOLD;
            resize_stacked_window(column, index, share, top_edge);
        }
        self.repair_all();
        effects
    }

    /// The user dragged a window by its title bar and let go with the pointer at `(x, y)`.
    /// Over another monitor, the window leaves its column and joins that monitor's active
    /// workspace as a new column right of the focused one, and that monitor takes focus;
    /// a floating window keeps the spot it was dropped at. `None` when the drop stays on
    /// the window's own monitor, so the caller snaps it back to its tile as usual.
    pub fn window_dropped(&mut self, window: WindowId, frame: Rect, x: f64, y: f64) -> Option<Effects> {
        let (mi, wi) = self.locate(window)?;
        let target = self.monitor_at(x, y).filter(|target| *target != mi)?;
        self.activate(mi, wi);
        if !self.monitors[mi].workspaces[wi].select(window) {
            return None;
        }
        let taken = self.take_focused(mi, true)?;
        if let Taken::Floating(_) = taken {
            if let Some(managed) = self.windows.get_mut(&window) {
                managed.floating_frame = Some(frame);
            }
        }
        let tw = self.monitors[target].active_index();
        self.put(target, tw, taken, true);
        self.focused_monitor = target;
        self.note_focus(Some(window));
        self.maintain_workspaces();
        self.repair_all();
        Some(Effects { relayout: true, focus: Some(window), ..Effects::default() })
    }

    /// A floating window was moved by the user.
    pub fn floating_moved(&mut self, window: WindowId, frame: Rect) {
        if let Some(managed) = self.windows.get_mut(&window) {
            if managed.floating_frame.is_some() {
                managed.floating_frame = Some(frame);
            }
        }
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
        let mut old: Vec<Monitor> = std::mem::take(&mut self.monitors);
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
            for id in &departed.workspaces {
                let Some(from) = monitors.iter().position(|m| m.workspaces.iter().any(|ws| &ws.id == id)) else { continue };
                if from == index {
                    continue;
                }
                let at = monitors[from].workspaces.iter().position(|ws| &ws.id == id).unwrap();
                let ws = monitors[from].workspaces.remove(at);
                if monitors[from].active == *id {
                    let fallback = monitors[from].previous_workspace.clone().filter(|p| monitors[from].workspaces.iter().any(|w| &w.id == p));
                    monitors[from].active = fallback.unwrap_or_else(|| monitors[from].workspaces[0].id.clone());
                }
                let target = &mut monitors[index].workspaces;
                let at = target.len().saturating_sub(1);
                target.insert(at, ws);
            }
            let monitor = &mut monitors[index];
            if monitor.workspaces.iter().any(|ws| ws.id == departed.active) {
                monitor.active = departed.active;
            } else {
                monitor.active = monitor.workspaces[0].id.clone();
            }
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

    /// Whether hovering a window may focus it: it is on an active workspace and shown
    /// with no more scrolling than `focus_follows_mouse_max_scroll_amount` allows.
    pub fn pointer_focus_allowed(&self, window: WindowId) -> bool {
        if self.focused_window == Some(window) {
            return false;
        }
        let Some((mi, wi)) = self.locate(window) else { return false };
        if !self.is_active(mi, wi) {
            return false;
        }
        let ws = &self.monitors[mi].workspaces[wi];
        if ws.floating.contains(&window) {
            return true;
        }
        let space = self.space(mi);
        let Some((_, frame)) = compute_layout(ws, &space).into_iter().find(|(id, _)| *id == window) else {
            return false;
        };
        let viewport = space.viewport;
        let hidden = (viewport.x - frame.x).max(0.0) + (frame.right() - viewport.right()).max(0.0);
        hidden / viewport.width <= self.config.input.focus_follows_mouse_max_scroll_amount + 1e-9
    }

    // MARK: Placement

    /// Where every managed window belongs now: tiled and floating windows of active
    /// workspaces in place, columns out of view and inactive workspaces parked. With
    /// `layout.contain_to_monitor`, no window reaches onto another monitor.
    pub fn plan(&self) -> Vec<Placement> {
        let contain = self.config.layout.contain_to_monitor;
        let mut placements = Vec::new();
        for (mi, monitor) in self.monitors.iter().enumerate() {
            let space = self.space(mi);
            let others: Vec<Rect> = self
                .monitors
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != mi)
                .map(|(_, m)| m.info.frame)
                .collect();
            for ws in &monitor.workspaces {
                let active = ws.id == monitor.active;
                for (window, slot) in compute_layout(ws, &space) {
                    let frame = self.intrinsic_frame(window, slot);
                    let parked = !active || is_parked(&slot, &space.viewport);
                    let frame = match (parked, contain) {
                        (true, true) => contained_parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (true, false) => parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (false, true) => clip_to_display(frame, monitor.info.frame, &others),
                        (false, false) => frame,
                    };
                    placements.push(Placement { window, frame, parked });
                }
                for &window in &ws.floating {
                    let Some(frame) = self.windows.get(&window).and_then(|w| w.floating_frame) else { continue };
                    let frame = match (active, contain) {
                        (true, _) => frame,
                        (false, true) => contained_parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (false, false) => parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                    };
                    placements.push(Placement { window, frame, parked: !active });
                }
            }
        }
        placements
    }

    fn intrinsic_frame(&self, window: WindowId, slot: Rect) -> Rect {
        match self.windows.get(&window).and_then(|w| w.intrinsic_size) {
            Some((width, height)) => {
                let (width, height) = (width.min(slot.width).max(1.0), height.min(slot.height).max(1.0));
                Rect::new(slot.x + (slot.width - width) / 2.0, slot.y + (slot.height - height) / 2.0, width, height)
            }
            None => slot,
        }
    }

    // MARK: Commands

    pub fn execute(&mut self, command: &Command) -> Effects {
        let mut effects = Effects::default();
        let mi = self.focused_monitor;
        let space = self.space(mi);
        match command {
            Command::FocusColumn(direction) => {
                let _ = focus_column(self.active_workspace_mut(mi), *direction, &space);
            }
            Command::FocusColumnOrMonitor(direction) => {
                let ws = self.active_workspace(mi);
                let at_edge = ws.columns.is_empty()
                    || (*direction == Direction::Left && ws.focused_column == 0)
                    || (*direction == Direction::Right && ws.focused_column + 1 >= ws.columns.len());
                match self.monitor_in_direction(mi, *direction).filter(|_| at_edge) {
                    Some(target) => self.focused_monitor = target,
                    None => {
                        let _ = focus_column(self.active_workspace_mut(mi), *direction, &space);
                    }
                }
            }
            Command::FocusWindow(direction) => {
                let _ = focus_window(self.active_workspace_mut(mi), *direction);
            }
            Command::FocusWindowOrWorkspace(direction) => {
                let ws = self.active_workspace(mi);
                let column = ws.columns.get(ws.focused_column);
                let at_end = ws.focused_layer == FocusLayer::Floating
                    || column.is_none_or(|c| match direction {
                        Direction::Up => c.focused_window == 0,
                        _ => c.focused_window + 1 >= c.windows.len(),
                    });
                if at_end {
                    self.focus_workspace(mi, &WorkspaceTarget::Relative(*direction));
                } else {
                    let _ = focus_window(self.active_workspace_mut(mi), *direction);
                }
            }
            Command::FocusWindowPrevious => {
                if let Some(previous) = self.previous_window.filter(|w| self.windows.contains_key(w)) {
                    if let Some((pm, pw)) = self.locate(previous) {
                        self.activate(pm, pw);
                        self.monitors[pm].workspaces[pw].select(previous);
                    }
                }
            }
            Command::CycleWindows(direction) => self.cycle_windows(mi, *direction),
            Command::FocusFloating(direction) => {
                let ws = self.active_workspace_mut(mi);
                if !ws.floating.is_empty() {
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
            }
            Command::ActivateFloating => {
                let ws = self.active_workspace_mut(mi);
                if !ws.floating.is_empty() {
                    ws.focused_layer = FocusLayer::Floating;
                }
            }
            Command::MoveColumn(direction) | Command::MoveWindow(direction) => {
                let ws = self.active_workspace_mut(mi);
                if ws.focused_layer == FocusLayer::Tiled {
                    let _ = move_focused_window(ws, *direction, &space);
                }
            }
            Command::MoveColumnOrToMonitor(direction) => {
                let ws = self.active_workspace(mi);
                let at_edge = (*direction == Direction::Left && ws.focused_column == 0)
                    || (*direction == Direction::Right && ws.focused_column + 1 >= ws.columns.len());
                match self.monitor_in_direction(mi, *direction).filter(|_| at_edge && !ws.columns.is_empty()) {
                    Some(target) => self.move_column_to_monitor(mi, target, false),
                    None => {
                        let _ = move_focused_window(self.active_workspace_mut(mi), *direction, &space);
                    }
                }
            }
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
            Command::ReorderWorkspace(direction) => {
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
            Command::MoveWorkspaceToMonitor(direction) => {
                if let Some(target) = self.monitor_in_direction(mi, *direction) {
                    let index = self.monitors[mi].active_index();
                    let ws = &self.monitors[mi].workspaces[index];
                    if !(ws.kind == WorkspaceKind::Trailing && ws.is_empty()) {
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
                }
            }
            Command::CycleWidth(direction) => {
                self.claim_focused_width(mi, &space);
                let strip_width = space.strip().width;
                let extra = self.active_workspace(mi).selected_tiled_window().and_then(|w| self.windows.get(&w)).and_then(|w| w.extra_cycle_width);
                let mut presets = space.settings.preset_column_widths.clone();
                if let Some(extra) = extra {
                    if !presets.iter().any(|p| (p - extra).abs() < f64::EPSILON) {
                        presets.push(extra);
                        presets.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    }
                }
                if let Some(column) = self.focused_column_mut(mi) {
                    cycle_width(column, *direction, &presets, Some(strip_width));
                }
            }
            Command::MaximizeColumn => {
                self.claim_focused_width(mi, &space);
                let default = space.settings.default_column_width;
                if let Some(column) = self.focused_column_mut(mi) {
                    maximize_column(column, default);
                }
            }
            Command::SetColumnWidth(change) => {
                self.claim_focused_width(mi, &space);
                let (strip_width, gaps) = (space.strip().width, horizontal_gaps(&space.settings));
                if let Some(column) = self.focused_column_mut(mi) {
                    set_width(column, *change, strip_width, gaps);
                }
            }
            Command::ExpandColumnToAvailableWidth => {
                expand_column_to_available_width(self.active_workspace_mut(mi), &space);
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
            Command::CenterColumn => center_column(self.active_workspace_mut(mi), &space),
            Command::CenterVisibleColumns => center_visible_columns(self.active_workspace_mut(mi), &space),
            Command::ToggleFloating => self.toggle_floating(mi),
            Command::ToggleFloatApp => {
                if let Some(app_id) = self.focused_app_id().map(str::to_owned) {
                    effects = self.toggle_float_app_for(&app_id);
                }
            }
            Command::JoinWindow(direction) => {
                let ws = self.active_workspace_mut(mi);
                if ws.focused_layer == FocusLayer::Tiled {
                    let _ = join_focused_window(ws, *direction, &space);
                }
            }
            Command::UnjoinWindows => {
                let ws = self.active_workspace_mut(mi);
                if ws.focused_layer == FocusLayer::Tiled {
                    let _ = unjoin_focused_window(ws, Direction::Right, &space);
                }
            }
            Command::ConsumeOrExpelWindow(direction) => {
                let ws = self.active_workspace_mut(mi);
                if ws.focused_layer == FocusLayer::Tiled {
                    let _ = consume_or_expel_focused_window(ws, *direction, &space);
                }
            }
            Command::SwapWindow(direction) => {
                let ws = self.active_workspace_mut(mi);
                if ws.focused_layer == FocusLayer::Tiled {
                    let _ = swap_focused_window(ws, *direction, &space);
                }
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
    fn take_focused(&mut self, monitor: usize, window_only: bool) -> Option<Taken> {
        let space = self.space(monitor);
        let ws = self.active_workspace_mut(monitor);
        if ws.focused_layer == FocusLayer::Floating {
            let window = ws.selected_floating_window()?;
            layout::remove_window(ws, window, &space);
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
            layout::remove_window(ws, window, &space);
            carried
        } else {
            let column = ws.columns.remove(index);
            ws.focused_column = ws.focused_column.min(ws.columns.len().saturating_sub(1));
            repair_scroll(ws, &space);
            column
        };
        Some(Taken::Column(column, space.strip().width))
    }

    fn put(&mut self, monitor: usize, workspace: usize, taken: Taken, focus: bool) -> Option<WindowId> {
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

    fn toggle_floating(&mut self, monitor: usize) {
        let ws = self.active_workspace(monitor);
        let floating_selected = ws.focused_layer == FocusLayer::Floating || ws.columns.is_empty();
        let window = if floating_selected { ws.selected_floating_window() } else { ws.selected_tiled_window() };
        let Some(window) = window else { return };
        let target = !floating_selected;
        let default = self.default_floating(window);
        if let Some(managed) = self.windows.get_mut(&window) {
            managed.manual_floating_override = if target == default { None } else { Some(target) };
        }
        self.move_window_layer(window, target);
    }

    fn toggle_float_app(&mut self, app_id: &str) {
        if let Some(index) = self.config.floating_apps.iter().position(|app| app_basename(app).eq_ignore_ascii_case(app_id)) {
            self.config.floating_apps.remove(index);
        } else {
            self.config.floating_apps.push(app_id.to_owned());
        }
        self.reevaluate_windows();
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

enum Taken {
    Floating(WindowId),
    /// A column and the strip width its pixel widths were measured against.
    Column(Column, f64),
}
