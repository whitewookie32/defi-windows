use super::scroll::repair_scroll;
use super::types::{
    Column, ColumnWidth, ColumnWidthChange, Direction, FocusLayer, LayoutError, Space, WindowId,
    Workspace, EPSILON,
};

pub fn insert_new_window(workspace: &mut Workspace, column: Column, focus_inserted_window: bool, space: &Space) {
    if workspace.columns.is_empty() {
        workspace.columns.push(column);
        workspace.focused_column = 0;
        if focus_inserted_window {
            workspace.focused_layer = FocusLayer::Tiled;
        }
        repair_scroll(workspace, space);
        return;
    }
    let index = (workspace.focused_column + 1).min(workspace.columns.len());
    workspace.columns.insert(index, column);
    if !focus_inserted_window {
        return;
    }
    workspace.focused_column = index;
    workspace.focused_layer = FocusLayer::Tiled;
    repair_scroll(workspace, space);
}

pub fn focus_column(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    if workspace.columns.is_empty() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let last = workspace.columns.len() - 1;
    workspace.focused_column = match direction {
        Direction::Left | Direction::Previous => workspace.focused_column.saturating_sub(1),
        Direction::Right | Direction::Next => (workspace.focused_column + 1).min(last),
        Direction::First => 0,
        Direction::Last => last,
        Direction::Up | Direction::Down => return Err(LayoutError::UnsupportedDirection),
    };
    workspace.focused_layer = FocusLayer::Tiled;
    repair_scroll(workspace, space);
    Ok(())
}

/// `move-column` and `move-window`: left and right swap the focused column with its
/// neighbour, first and last move it to an end, up and down move the window in its stack.
pub fn move_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    if workspace.columns.is_empty() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let source = workspace.focused_column.min(workspace.columns.len() - 1);
    if matches!(direction, Direction::Up | Direction::Down) {
        return move_focused_window_in_stack(workspace, direction);
    }
    let last = workspace.columns.len() - 1;
    let target = match direction {
        Direction::Left | Direction::Previous => source.saturating_sub(1),
        Direction::Right | Direction::Next => (source + 1).min(last),
        Direction::First => 0,
        Direction::Last => last,
        Direction::Up | Direction::Down => return Err(LayoutError::UnsupportedDirection),
    };
    if source == target {
        return Ok(());
    }
    if matches!(direction, Direction::First | Direction::Last) {
        let column = workspace.columns.remove(source);
        workspace.columns.insert(target, column);
    } else {
        workspace.columns.swap(source, target);
    }
    workspace.focused_column = target;
    repair_scroll(workspace, space);
    Ok(())
}

fn move_focused_window_in_stack(
    workspace: &mut Workspace,
    direction: Direction,
) -> Result<(), LayoutError> {
    let column = workspace
        .columns
        .get_mut(workspace.focused_column)
        .filter(|column| !column.windows.is_empty())
        .ok_or(LayoutError::EmptyWorkspace)?;
    let source = column.focused_window.min(column.windows.len() - 1);
    let target = match direction {
        Direction::Up => source.saturating_sub(1),
        Direction::Down => (source + 1).min(column.windows.len() - 1),
        _ => return Err(LayoutError::UnsupportedDirection),
    };
    column.windows.swap(source, target);
    column.focused_window = target;
    Ok(())
}

/// `focus-window`: moves focus inside the focused stack.
pub fn focus_window(workspace: &mut Workspace, direction: Direction) -> Result<(), LayoutError> {
    let column = workspace
        .columns
        .get_mut(workspace.focused_column)
        .filter(|column| !column.windows.is_empty())
        .ok_or(LayoutError::EmptyWorkspace)?;
    let last = column.windows.len() - 1;
    column.focused_window = match direction {
        Direction::Up | Direction::Previous => column.focused_window.saturating_sub(1),
        Direction::Down | Direction::Next => (column.focused_window + 1).min(last),
        Direction::First => 0,
        Direction::Last => last,
        Direction::Left | Direction::Right => return Err(LayoutError::UnsupportedDirection),
    };
    workspace.focused_layer = FocusLayer::Tiled;
    Ok(())
}

pub fn remove_window(workspace: &mut Workspace, window: WindowId, space: &Space) -> bool {
    if let Some(index) = workspace.floating.iter().position(|&id| id == window) {
        workspace.floating.remove(index);
        if workspace.floating.is_empty() {
            workspace.focused_floating = 0;
            workspace.focused_layer = FocusLayer::Tiled;
        } else {
            workspace.focused_floating = workspace.focused_floating.min(workspace.floating.len() - 1);
        }
        return true;
    }
    let Some(column_index) = workspace.column_of(window) else {
        return false;
    };
    let column = &mut workspace.columns[column_index];
    let row = column.windows.iter().position(|&id| id == window).unwrap_or(0);
    column.windows.remove(row);
    column.forget_height(window);
    if column.windows.is_empty() {
        workspace.columns.remove(column_index);
        workspace.focused_column = if workspace.columns.is_empty() {
            0
        } else {
            workspace.focused_column.min(workspace.columns.len() - 1)
        };
    } else {
        column.focused_window = column.focused_window.min(column.windows.len() - 1);
    }
    repair_scroll(workspace, space);
    true
}

/// `cycle-width`: steps through the presets, wrapping at both ends. A width off the
/// presets, such as one set by a native resize, steps to the nearest preset in the
/// requested direction.
pub fn cycle_width(
    column: &mut Column,
    direction: Direction,
    presets: &[f64],
    viewport_width: Option<f64>,
) {
    if presets.is_empty() {
        return;
    }
    if column.pre_maximized_width.is_some() {
        let not_full = |preset: &&f64| (**preset - 1.0).abs() >= EPSILON;
        let boundary = match direction {
            Direction::Next | Direction::Right | Direction::First => {
                presets.iter().find(not_full).copied()
            }
            Direction::Previous | Direction::Left | Direction::Last => {
                presets.iter().rev().find(not_full).copied()
            }
            Direction::Up | Direction::Down => None,
        };
        let Some(boundary) = boundary else { return };
        column.width = ColumnWidth::Fraction(boundary);
        column.pre_maximized_width = None;
        return;
    }
    let current = match column.width {
        ColumnWidth::Fraction(fraction) => fraction,
        ColumnWidth::Pixels(width) => match viewport_width.filter(|width| *width > 0.0) {
            Some(viewport_width) => width / viewport_width,
            None => {
                column.width = ColumnWidth::Fraction(presets[0]);
                column.pre_maximized_width = None;
                return;
            }
        },
    };
    let Some(current_index) = presets.iter().position(|preset| (preset - current).abs() < EPSILON) else {
        let tolerance = viewport_width.filter(|width| *width > 0.0).map(|width| 1.0 / width).unwrap_or(EPSILON);
        let wider: Vec<f64> = presets.iter().copied().filter(|p| *p > current + tolerance).collect();
        let narrower: Vec<f64> = presets.iter().copied().filter(|p| *p < current - tolerance).collect();
        let min = |values: &[f64]| values.iter().copied().fold(None, |acc: Option<f64>, v| Some(acc.map_or(v, |a| a.min(v))));
        let max = |values: &[f64]| values.iter().copied().fold(None, |acc: Option<f64>, v| Some(acc.map_or(v, |a| a.max(v))));
        let target = match direction {
            Direction::Next | Direction::Right => min(&wider).or_else(|| min(&narrower)),
            Direction::Previous | Direction::Left => max(&narrower).or_else(|| max(&wider)),
            Direction::First => presets.first().copied(),
            Direction::Last => presets.last().copied(),
            Direction::Up | Direction::Down => None,
        };
        if let Some(target) = target {
            column.width = ColumnWidth::Fraction(target);
            column.pre_maximized_width = None;
        }
        return;
    };
    let count = presets.len() as isize;
    let step: isize = match direction {
        Direction::Next | Direction::Right => 1,
        Direction::Previous | Direction::Left => -1,
        _ => 0,
    };
    let mut next = match direction {
        Direction::First => 0,
        Direction::Last => presets.len() - 1,
        _ => current_index,
    };
    if step != 0 {
        let advance = |index: usize| ((index as isize + step + count) % count) as usize;
        next = advance(current_index);
        for _ in 0..presets.len() {
            if (presets[next] - current).abs() >= EPSILON {
                break;
            }
            next = advance(next);
        }
        if (presets[next] - current).abs() < EPSILON {
            return;
        }
    }
    column.width = ColumnWidth::Fraction(presets[next]);
    column.pre_maximized_width = None;
}

/// `set-column-width`, within the usable strip: a percentage stays a fraction of the
/// strip and a pixel width stays in pixels. Like a preset, it ends a maximized state.
pub fn set_width(column: &mut Column, change: ColumnWidthChange, strip_width: f64, gaps: f64) {
    if strip_width <= 0.0 {
        return;
    }
    let upper = 1.0;
    let lower = 0.05;
    let stored = match column.width {
        ColumnWidth::Fraction(fraction) => fraction,
        ColumnWidth::Pixels(width) => width / strip_width,
    };
    let current = stored.clamp(lower, upper);
    let (requested, in_pixels) = match change {
        ColumnWidthChange::Set(ColumnWidth::Fraction(fraction)) => (fraction, false),
        ColumnWidthChange::Set(ColumnWidth::Pixels(width)) => ((width + gaps) / strip_width, true),
        ColumnWidthChange::Adjust(ColumnWidth::Fraction(delta)) => (current + delta, false),
        ColumnWidthChange::Adjust(ColumnWidth::Pixels(delta)) => (current + delta / strip_width, true),
    };
    let fraction = requested.clamp(lower, upper);
    column.width = if in_pixels {
        ColumnWidth::Pixels(fraction * strip_width)
    } else {
        ColumnWidth::Fraction(fraction)
    };
    column.pre_maximized_width = None;
}

/// `maximize-column`: toggles between the full strip and the previous width.
pub fn maximize_column(column: &mut Column, default_width: f64) {
    if matches!(column.width, ColumnWidth::Fraction(value) if (value - 1.0).abs() < EPSILON) {
        column.width = column.pre_maximized_width.take().unwrap_or(ColumnWidth::Fraction(default_width));
    } else {
        column.pre_maximized_width = Some(column.width);
        column.width = ColumnWidth::Fraction(1.0);
    }
}

/// Pixel widths follow a monitor's size when a column moves to another monitor.
pub fn scale_pixel_widths(column: &mut Column, factor: f64) {
    if let ColumnWidth::Pixels(width) = column.width {
        column.width = ColumnWidth::Pixels(width * factor);
    }
    if let Some(ColumnWidth::Pixels(width)) = column.pre_maximized_width {
        column.pre_maximized_width = Some(ColumnWidth::Pixels(width * factor));
    }
}

fn horizontal_neighbor(source: usize, len: usize, direction: Direction) -> Result<Option<usize>, LayoutError> {
    match direction {
        Direction::Left | Direction::Previous => Ok(source.checked_sub(1)),
        Direction::Right | Direction::Next => Ok((source + 1 < len).then_some(source + 1)),
        _ => Err(LayoutError::UnsupportedDirection),
    }
}

pub fn join_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    let source = workspace.focused_column;
    if source >= workspace.columns.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let Some(target) = horizontal_neighbor(source, workspace.columns.len(), direction)? else {
        return Ok(());
    };
    let row = workspace.columns[source].focused_window;
    if row >= workspace.columns[source].windows.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let window = workspace.columns[source].windows.remove(row);
    workspace.columns[source].forget_height(window);
    let target = if workspace.columns[source].windows.is_empty() {
        workspace.columns.remove(source);
        if source < target { target - 1 } else { target }
    } else {
        let column = &mut workspace.columns[source];
        column.focused_window = row.min(column.windows.len() - 1);
        target
    };
    let column = &mut workspace.columns[target];
    column.windows.push(window);
    column.focused_window = column.windows.len() - 1;
    workspace.focused_column = target;
    repair_scroll(workspace, space);
    Ok(())
}

pub fn unjoin_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    let index = workspace.focused_column;
    if index >= workspace.columns.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let insertion = match direction {
        Direction::Left | Direction::Previous => index,
        Direction::Right | Direction::Next => index + 1,
        _ => return Err(LayoutError::UnsupportedDirection),
    };
    if workspace.columns[index].windows.len() <= 1 {
        return Ok(());
    }
    let column = &mut workspace.columns[index];
    let row = column.focused_window.min(column.windows.len() - 1);
    let window = column.windows.remove(row);
    column.forget_height(window);
    column.focused_window = column.focused_window.min(column.windows.len() - 1);
    workspace.columns.insert(
        insertion,
        Column::automatic(window, space.settings.default_column_width),
    );
    workspace.focused_column = insertion;
    repair_scroll(workspace, space);
    Ok(())
}

/// Joins a lone window into the neighbouring stack, or expels a stacked window into a
/// new column on that side.
pub fn consume_or_expel_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    let column = workspace.columns.get(workspace.focused_column).ok_or(LayoutError::EmptyWorkspace)?;
    if column.windows.len() > 1 {
        unjoin_focused_window(workspace, direction, space)
    } else {
        join_focused_window(workspace, direction, space)
    }
}

/// Swaps the focused window with the window at the same row of the neighbouring
/// column, or its last window when that column is shorter. Columns keep their widths
/// and focus follows the moved window.
pub fn swap_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    let source = workspace.focused_column;
    if source >= workspace.columns.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let Some(target) = horizontal_neighbor(source, workspace.columns.len(), direction)? else {
        return Ok(());
    };
    if workspace.columns[target].windows.is_empty() {
        return Ok(());
    }
    let source_row = workspace.columns[source].focused_window;
    if source_row >= workspace.columns[source].windows.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let target_row = source_row.min(workspace.columns[target].windows.len() - 1);
    let incoming = workspace.columns[source].windows[source_row];
    let outgoing = workspace.columns[target].windows[target_row];
    // Each window takes over the other's height share, as each column keeps its width.
    for (index, old, new) in [(source, incoming, outgoing), (target, outgoing, incoming)] {
        if let Some(heights) = workspace.columns[index].window_heights.as_mut() {
            if let Some(share) = heights.remove(&old) {
                heights.insert(new, share);
            }
        }
    }
    workspace.columns[source].windows[source_row] = outgoing;
    workspace.columns[target].windows[target_row] = incoming;
    workspace.columns[target].focused_window = target_row;
    workspace.focused_column = target;
    repair_scroll(workspace, space);
    Ok(())
}
