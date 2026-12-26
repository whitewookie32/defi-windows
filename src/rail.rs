//! Cross-OS Window Rail model: resting edge notch geometry (reserving 0 px in the
//! tiling layout), hover-expanded overlay items, and hit-testing. Native Win32 rendering
//! lives in `platform`.

use std::collections::HashMap;

use crate::classify::executable_name;
use crate::geometry::Rect;
use crate::layout::WindowId;
use crate::state::State;

pub const NOTCH_WIDTH_LOGICAL: f64 = 6.0;
pub const NOTCH_HEIGHT_LOGICAL: f64 = 96.0;
pub const EXPANDED_WIDTH_LOGICAL: f64 = 180.0;
pub const ITEM_HEIGHT_LOGICAL: f64 = 32.0;
pub const SECTION_GAP_LOGICAL: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailEdge {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailItemKind {
    Focused,
    Visible,
    Parked,
    Floating,
    Minimized,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RailItem {
    pub window: WindowId,
    pub label: String,
    pub badge: String,
    pub kind: RailItemKind,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RailView {
    pub monitor: usize,
    pub edge: RailEdge,
    pub expanded: bool,
    pub frame: Rect,
    pub items: Vec<RailItem>,
    pub minimized_separator_y: Option<f64>,
}

/// Builds the Window Rail view for `monitor` without reserving any tiling space.
pub fn build_rail(state: &State, monitor: usize, expanded: bool) -> Option<RailView> {
    if !state.config.rail.enabled || monitor >= state.monitors.len() {
        return None;
    }
    let edge = if state.config.rail.edge == "right" {
        RailEdge::Right
    } else {
        RailEdge::Left
    };
    let mon = &state.monitors[monitor];
    let work = mon.info.work_area;
    let scale = mon.info.scale.max(0.5);

    let anchor = |width: f64, height: f64| {
        let clamped_h = height.min(work.height).max(0.0);
        let x = match edge {
            RailEdge::Left => work.x,
            RailEdge::Right => work.right() - width,
        };
        let y = work.y + (work.height - clamped_h) / 2.0;
        Rect::new(x, y, width, clamped_h)
    };

    if !expanded {
        return Some(RailView {
            monitor,
            edge,
            expanded: false,
            frame: anchor(NOTCH_WIDTH_LOGICAL * scale, NOTCH_HEIGHT_LOGICAL * scale),
            items: Vec::new(),
            minimized_separator_y: None,
        });
    }

    let ws = state.active_workspace(monitor);
    let selected = ws.selected_window();
    let parked: HashMap<WindowId, bool> = state.plan().into_iter().map(|p| (p.window, p.parked)).collect();

    let mut active_entries: Vec<(WindowId, RailItemKind)> = Vec::new();
    for window in ws.columns.iter().flat_map(|c| c.windows.iter().copied()) {
        if state.windows.get(&window).is_some_and(|w| w.minimized) {
            continue;
        }
        let kind = if Some(window) == selected {
            RailItemKind::Focused
        } else if parked.get(&window).copied().unwrap_or(false) {
            RailItemKind::Parked
        } else {
            RailItemKind::Visible
        };
        active_entries.push((window, kind));
    }
    for &window in &ws.floating {
        if state.windows.get(&window).is_some_and(|w| w.minimized) {
            continue;
        }
        let kind = if Some(window) == selected {
            RailItemKind::Focused
        } else {
            RailItemKind::Floating
        };
        active_entries.push((window, kind));
    }

    let mon_id = mon.info.id.as_str();
    let ws_belongs_to_any = |ws_id: &str| {
        state.monitors.iter().any(|m| m.workspaces.iter().any(|ws| ws.id == ws_id))
    };
    let mon_exists = |id: &str| state.monitors.iter().any(|m| m.info.id == id);
    let mut minimized_entries: Vec<(u64, WindowId)> = state
        .windows
        .values()
        .filter(|w| w.minimized)
        .filter(|w| match w.minimized_workspace.as_deref() {
            Some(ws_id) if mon.workspaces.iter().any(|ws| ws.id == ws_id) => true,
            Some(ws_id) if ws_belongs_to_any(ws_id) => false,
            _ => match w.minimized_monitor.as_deref() {
                Some(id) if id == mon_id => true,
                Some(id) if mon_exists(id) => false,
                _ => mon.info.primary,
            },
        })
        .map(|w| (w.minimized_seq, w.id))
        .collect();
    minimized_entries.sort_by_key(|&(seq, id)| (seq, id));
    let minimized_entries: Vec<WindowId> = minimized_entries.into_iter().map(|(_, id)| id).collect();

    let width = EXPANDED_WIDTH_LOGICAL * scale;
    let item_h = ITEM_HEIGHT_LOGICAL * scale;
    let gap = SECTION_GAP_LOGICAL * scale;
    let has_separator = !active_entries.is_empty() && !minimized_entries.is_empty();
    let total_count = active_entries.len() + minimized_entries.len();
    let content_h = if total_count == 0 {
        item_h
    } else {
        total_count as f64 * item_h + if has_separator { gap } else { 0.0 }
    };
    let frame = anchor(width, content_h);

    let mut items = Vec::with_capacity(total_count);
    let mut cursor = frame.y;
    let make_item = |window: WindowId, kind: RailItemKind, y: f64| -> RailItem {
        let (label, badge) = match state.windows.get(&window) {
            Some(managed) => (item_label(&managed.app_id, &managed.title), app_badge(&managed.app_id)),
            None => (format!("{window:x}"), "?".into()),
        };
        RailItem {
            window,
            label,
            badge,
            kind,
            rect: Rect::new(frame.x, y, frame.width, item_h),
        }
    };

    for (window, kind) in active_entries {
        if cursor + item_h > frame.bottom() + 1e-6 {
            break;
        }
        items.push(make_item(window, kind, cursor));
        cursor += item_h;
    }

    let mut minimized_separator_y = None;
    if has_separator && cursor + gap <= frame.bottom() + 1e-6 {
        minimized_separator_y = Some(cursor + gap / 2.0);
        cursor += gap;
    }

    for window in minimized_entries {
        if cursor + item_h > frame.bottom() + 1e-6 {
            break;
        }
        items.push(make_item(window, RailItemKind::Minimized, cursor));
        cursor += item_h;
    }

    Some(RailView {
        monitor,
        edge,
        expanded: true,
        frame,
        items,
        minimized_separator_y,
    })
}

/// Returns the clicked window id only when the rail is expanded and `(x, y)` hits an item.
pub fn hit_test(view: &RailView, x: f64, y: f64) -> Option<WindowId> {
    if !view.expanded || !view.frame.contains_point(x, y) {
        return None;
    }
    view.items
        .iter()
        .find(|item| item.rect.contains_point(x, y))
        .map(|item| item.window)
}

pub fn contains_point(view: &RailView, x: f64, y: f64) -> bool {
    view.frame.contains_point(x, y)
}

fn item_label(app_id: &str, title: &str) -> String {
    let trimmed = title.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        let exe = executable_name(app_id);
        if exe.is_empty() { "Window".into() } else { exe.to_string() }
    }
}

fn app_badge(app_id: &str) -> String {
    let exe = executable_name(app_id);
    let stem = exe
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("exe"))
        .map_or(exe, |(stem, _)| stem);
    let badge: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(2)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if badge.is_empty() { "?".into() } else { badge }
}
