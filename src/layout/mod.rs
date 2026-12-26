//! The scrolling strip: columns, stacks, widths, and where the strip scrolls.
//!
//! Ported from Defi's `DefiCore` (`Workspace.swift`, `Layout.swift`,
//! `WorkspaceScrolling.swift`, `StackConstraints.swift`). Nothing here touches the
//! operating system, so it is tested on every platform.

mod columns;
mod frames;
mod scroll;
mod stack;
mod types;

use crate::geometry::Rect;

pub use types::{
    CenterFocusedColumn, Column, ColumnWidth, ColumnWidthChange, Direction, FocusLayer,
    LayoutError, LayoutSettings, ScrollFocus, Space, WindowHeightChange, WindowId, Workspace,
    WorkspaceKind, PARKED_SLIVER_WIDTH,
};

impl Workspace {
    pub fn column_for_intrinsic(window: WindowId, width: f64, space: &Space) -> Column {
        Column::new(window, ColumnWidth::Pixels(width + frames::horizontal_gaps(&space.settings)))
    }

    pub fn insert_column(&mut self, column: Column, focus_inserted_window: bool, space: &Space) {
        columns::insert_new_window(self, column, focus_inserted_window, space);
    }

    pub fn insert_at_startup(&mut self, column: Column, focus: bool, space: &Space) {
        self.columns.push(column);
        if focus {
            self.focused_column = self.columns.len() - 1;
            self.focused_layer = FocusLayer::Tiled;
        }
        self.repair_scroll(space);
    }

    pub fn insert_column_at(&mut self, index: usize, column: Column, focus: bool, space: &Space) {
        let at = index.min(self.columns.len());
        self.columns.insert(at, column);
        if focus || self.columns.len() == 1 {
            self.focused_column = at;
            self.focused_layer = FocusLayer::Tiled;
        } else if at <= self.focused_column {
            self.focused_column += 1;
        }
        self.repair_scroll(space);
    }

    pub fn remove_window(&mut self, window: WindowId, space: &Space) -> bool {
        columns::remove_window(self, window, space)
    }

    pub fn focus_column(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::focus_column(self, direction, space)
    }

    pub fn focus_window(&mut self, direction: Direction) -> Result<(), LayoutError> {
        columns::focus_window(self, direction)
    }

    pub fn move_focused_window(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::move_focused_window(self, direction, space)
    }

    pub fn cycle_focused_width(&mut self, direction: Direction, extra_preset: Option<f64>, space: &Space) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        frames::claim_column_width(self, self.focused_column, space);
        let strip_width = frames::strip_for_columns(&self.columns, space).width;
        let Some(column) = self.columns.get_mut(self.focused_column) else { return };
        let mut presets = space.settings.preset_column_widths.clone();
        if let Some(extra) = extra_preset {
            if !presets.iter().any(|p| (p - extra).abs() < types::EPSILON) {
                presets.push(extra);
                presets.sort_by(f64::total_cmp);
            }
        }
        columns::cycle_width(column, direction, &presets, Some(strip_width));
        self.repair_scroll(space);
    }

    pub fn maximize_focused_column(&mut self, space: &Space) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        frames::claim_column_width(self, self.focused_column, space);
        if let Some(column) = self.columns.get_mut(self.focused_column) {
            columns::maximize_column(column, space.settings.default_column_width);
        }
        self.repair_scroll(space);
    }

    pub fn set_focused_column_width(&mut self, change: ColumnWidthChange, space: &Space) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        frames::claim_column_width(self, self.focused_column, space);
        let (strip_width, gaps) = (frames::strip_for_columns(&self.columns, space).width, frames::horizontal_gaps(&space.settings));
        if let Some(column) = self.columns.get_mut(self.focused_column) {
            columns::set_width(column, change, strip_width, gaps);
        }
        self.repair_scroll(space);
    }

    pub fn expand_focused_column(&mut self, space: &Space) {
        scroll::expand_column_to_available_width(self, space);
    }

    pub fn set_focused_window_height(&mut self, change: WindowHeightChange, space: &Space) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        if let Some(column) = self.columns.get_mut(self.focused_column) {
            stack::set_window_height(column, change, space.viewport.height, &space.settings);
        }
    }

    pub fn reset_focused_window_height(&mut self) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        if let Some(column) = self.columns.get_mut(self.focused_column) {
            stack::reset_window_height(column);
        }
    }

    pub fn switch_preset_window_height(&mut self, space: &Space) {
        if self.focused_layer == FocusLayer::Floating {
            return;
        }
        if let Some(column) = self.columns.get_mut(self.focused_column) {
            stack::switch_preset_window_height(column, &space.settings.preset_window_heights);
        }
    }

    pub fn center_focused_column(&mut self, space: &Space) {
        scroll::center_column(self, space);
    }

    pub fn center_visible_columns(&mut self, space: &Space) {
        scroll::center_visible_columns(self, space);
    }

    pub fn join_focused_window(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::join_focused_window(self, direction, space)
    }

    pub fn unjoin_focused_window(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::unjoin_focused_window(self, direction, space)
    }

    pub fn consume_or_expel_focused_window(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::consume_or_expel_focused_window(self, direction, space)
    }

    pub fn swap_focused_window(&mut self, direction: Direction, space: &Space) -> Result<(), LayoutError> {
        columns::swap_focused_window(self, direction, space)
    }

    /// Swaps the focused column's contents into the strictly largest shared auto-split
    /// section while keeping each section's slot width anchored to its position.
    pub fn promote_focused_to_largest(&mut self, space: &Space) -> bool {
        if self.focused_layer != FocusLayer::Tiled || self.focused_column >= self.columns.len() {
            return false;
        }
        let Some(target) = frames::largest_shared_slot(&self.columns, space) else {
            return false;
        };
        let source = self.focused_column;
        if source == target {
            return false;
        }
        let (first, second) = if source < target {
            let (left, right) = self.columns.split_at_mut(target);
            (&mut left[source], &mut right[0])
        } else {
            let (left, right) = self.columns.split_at_mut(source);
            (&mut right[0], &mut left[target])
        };
        std::mem::swap(&mut first.windows, &mut second.windows);
        std::mem::swap(&mut first.focused_window, &mut second.focused_window);
        std::mem::swap(&mut first.window_heights, &mut second.window_heights);
        self.focused_column = target;
        self.repair_scroll(space);
        true
    }

    pub fn learn_window_resize(&mut self, window: WindowId, frame: Rect, space: &Space) {
        let target = self.frames(space).into_iter().find(|(id, _)| *id == window).map(|(_, rect)| rect);
        let (Some(column_index), Some(target)) = (self.column_of(window), target) else { return };
        let slot = frames::shown_pixel_widths(&self.columns, space)[column_index];
        let column = &mut self.columns[column_index];
        if column.pre_maximized_width.is_none() {
            let learned = (slot + frame.width - target.width).max(types::MINIMUM_LEARNED_WIDTH);
            if (learned - slot).abs() >= types::LEARNED_WIDTH_THRESHOLD {
                column.width = ColumnWidth::Pixels(learned);
                column.automatic_width = false;
            }
        }
        let count = column.windows.len();
        if count > 1 && (frame.height - target.height).abs() >= types::LEARNED_WIDTH_THRESHOLD {
            let index = column.windows.iter().position(|id| *id == window).unwrap_or(0);
            let share = (frame.height + stack::stack_vertical_gaps(index, count, &space.settings)) / space.viewport.height;
            let top_edge = (frame.y - target.y).abs() >= types::LEARNED_WIDTH_THRESHOLD;
            stack::resize_stacked_window(column, index, share, top_edge);
        }
        self.repair_scroll(space);
    }

    pub fn frames(&self, space: &Space) -> Vec<(WindowId, Rect)> {
        frames::compute_layout(self, space)
    }

    pub fn frames_at(&self, space: &Space, scroll_offset: f64) -> Vec<(WindowId, Rect)> {
        frames::compute_layout_at(self, space, scroll_offset)
    }

    pub fn strip(&self, space: &Space) -> Rect {
        frames::strip_for_columns(&self.columns, space)
    }

    pub fn column_strip_widths(&self, space: &Space) -> Vec<f64> {
        frames::column_strip_widths(&self.columns, space)
    }

    pub fn repair_scroll(&mut self, space: &Space) {
        scroll::repair_scroll(self, space);
    }

    pub fn take_focused_column(&mut self, window_only: bool, space: &Space) -> Option<Column> {
        if self.focused_layer == FocusLayer::Floating {
            return None;
        }
        let index = self.focused_column;
        if index >= self.columns.len() {
            return None;
        }
        if window_only && self.columns[index].windows.len() > 1 {
            let source = &self.columns[index];
            let window = source.focused_window_id()?;
            let carried = Column { automatic_width: source.automatic_width, ..Column::new(window, source.width) };
            self.remove_window(window, space);
            Some(carried)
        } else {
            let column = self.columns.remove(index);
            self.focused_column = self.focused_column.min(self.columns.len().saturating_sub(1));
            self.repair_scroll(space);
            Some(column)
        }
    }

    pub fn insert_taken_column(
        &mut self,
        column: Column,
        source_strip_width: f64,
        focus: bool,
        space: &Space,
    ) -> Option<WindowId> {
        let window = column.focused_window_id();
        let index = if self.columns.is_empty() { 0 } else { (self.focused_column + 1).min(self.columns.len()) };
        self.columns.insert(index, column);
        let target_strip_width = self.strip(space).width;
        columns::scale_pixel_widths(&mut self.columns[index], target_strip_width / source_strip_width.max(1.0));
        if focus || self.columns.len() == 1 {
            self.focused_column = index;
            self.focused_layer = FocusLayer::Tiled;
        } else if index <= self.focused_column {
            self.focused_column += 1;
        }
        self.repair_scroll(space);
        window
    }
}
