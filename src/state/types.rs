use std::collections::HashMap;

use crate::classify::Classification;
use crate::config::Config;
use crate::geometry::Rect;
use crate::layout::{Column, WindowId, Workspace};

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

pub(super) fn restored_float_frame(original: Rect, viewport: Rect) -> Rect {
    if original.width >= viewport.width * 0.9 || original.height >= viewport.height * 0.9 {
        let width = viewport.width * 0.7;
        let height = viewport.height * 0.7;
        Rect::new(viewport.x + (viewport.width - width) / 2.0, viewport.y + (viewport.height - height) / 2.0, width, height)
    } else {
        original
    }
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
    /// True while minimized via the OS; kept in state for Window Rail recovery.
    pub minimized: bool,
    /// Workspace id the window belonged to when minimized.
    pub minimized_workspace: Option<String>,
    pub(crate) minimized_monitor: Option<String>,
    pub(crate) minimized_was_floating: bool,
    pub(crate) minimized_column_index: Option<usize>,
    pub(crate) minimized_column_width: Option<(crate::layout::ColumnWidth, bool)>,
    pub(crate) minimized_seq: u64,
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
    /// Restore this OS-minimized window before focusing it.
    pub restore: Option<WindowId>,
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
    /// Active **Saved Layout** name keyed by canonical **Display Setup** key.
    pub active_saved_layouts: HashMap<String, String>,
    pub(super) next_ordinary: u64,
    pub(super) next_minimized_seq: u64,
    pub(super) cycle_snapshot: Option<(usize, String, Vec<WindowId>)>,
}

pub(super) enum Taken {
    Floating(WindowId),
    /// A column and the strip width its pixel widths were measured against.
    Column(Column, f64),
}
