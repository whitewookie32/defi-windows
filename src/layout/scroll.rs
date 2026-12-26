use super::frames::{column_strip_widths, strip_for_columns};
use super::types::{
    CenterFocusedColumn, Column, ColumnWidth, FocusLayer, ScrollFocus, Space, WindowId, Workspace,
};

/// The target scroll offset and the scroll focus to record with it. On-overflow
/// decides once, when the selected window changes, so later recomputation keeps that
/// decision.
pub fn focused_column_scroll_target(workspace: &Workspace, space: &Space) -> (f64, Option<ScrollFocus>) {
    let selected_column = workspace.columns.get(workspace.focused_column);
    let selected_window = selected_column.and_then(Column::focused_window_id);
    let recorded = workspace.scroll_focus;
    let widths = column_strip_widths(&workspace.columns, space);
    let left = |index: usize| widths.iter().take(index).sum::<f64>();
    let focused_left = left(workspace.focused_column);
    let focused_width = widths.get(workspace.focused_column).copied().unwrap_or(0.0);
    let focused_right = focused_left + focused_width;
    let max_content_scroll = (widths.iter().sum::<f64>() - 1.0).max(0.0);
    let minimum_scroll = (focused_right - 1.0).max(0.0);
    let maximum_scroll = focused_left.min(max_content_scroll);
    let centered = (focused_left + focused_width / 2.0 - 0.5).max(minimum_scroll).min(maximum_scroll);
    let revealed = if minimum_scroll > maximum_scroll {
        maximum_scroll
    } else {
        workspace.scroll_offset.max(minimum_scroll).min(maximum_scroll)
    };

    // The on-overflow decision is recorded in every mode, so switching modes keeps it.
    let in_selected = |window: WindowId| selected_column.is_some_and(|column| column.windows.contains(&window));
    let overflows = match recorded {
        Some(recorded) if Some(recorded.window_id) == selected_window => recorded.centered,
        Some(recorded) => match workspace.column_of(recorded.window_id) {
            Some(previous) => {
                // Column slots include their gaps, so slots spanning exactly one viewport fit.
                let span = (left(previous) + widths[previous]).max(focused_right) - left(previous).min(focused_left);
                span > 1.0 + 1e-9
            }
            None => false,
        },
        None => false,
    };
    // A pin belongs to its column, so selecting another column drops it.
    let pinned = recorded.is_some_and(|r| r.pinned && in_selected(r.window_id));
    let held = recorded.and_then(|r| {
        r.held_offset.and_then(|held| {
            if in_selected(r.window_id) {
                // Width changes may move the strip only as far as keeps the column in view.
                Some(held.max(focused_right - 1.0).min(focused_left))
            } else {
                // Another selected column keeps the strip while it is fully in view.
                let in_view = selected_column.is_some()
                    && focused_left >= held - 1e-9
                    && focused_right <= held + 1.0 + 1e-9;
                in_view.then_some(held)
            }
        })
    });
    // Exact centering may leave edge space; an oversized column stays left-aligned.
    let exact_center = if selected_column.is_some() && focused_width <= 1.0 + 1e-9 {
        focused_left + focused_width / 2.0 - 0.5
    } else {
        focused_left
    };
    let settings = &space.settings;
    let offset = if let Some(held) = held {
        held
    } else if pinned
        || settings.center_focused_column == CenterFocusedColumn::Always
        || (settings.always_center_single_column && workspace.columns.len() == 1)
    {
        exact_center
    } else if settings.center_focused_column == CenterFocusedColumn::OnOverflow && overflows {
        centered
    } else {
        revealed
    };
    let focus = selected_window.map(|window_id| ScrollFocus {
        window_id,
        centered: overflows,
        pinned,
        held_offset: held.map(|_| offset),
    });
    (offset, focus)
}

/// Scrolls the strip so the selected column is shown as the centering mode places it.
pub fn repair_scroll(workspace: &mut Workspace, space: &Space) {
    let (offset, focus) = focused_column_scroll_target(workspace, space);
    workspace.scroll_offset = offset;
    workspace.scroll_focus = focus;
}

/// `center-column`: centers the focused column until another column is selected.
pub fn center_column(workspace: &mut Workspace, space: &Space) {
    if workspace.focused_layer == FocusLayer::Floating {
        return;
    }
    let Some(window_id) = workspace.selected_tiled_window() else { return };
    let centered = workspace.scroll_focus.filter(|f| f.window_id == window_id).is_some_and(|f| f.centered);
    workspace.scroll_focus = Some(ScrollFocus { window_id, centered, pinned: true, held_offset: None });
    repair_scroll(workspace, space);
}

/// Where `center-visible-columns` scrolls: the columns fully in view, centered together
/// as one group. `None` when there is nothing to do.
pub fn visible_columns_centered_offset(workspace: &Workspace, space: &Space) -> Option<f64> {
    let settings = &space.settings;
    if settings.center_focused_column == CenterFocusedColumn::Always
        || (settings.always_center_single_column && workspace.columns.len() <= 1)
    {
        return None;
    }
    let offset = workspace.scroll_offset;
    let widths = column_strip_widths(&workspace.columns, space);
    let lefts: Vec<f64> = (0..widths.len()).map(|i| widths.iter().take(i).sum()).collect();
    let in_view: Vec<usize> = (0..widths.len())
        .filter(|&i| lefts[i] >= offset - 1e-9 && lefts[i] + widths[i] <= offset + 1.0 + 1e-9)
        .collect();
    if !in_view.contains(&workspace.focused_column) {
        return None;
    }
    let (first, last) = (*in_view.first()?, *in_view.last()?);
    let left = lefts[first];
    let right = lefts[last] + widths[last];
    if right - left >= 1.0 - 1e-9 {
        return None;
    }
    let centered = (left + right) / 2.0 - 0.5;
    ((centered - offset).abs() > 1e-9).then_some(centered)
}

pub fn center_visible_columns(workspace: &mut Workspace, space: &Space) {
    if workspace.focused_layer == FocusLayer::Floating {
        return;
    }
    let Some(offset) = visible_columns_centered_offset(workspace, space) else { return };
    let Some(window_id) = workspace.selected_tiled_window() else { return };
    let centered = workspace.scroll_focus.is_some_and(|f| f.window_id == window_id && f.centered);
    workspace.scroll_offset = offset;
    workspace.scroll_focus = Some(ScrollFocus { window_id, centered, pinned: false, held_offset: Some(offset) });
    repair_scroll(workspace, space);
}

/// The width, in strip widths, that gives the selected column the space the other fully
/// visible columns leave free, and the offset that keeps those columns in view.
pub fn focused_column_available_width(workspace: &Workspace, space: &Space) -> Option<(f64, f64)> {
    if workspace.focused_column >= workspace.columns.len() {
        return None;
    }
    let widths = column_strip_widths(&workspace.columns, space);
    let point = 1.0 / strip_for_columns(&workspace.columns, space).width;
    let lefts: Vec<f64> = (0..widths.len()).map(|i| widths.iter().take(i).sum()).collect();
    let start = workspace.scroll_offset;
    let visible: Vec<usize> = (0..widths.len())
        .filter(|&i| lefts[i] >= start - point && lefts[i] + widths[i] <= start + 1.0 + point)
        .collect();
    if !visible.contains(&workspace.focused_column) {
        return None;
    }
    let first = *visible.first()?;
    let current = widths[workspace.focused_column];
    let width = (current + 1.0 - visible.iter().map(|&i| widths[i]).sum::<f64>()).min(1.0);
    if width < current + point {
        return None;
    }
    Some((width, lefts[first]))
}

pub fn expand_column_to_available_width(workspace: &mut Workspace, space: &Space) {
    if workspace.focused_layer == FocusLayer::Floating {
        return;
    }
    let Some((width, offset)) = focused_column_available_width(workspace, space) else { return };
    let Some(window_id) = workspace.selected_tiled_window() else { return };
    let column = &mut workspace.columns[workspace.focused_column];
    column.width = ColumnWidth::Fraction(width);
    column.pre_maximized_width = None;
    column.automatic_width = false;
    let centered = workspace.scroll_focus.is_some_and(|f| f.window_id == window_id && f.centered);
    workspace.scroll_offset = offset;
    workspace.scroll_focus = Some(ScrollFocus { window_id, centered, pinned: false, held_offset: Some(offset) });
    repair_scroll(workspace, space);
}
