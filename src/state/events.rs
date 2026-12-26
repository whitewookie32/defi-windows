use crate::classify::{executable_name, same_executable_name, with_rule, Classification};
use crate::geometry::Rect;
use crate::layout::{Column, ColumnWidth, FocusLayer, WindowId, Workspace};

use super::types::{restored_float_frame, Effects, ManagedWindow, NewWindow, State, Taken};

impl State {
    pub fn toggle_float_app_for(&mut self, app_id: &str) -> Effects {
        let app_id = executable_name(app_id).to_owned();
        if app_id.is_empty() {
            return Effects::default();
        }
        self.cycle_snapshot = None;
        self.toggle_float_app(&app_id);
        self.maintain_workspaces();
        self.repair_all();
        Effects { relayout: true, toggle_float_app: Some(app_id), ..Effects::default() }
    }

    fn default_floating(&self, window: WindowId) -> bool {
        let Some(managed) = self.windows.get(&window) else { return false };
        let decision = self.config.decision(&managed.app_id, &managed.title, &managed.class);
        decision
            .window_override
            .unwrap_or_else(|| self.config.is_floating_app(&managed.app_id) || managed.base_floating)
    }

    pub(super) fn reevaluate_windows(&mut self) {
        let targets: Vec<(WindowId, bool, Option<bool>, bool)> = self
            .windows
            .values()
            .map(|window| {
                let decision = self.config.decision(&window.app_id, &window.title, &window.class);
                let rule_changed = decision.window_override != window.window_rule_override;
                let manual = if rule_changed { None } else { window.manual_floating_override };
                let floating = manual.unwrap_or_else(|| {
                    decision.window_override.unwrap_or_else(|| {
                        self.config.is_floating_app(&window.app_id) || window.base_floating
                    })
                });
                (window.id, floating, decision.window_override, rule_changed)
            })
            .collect();
        for (id, floating, window_rule_override, rule_changed) in targets {
            if let Some(window) = self.windows.get_mut(&id) {
                window.window_rule_override = window_rule_override;
                if rule_changed {
                    window.manual_floating_override = None;
                }
            }
            if self.locate(id).is_none() {
                if let Some(managed) = self.windows.get(&id) {
                    if managed.minimized {
                        let mi = managed
                            .minimized_monitor
                            .as_deref()
                            .and_then(|mid| self.monitors.iter().position(|m| m.info.id == mid))
                            .unwrap_or(self.focused_monitor);
                        let viewport = self.space(mi).viewport;
                        let original = managed.original_frame;
                        if let Some(managed) = self.windows.get_mut(&id) {
                            managed.minimized_was_floating = floating;
                            managed.floating_frame = floating.then(|| {
                                managed.floating_frame.unwrap_or_else(|| restored_float_frame(original, viewport))
                            });
                        }
                    }
                }
                continue;
            }
            self.move_window_layer(id, floating);
        }
    }

    fn move_window_layer(&mut self, window: WindowId, floating: bool) {
        let Some((mi, wi)) = self.locate(window) else { return };
        let current_floating = self.monitors[mi].workspaces[wi].floating.contains(&window);
        if current_floating == floating {
            return;
        }
        let space = self.space(mi);
        let selected = self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        self.monitors[mi].workspaces[wi].remove_window(window, &space);
        if floating {
            let original = self.windows.get(&window).map(|w| w.original_frame).unwrap_or(space.viewport);
            let frame = restored_float_frame(original, space.viewport);
            let ws = &mut self.monitors[mi].workspaces[wi];
            ws.floating.push(window);
            if selected || ws.columns.is_empty() {
                ws.focused_floating = ws.floating.len() - 1;
                ws.focused_layer = FocusLayer::Floating;
            }
            if let Some(managed) = self.windows.get_mut(&window) {
                managed.floating_frame = Some(frame);
            }
        } else {
            let ws = &mut self.monitors[mi].workspaces[wi];
            let focus = selected || ws.columns.is_empty();
            ws.insert_column(Column::automatic(window, self.config.layout.default_column_width), focus, &space);
            if selected {
                ws.focused_layer = FocusLayer::Tiled;
            }
            if let Some(managed) = self.windows.get_mut(&window) {
                managed.floating_frame = None;
            }
        }
    }

    pub fn window_opened(&mut self, new: NewWindow) -> Effects {
        let mut effects = Effects::default();
        if self.windows.contains_key(&new.id) {
            return effects;
        }
        let decision = self.config.decision(&new.app_id, &new.title, &new.class);
        let classification = with_rule(new.classification, decision.floating, decision.force_tiling);
        if !matches!(classification, Classification::Tile | Classification::Float) {
            return effects;
        }
        self.cycle_snapshot = None;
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
                minimized: false,
                minimized_workspace: None,
                minimized_monitor: None,
                minimized_was_floating: false,
                minimized_column_index: None,
                minimized_column_width: None,
                minimized_seq: 0,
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
                Workspace::column_for_intrinsic(new.id, new.frame.width, &space)
            } else if let Some(width) = decision.initial_column_width {
                Column::new(new.id, ColumnWidth::Fraction(width))
            } else {
                Column::automatic(new.id, space.settings.default_column_width)
            };
            if new.at_startup {
                ws.insert_at_startup(column, focus_new, &space);
            } else {
                let focus_inserted = focus_new || ws.columns.is_empty();
                ws.insert_column(column, focus_inserted, &space);
                if focus_new {
                    ws.promote_focused_to_largest(&space);
                }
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
        self.cycle_snapshot = None;
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else {
            self.windows.remove(&window);
            if self.focused_window == Some(window) {
                self.focused_window = None;
            }
            if self.previous_window == Some(window) {
                self.previous_window = None;
            }
            self.maintain_workspaces();
            return effects;
        };
        let was_selected = mi == self.focused_monitor
            && self.is_active(mi, wi)
            && self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        let space = self.space(mi);
        self.monitors[mi].workspaces[wi].remove_window(window, &space);
        self.windows.remove(&window);
        if self.focused_window == Some(window) {
            self.focused_window = None;
        }
        if self.previous_window == Some(window) {
            self.previous_window = None;
        }
        if was_selected {
            self.promote_focused_on(mi);
        }
        self.settle(&mut effects, was_selected);
        effects
    }

    /// OS minimized a managed window: remove it from its workspace strip/floating list
    /// while retaining metadata in `State` for Window Rail recovery.
    pub fn window_minimized(&mut self, window: WindowId) -> Effects {
        self.cycle_snapshot = None;
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else { return effects };
        let mon_id = self.monitors[mi].info.id.clone();
        let ws_id = self.monitors[mi].workspaces[wi].id.clone();
        let space = self.space(mi);
        let ws = &self.monitors[mi].workspaces[wi];
        let was_selected = mi == self.focused_monitor
            && self.is_active(mi, wi)
            && ws.selected_window() == Some(window);
        let was_floating = ws.floating.contains(&window);
        let (col_index, col_width) = if was_floating {
            (None, None)
        } else {
            let idx = ws.column_of(window);
            let width = idx.map(|i| (ws.columns[i].width, ws.columns[i].automatic_width));
            (idx, width)
        };
        self.monitors[mi].workspaces[wi].remove_window(window, &space);
        let seq = self.next_minimized_seq;
        self.next_minimized_seq += 1;
        if let Some(managed) = self.windows.get_mut(&window) {
            managed.minimized = true;
            managed.minimized_workspace = Some(ws_id);
            managed.minimized_monitor = Some(mon_id);
            managed.minimized_was_floating = was_floating;
            managed.minimized_column_index = col_index;
            managed.minimized_column_width = col_width;
            managed.minimized_seq = seq;
        }
        if self.focused_window == Some(window) {
            self.focused_window = None;
        }
        if was_selected {
            self.promote_focused_on(mi);
        }
        self.settle(&mut effects, was_selected);
        effects
    }

    /// OS restored a minimized managed window: re-insert it at its saved workspace/layer/slot,
    /// show that workspace, select it, and focus it.
    pub fn window_restored(&mut self, window: WindowId) -> Effects {
        self.cycle_snapshot = None;
        let mut effects = Effects::default();
        let Some(managed) = self.windows.get(&window) else { return effects };
        if !managed.minimized {
            if let Some((mi, wi)) = self.locate(window) {
                self.activate(mi, wi);
                self.monitors[mi].workspaces[wi].select(window);
                self.promote_focused_on(mi);
                self.settle(&mut effects, true);
            }
            return effects;
        }
        let managed = self.windows.get_mut(&window).unwrap();
        managed.minimized = false;
        let ws_id = managed.minimized_workspace.take();
        let mon_id = managed.minimized_monitor.take();
        let was_floating = managed.minimized_was_floating;
        managed.minimized_was_floating = false;
        let col_idx = managed.minimized_column_index.take();
        let col_width = managed.minimized_column_width.take();
        managed.minimized_seq = 0;

        let (mi, wi) = ws_id
            .as_deref()
            .and_then(|id| self.find_workspace(id))
            .or_else(|| {
                mon_id.as_deref().and_then(|id| {
                    self.monitors
                        .iter()
                        .position(|m| m.info.id == id)
                        .map(|mi| (mi, self.monitors[mi].active_index()))
                })
            })
            .unwrap_or_else(|| (self.focused_monitor, self.monitors[self.focused_monitor].active_index()));
        let space = self.space(mi);
        if was_floating {
            let original = self.windows.get(&window).map(|w| w.original_frame).unwrap_or(space.viewport);
            if let Some(managed) = self.windows.get_mut(&window) {
                if managed.floating_frame.is_none() {
                    managed.floating_frame = Some(restored_float_frame(original, space.viewport));
                }
            }
            let ws = &mut self.monitors[mi].workspaces[wi];
            ws.floating.push(window);
            ws.focused_floating = ws.floating.len() - 1;
            ws.focused_layer = FocusLayer::Floating;
        } else {
            let (width, automatic_width) =
                col_width.unwrap_or((ColumnWidth::Fraction(self.config.layout.default_column_width), true));
            let column = Column { automatic_width, ..Column::new(window, width) };
            let index = col_idx.unwrap_or(self.monitors[mi].workspaces[wi].columns.len());
            self.monitors[mi].workspaces[wi].insert_column_at(index, column, true, &space);
        }
        self.activate(mi, wi);
        self.promote_focused_on(mi);
        self.settle(&mut effects, true);
        effects
    }

    /// Native focus moved to a managed window: show its workspace and scroll it into view.
    pub fn window_focused(&mut self, window: WindowId) -> Effects {
        if self.windows.get(&window).is_some_and(|w| w.minimized) {
            return self.window_restored(window);
        }
        let mut effects = Effects::default();
        let Some((mi, wi)) = self.locate(window) else { return effects };
        let already = mi == self.focused_monitor
            && self.is_active(mi, wi)
            && self.monitors[mi].workspaces[wi].selected_window() == Some(window);
        self.note_focus(Some(window));
        if already {
            return effects;
        }
        self.cycle_snapshot = None;
        self.activate(mi, wi);
        self.monitors[mi].workspaces[wi].select(window);
        let space = self.space(mi);
        let swapped = self.monitors[mi].workspaces[wi].promote_focused_to_largest(&space);
        if swapped && self.config.input.mouse_follows_focus {
            effects.warp_pointer = true;
        }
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
        self.monitors[mi].workspaces[wi].learn_window_resize(window, frame, &space);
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
        self.cycle_snapshot = None;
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
        let Some((_, frame)) = ws.frames(&space).into_iter().find(|(id, _)| *id == window) else {
            return false;
        };
        let bounds = super::plan::visible_strip_bounds(ws, &space);
        let hidden = (bounds.x - frame.x).max(0.0) + (frame.right() - bounds.right()).max(0.0);
        hidden / bounds.width <= self.config.input.focus_follows_mouse_max_scroll_amount + 1e-9
    }

    pub(super) fn toggle_floating(&mut self, monitor: usize) {
        self.cycle_snapshot = None;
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
        if let Some(index) = self
            .config
            .floating_apps
            .iter()
            .position(|app| same_executable_name(app, app_id))
        {
            self.config.floating_apps.remove(index);
        } else {
            self.config.floating_apps.push(app_id.to_owned());
        }
        self.reevaluate_windows();
    }
}
