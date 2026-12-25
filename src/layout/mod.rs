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

pub use columns::{
    consume_or_expel_focused_window, cycle_width, focus_column, focus_window, insert_new_window,
    join_focused_window, maximize_column, move_focused_window, remove_window, scale_pixel_widths,
    set_width, swap_focused_window, unjoin_focused_window,
};
pub use frames::{
    claim_column_width, column_pixel_widths, column_strip_widths, compute_layout,
    compute_layout_at, fills_strip, horizontal_gaps, shown_pixel_widths, strip_viewport,
};
pub use scroll::{
    center_column, center_visible_columns, expand_column_to_available_width,
    focused_column_available_width, focused_column_scroll_target, repair_scroll,
    visible_columns_centered_offset,
};
pub use stack::{
    clamped_stack_window_share, reset_window_height, resize_stacked_window, set_window_height,
    stack_shares, stack_shares_setting, stack_slot_heights, stack_vertical_gaps, stack_weights,
    switch_preset_window_height, PRESET_HEIGHT_TOLERANCE,
};
pub use types::{
    CenterFocusedColumn, Column, ColumnWidth, ColumnWidthChange, Direction, FocusLayer,
    LayoutError, LayoutSettings, ScrollFocus, Space, WindowHeightChange, WindowId, Workspace,
    WorkspaceKind, LEARNED_WIDTH_THRESHOLD, MINIMUM_LEARNED_WIDTH, MINIMUM_STACK_WINDOW_SHARE,
    PARKED_SLIVER_WIDTH,
};
