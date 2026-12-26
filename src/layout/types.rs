use std::collections::HashMap;

use crate::geometry::Rect;

use super::frames::strip_viewport;

pub type WindowId = u64;

/// A column showing no more than this many pixels of the viewport is parked.
pub const PARKED_SLIVER_WIDTH: f64 = 1.0;
/// Smallest share of its column a height command leaves a stacked window.
pub const MINIMUM_STACK_WINDOW_SHARE: f64 = 0.05;
/// A user resize sets a column no narrower than this many pixels (`learnedWidth`,
/// ScrollReconciliation.swift).
pub const MINIMUM_LEARNED_WIDTH: f64 = 80.0;
/// A user resize changes the column only when it moves the slot by at least this much.
pub const LEARNED_WIDTH_THRESHOLD: f64 = 1.0;
pub(super) const EPSILON: f64 = f64::EPSILON;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
    Next,
    Previous,
    First,
    Last,
}

impl Direction {
    pub fn parse(input: &str) -> Option<Direction> {
        Some(match input {
            "left" => Direction::Left,
            "right" => Direction::Right,
            "up" => Direction::Up,
            "down" => Direction::Down,
            "next" => Direction::Next,
            "previous" | "prev" => Direction::Previous,
            "first" => Direction::First,
            "last" => Direction::Last,
            _ => return None,
        })
    }

    pub fn name(&self) -> &'static str {
        match self {
            Direction::Left => "left",
            Direction::Right => "right",
            Direction::Up => "up",
            Direction::Down => "down",
            Direction::Next => "next",
            Direction::Previous => "previous",
            Direction::First => "first",
            Direction::Last => "last",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterFocusedColumn {
    Never,
    Always,
    OnOverflow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutSettings {
    pub default_column_width: f64,
    pub preset_column_widths: Vec<f64>,
    pub preset_window_heights: Vec<f64>,
    pub center_focused_column: CenterFocusedColumn,
    pub always_center_single_column: bool,
    /// A workspace's only tiled window fills the strip; its own width returns when a
    /// second window arrives.
    pub fill_single_window: bool,
    /// Percentage of the monitor's usable width allocated to two or more columns.
    pub display_fill_percent: f64,
    /// Share of the centered strip given to the first of two automatic columns.
    pub two_window_split: f64,
    /// Share of the centered strip given to the center of three automatic columns.
    pub three_window_center: f64,
    /// Swap a newly focused tiled window into the largest active auto-split section.
    pub focus_to_largest: bool,
    pub inner_horizontal_gap: f64,
    pub inner_vertical_gap: f64,
    pub outer_top_gap: f64,
    pub outer_right_gap: f64,
    pub outer_bottom_gap: f64,
    pub outer_left_gap: f64,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            default_column_width: 0.80,
            preset_column_widths: vec![0.33, 0.50, 0.66, 0.80],
            preset_window_heights: vec![0.33, 0.50, 0.66],
            center_focused_column: CenterFocusedColumn::Never,
            always_center_single_column: false,
            fill_single_window: true,
            display_fill_percent: 100.0,
            two_window_split: 0.50,
            three_window_center: 0.60,
            focus_to_largest: true,
            inner_horizontal_gap: 4.0,
            inner_vertical_gap: 4.0,
            outer_top_gap: 8.0,
            outer_right_gap: 8.0,
            outer_bottom_gap: 8.0,
            outer_left_gap: 8.0,
        }
    }
}

impl LayoutSettings {
    /// Gaps are configured in logical pixels; a monitor at 150 % scale gets 1.5 times as many.
    pub fn scaled(&self, scale: f64) -> LayoutSettings {
        let mut settings = self.clone();
        settings.inner_horizontal_gap *= scale;
        settings.inner_vertical_gap *= scale;
        settings.outer_top_gap *= scale;
        settings.outer_right_gap *= scale;
        settings.outer_bottom_gap *= scale;
        settings.outer_left_gap *= scale;
        settings
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnWidth {
    /// Share of the usable strip width.
    Fraction(f64),
    /// Width in pixels, gaps included; set by a native resize or a pixel width command.
    Pixels(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnWidthChange {
    Set(ColumnWidth),
    Adjust(ColumnWidth),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowHeightChange {
    /// Share of the column height, from `N%`.
    Share(f64),
    /// Change of the share, from `+N%` or `-N%`.
    Adjust(f64),
    /// Window height in pixels.
    Pixels(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub windows: Vec<WindowId>,
    pub focused_window: usize,
    pub width: ColumnWidth,
    pub pre_maximized_width: Option<ColumnWidth>,
    pub automatic_width: bool,
    /// Relative height of each stacked window. `None` splits the column evenly; a
    /// window missing here takes the mean of the others.
    pub window_heights: Option<HashMap<WindowId, f64>>,
}

impl Column {
    pub fn new(window: WindowId, width: ColumnWidth) -> Column {
        Column {
            windows: vec![window],
            focused_window: 0,
            width,
            pre_maximized_width: None,
            automatic_width: false,
            window_heights: None,
        }
    }

    pub fn automatic(window: WindowId, default_width: f64) -> Column {
        Column { automatic_width: true, ..Column::new(window, ColumnWidth::Fraction(default_width)) }
    }

    pub fn focused_window_id(&self) -> Option<WindowId> {
        self.windows.get(self.focused_window).copied()
    }

    pub(super) fn forget_height(&mut self, window: WindowId) {
        if let Some(heights) = self.window_heights.as_mut() {
            heights.remove(&window);
        }
    }
}

/// The selected window a scroll target was last resolved for, and whether it
/// overflowed the screen together with the previous selection when it became selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFocus {
    pub window_id: WindowId,
    pub centered: bool,
    /// Set by `center-column`, until selection leaves the column.
    pub pinned: bool,
    /// Where `center-visible-columns` or `expand-column-to-available-width` left the strip.
    pub held_offset: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusLayer {
    Tiled,
    Floating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceKind {
    Named,
    Ordinary,
    Trailing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub kind: WorkspaceKind,
    pub columns: Vec<Column>,
    pub focused_column: usize,
    pub floating: Vec<WindowId>,
    pub focused_floating: usize,
    pub focused_layer: FocusLayer,
    /// Left edge of the viewport in the strip, in strip widths.
    pub scroll_offset: f64,
    pub scroll_focus: Option<ScrollFocus>,
}

impl Workspace {
    pub fn new(id: impl Into<String>, kind: WorkspaceKind) -> Workspace {
        Workspace {
            id: id.into(),
            kind,
            columns: Vec::new(),
            focused_column: 0,
            floating: Vec::new(),
            focused_floating: 0,
            focused_layer: FocusLayer::Tiled,
            scroll_offset: 0.0,
            scroll_focus: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty() && self.floating.is_empty()
    }

    pub fn selected_tiled_window(&self) -> Option<WindowId> {
        self.columns.get(self.focused_column).and_then(Column::focused_window_id)
    }

    pub fn selected_floating_window(&self) -> Option<WindowId> {
        self.floating.get(self.focused_floating).copied()
    }

    /// The window that has focus while this workspace is active.
    pub fn selected_window(&self) -> Option<WindowId> {
        match self.focused_layer {
            FocusLayer::Floating => self
                .selected_floating_window()
                .or_else(|| self.selected_tiled_window()),
            FocusLayer::Tiled => self
                .selected_tiled_window()
                .or_else(|| self.selected_floating_window()),
        }
    }

    pub fn contains(&self, window: WindowId) -> bool {
        self.floating.contains(&window) || self.column_of(window).is_some()
    }

    pub fn column_of(&self, window: WindowId) -> Option<usize> {
        self.columns.iter().position(|column| column.windows.contains(&window))
    }

    pub fn windows(&self) -> Vec<WindowId> {
        let mut windows: Vec<WindowId> =
            self.columns.iter().flat_map(|column| column.windows.iter().copied()).collect();
        windows.extend(self.floating.iter().copied());
        windows
    }

    /// Selects a window of this workspace, in whichever layer it lives.
    pub fn select(&mut self, window: WindowId) -> bool {
        if let Some(index) = self.floating.iter().position(|&id| id == window) {
            self.focused_floating = index;
            self.focused_layer = FocusLayer::Floating;
            return true;
        }
        if let Some(column) = self.column_of(window) {
            self.focused_column = column;
            let row = self.columns[column].windows.iter().position(|&id| id == window).unwrap_or(0);
            self.columns[column].focused_window = row;
            self.focused_layer = FocusLayer::Tiled;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    EmptyWorkspace,
    UnsupportedDirection,
}

/// Where a workspace is laid out: its monitor's usable area and its gaps, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub viewport: Rect,
    pub settings: LayoutSettings,
}

impl Space {
    pub fn strip(&self) -> Rect {
        strip_viewport(self.viewport, &self.settings)
    }
}
