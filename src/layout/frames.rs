use crate::geometry::Rect;

use super::stack::stack_slot_heights;
use super::types::{
    Column, ColumnWidth, LayoutSettings, Space, WindowId, Workspace, MINIMUM_LEARNED_WIDTH,
};

/// The strip the columns tile, in which scroll offsets count. Every column holds the
/// inner gap on both sides, so the strip reaches past the outer gaps by that much and
/// fractions summing to one fill the screen exactly.
pub fn strip_viewport(viewport: Rect, settings: &LayoutSettings) -> Rect {
    let inner = settings.inner_horizontal_gap.max(0.0);
    let left = settings.outer_left_gap.max(0.0) - inner;
    let right = settings.outer_right_gap.max(0.0) - inner;
    Rect::new(viewport.x + left, viewport.y, (viewport.width - left - right).max(1.0), viewport.height)
}

/// Both inner gaps of a column.
pub fn horizontal_gaps(settings: &LayoutSettings) -> f64 {
    2.0 * settings.inner_horizontal_gap.max(0.0)
}

/// Column widths in pixels, gaps included.
pub fn column_pixel_widths(columns: &[Column], strip_width: f64) -> Vec<f64> {
    columns
        .iter()
        .map(|column| match column.width {
            ColumnWidth::Fraction(fraction) => strip_width * fraction,
            ColumnWidth::Pixels(width) => width,
        })
        .collect()
}

/// Whether `fill_single_window` widens the only window to the whole strip.
pub fn fills_strip(columns: &[Column], settings: &LayoutSettings) -> bool {
    settings.fill_single_window && columns.len() == 1 && columns[0].windows.len() == 1
}

fn shared_pixel_widths(columns: &[Column], space: &Space) -> Option<Vec<f64>> {
    if !space.settings.fill_single_window || columns.len() != 2 {
        return None;
    }
    let strip_width = space.strip().width;
    let stored = column_pixel_widths(columns, strip_width);
    let automatic = columns.iter().filter(|column| column.automatic_width).count();
    if automatic == 0 || stored.iter().sum::<f64>() <= strip_width {
        return None;
    }
    let claimed: f64 = columns.iter().zip(&stored).filter(|(column, _)| !column.automatic_width).map(|(_, width)| width).sum();
    let share = (strip_width - claimed) / automatic as f64;
    if share < MINIMUM_LEARNED_WIDTH {
        return None;
    }
    Some(columns.iter().zip(stored).map(|(column, width)| if column.automatic_width { share } else { width }).collect())
}

/// Column widths in pixels as laid out, with `fill_single_window` applied.
pub fn shown_pixel_widths(columns: &[Column], space: &Space) -> Vec<f64> {
    let strip_width = space.strip().width;
    if fills_strip(columns, &space.settings) {
        return vec![strip_width];
    }
    shared_pixel_widths(columns, space).unwrap_or_else(|| column_pixel_widths(columns, strip_width))
}

pub fn claim_column_width(workspace: &mut Workspace, index: usize, space: &Space) {
    let shared = shared_pixel_widths(&workspace.columns, space);
    let Some(column) = workspace.columns.get_mut(index) else { return };
    if let Some(widths) = shared.filter(|_| column.automatic_width) {
        column.width = ColumnWidth::Fraction(widths[index] / space.strip().width);
    }
    column.automatic_width = false;
}

/// Column widths in strip widths.
pub fn column_strip_widths(columns: &[Column], space: &Space) -> Vec<f64> {
    let strip_width = space.strip().width;
    shown_pixel_widths(columns, space).into_iter().map(|w| w / strip_width).collect()
}

fn apply_gaps(rect: Rect, window_index: usize, window_count: usize, settings: &LayoutSettings) -> Rect {
    let horizontal = settings.inner_horizontal_gap.max(0.0);
    let vertical = settings.inner_vertical_gap.max(0.0);
    let top = if window_index == 0 { settings.outer_top_gap.max(0.0) } else { vertical };
    let bottom = if window_index + 1 == window_count { settings.outer_bottom_gap.max(0.0) } else { vertical };
    let max_horizontal = ((rect.width - 1.0) / 2.0).max(0.0);
    let max_vertical = ((rect.height - 1.0) / 2.0).max(0.0);
    rect.inset(
        horizontal.min(max_horizontal),
        top.min(max_vertical),
        horizontal.min(max_horizontal),
        bottom.min(max_vertical),
    )
}

/// The frame of every tiled window at the workspace's scroll offset, in pixels.
pub fn compute_layout(workspace: &Workspace, space: &Space) -> Vec<(WindowId, Rect)> {
    compute_layout_at(workspace, space, workspace.scroll_offset)
}

/// The tiled frames with the strip scrolled to `scroll_offset`, as an animation shows it.
pub fn compute_layout_at(workspace: &Workspace, space: &Space, scroll_offset: f64) -> Vec<(WindowId, Rect)> {
    let strip = space.strip();
    let widths = shown_pixel_widths(&workspace.columns, space);
    let mut x = strip.x - scroll_offset * strip.width;
    let mut frames = Vec::new();
    for (column, width) in workspace.columns.iter().zip(widths) {
        let heights = stack_slot_heights(column, strip.height);
        let mut slot_y = strip.y;
        for (index, (&window, height)) in column.windows.iter().zip(heights).enumerate() {
            let slot = Rect::new(x, slot_y, width, height);
            slot_y += height;
            frames.push((window, apply_gaps(slot, index, column.windows.len(), &space.settings)));
        }
        x += width;
    }
    frames
}
