use crate::geometry::Rect;

use super::stack::stack_slot_heights;
use super::types::{
    Column, ColumnWidth, LayoutSettings, Space, WindowId, Workspace, MINIMUM_LEARNED_WIDTH,
};

/// The monitor's usable strip width before **Display Fill** is applied.
pub fn full_strip_viewport(viewport: Rect, settings: &LayoutSettings) -> Rect {
    let inner = settings.inner_horizontal_gap.max(0.0);
    let left = settings.outer_left_gap.max(0.0) - inner;
    let right = settings.outer_right_gap.max(0.0) - inner;
    Rect::new(viewport.x + left, viewport.y, (viewport.width - left - right).max(1.0), viewport.height)
}

fn centered_strip(viewport: Rect, settings: &LayoutSettings, column_count: usize, bypass_fill: bool) -> Rect {
    let full = full_strip_viewport(viewport, settings);
    if bypass_fill || column_count == 0 || settings.display_fill_percent >= 100.0 {
        return full;
    }
    let min_usable = full.width.min(MINIMUM_LEARNED_WIDTH * column_count.clamp(1, 3) as f64);
    let width = (full.width * settings.display_fill_percent / 100.0).max(min_usable).min(full.width);
    Rect::new(full.x + (full.width - width) / 2.0, full.y, width, full.height)
}

/// The strip the columns tile, in which scroll offsets count. Every column holds the
/// inner gap on both sides, so the strip reaches past the outer gaps by that much and
/// fractions summing to one fill the screen exactly.
pub fn strip_viewport(viewport: Rect, settings: &LayoutSettings) -> Rect {
    centered_strip(viewport, settings, 2, false)
}

/// The active strip for `columns`: bypassed only when empty or when a lone window fills
/// the strip (`fill_single_window = true`); otherwise **Display Fill** applies.
pub fn strip_for_columns(columns: &[Column], space: &Space) -> Rect {
    centered_strip(
        space.viewport,
        &space.settings,
        columns.len(),
        fills_strip(columns, &space.settings),
    )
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

fn automatic_weights(count: usize, settings: &LayoutSettings) -> Option<[f64; 3]> {
    match count {
        2 => Some([settings.two_window_split, 1.0 - settings.two_window_split, 0.0]),
        3 => {
            let side = (1.0 - settings.three_window_center) / 2.0;
            Some([side, settings.three_window_center, side])
        }
        _ => None,
    }
}

fn shared_pixel_widths(columns: &[Column], space: &Space) -> Option<Vec<f64>> {
    if !space.settings.fill_single_window {
        return None;
    }
    let weights = automatic_weights(columns.len(), &space.settings)?;
    let strip_width = strip_for_columns(columns, space).width;
    let stored = column_pixel_widths(columns, strip_width);
    let auto_weight: f64 = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.automatic_width)
        .map(|(index, _)| weights[index])
        .sum();
    if auto_weight <= 0.0 {
        return None;
    }
    let claimed: f64 = columns
        .iter()
        .zip(&stored)
        .filter(|(column, _)| !column.automatic_width)
        .map(|(_, width)| width)
        .sum();
    let leftover = strip_width - claimed;
    let result: Vec<f64> = columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if column.automatic_width {
                leftover * weights[index] / auto_weight
            } else {
                stored[index]
            }
        })
        .collect();
    if columns
        .iter()
        .enumerate()
        .any(|(index, column)| column.automatic_width && result[index] < MINIMUM_LEARNED_WIDTH)
    {
        return None;
    }
    Some(result)
}

/// Column widths in pixels as laid out, with `fill_single_window` and auto-splits applied.
pub fn shown_pixel_widths(columns: &[Column], space: &Space) -> Vec<f64> {
    let strip_width = strip_for_columns(columns, space).width;
    if fills_strip(columns, &space.settings) {
        return vec![strip_width];
    }
    shared_pixel_widths(columns, space).unwrap_or_else(|| column_pixel_widths(columns, strip_width))
}

pub fn claim_column_width(workspace: &mut Workspace, index: usize, space: &Space) {
    let strip_width = strip_for_columns(&workspace.columns, space).width;
    let shared = shared_pixel_widths(&workspace.columns, space);
    let Some(column) = workspace.columns.get_mut(index) else { return };
    if let Some(widths) = shared.filter(|_| column.automatic_width) {
        column.width = ColumnWidth::Fraction(widths[index] / strip_width);
    }
    column.automatic_width = false;
}

/// Returns the column index of the strictly largest section in an active shared 2- or
/// 3-column layout when `focus_to_largest` is enabled (`None` for equal splits).
pub(super) fn largest_shared_slot(columns: &[Column], space: &Space) -> Option<usize> {
    if !space.settings.focus_to_largest || !space.settings.fill_single_window {
        return None;
    }
    let widths = shared_pixel_widths(columns, space)?;
    if widths.len() < 2 {
        return None;
    }
    let mut best_idx = 0;
    let mut max_w = f64::NEG_INFINITY;
    let mut second_w = f64::NEG_INFINITY;
    for (idx, width) in widths.into_iter().enumerate() {
        if width > max_w {
            second_w = max_w;
            max_w = width;
            best_idx = idx;
        } else if width > second_w {
            second_w = width;
        }
    }
    (max_w > second_w + 1.0).then_some(best_idx)
}

/// Column widths in strip widths.
pub fn column_strip_widths(columns: &[Column], space: &Space) -> Vec<f64> {
    let strip_width = strip_for_columns(columns, space).width;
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
    let strip = strip_for_columns(&workspace.columns, space);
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
