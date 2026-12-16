//! The scrolling strip: columns, stacks, widths, and where the strip scrolls.
//!
//! Ported from Defi's `DefiCore` (`Workspace.swift`, `Layout.swift`,
//! `WorkspaceScrolling.swift`, `StackConstraints.swift`). Nothing here touches the
//! operating system, so it is tested on every platform.

use std::collections::HashMap;

use crate::geometry::Rect;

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
const EPSILON: f64 = f64::EPSILON;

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

    fn forget_height(&mut self, window: WindowId) {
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

// MARK: Columns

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

// MARK: Widths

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

// MARK: Stacks

pub fn join_focused_window(
    workspace: &mut Workspace,
    direction: Direction,
    space: &Space,
) -> Result<(), LayoutError> {
    let source = workspace.focused_column;
    if source >= workspace.columns.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let target = match direction {
        Direction::Left | Direction::Previous => source.checked_sub(1),
        Direction::Right | Direction::Next => {
            (source + 1 < workspace.columns.len()).then_some(source + 1)
        }
        _ => return Err(LayoutError::UnsupportedDirection),
    };
    let Some(target) = target else { return Ok(()) };
    let row = workspace.columns[source].focused_window;
    if row >= workspace.columns[source].windows.len() {
        return Err(LayoutError::EmptyWorkspace);
    }
    let window = workspace.columns[source].windows.remove(row);
    workspace.columns[source].forget_height(window);
    let target = if workspace.columns[source].windows.is_empty() {
        workspace.columns.remove(source);
        if source < target {
            target - 1
        } else {
            target
        }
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
    let target = match direction {
        Direction::Left | Direction::Previous => source.checked_sub(1),
        Direction::Right | Direction::Next => Some(source + 1),
        _ => return Err(LayoutError::UnsupportedDirection),
    };
    let Some(target) = target.filter(|t| *t < workspace.columns.len()) else { return Ok(()) };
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

/// Positive weights, top to bottom; a window without a valid proportion takes the mean
/// of the others, so a window joining a resized stack gets an average slot.
pub fn stack_weights(column: &Column) -> Vec<f64> {
    let known: Vec<Option<f64>> = column
        .windows
        .iter()
        .map(|id| {
            column
                .window_heights
                .as_ref()
                .and_then(|heights| heights.get(id).copied())
                .filter(|value| *value > 0.0 && value.is_finite())
        })
        .collect();
    let values: Vec<f64> = known.iter().flatten().copied().collect();
    let mean = if values.is_empty() { 1.0 } else { values.iter().sum::<f64>() / values.len() as f64 };
    known.into_iter().map(|value| value.unwrap_or(mean)).collect()
}

/// Shares of the column height, top to bottom.
pub fn stack_shares(column: &Column) -> Vec<f64> {
    let weights = stack_weights(column);
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

pub fn stack_slot_heights(column: &Column, height: f64) -> Vec<f64> {
    if column.windows.len() <= 1 {
        return vec![height];
    }
    stack_shares(column).into_iter().map(|share| share * height).collect()
}

/// The share a window of a `count`-window stack can take while every other window keeps
/// the minimum share (`clampedStackWindowShare`, StackConstraints.swift).
pub fn clamped_stack_window_share(share: f64, count: usize) -> f64 {
    share.max(MINIMUM_STACK_WINDOW_SHARE).min(1.0 - MINIMUM_STACK_WINDOW_SHARE * (count as f64 - 1.0))
}

/// Shares after giving the window at `index` `share` of the column (`stackShares`,
/// StackConstraints.swift). With `absorber` (a dragged edge) only that neighbour gives
/// or takes the difference; otherwise every other window keeps the minimum and splits
/// the rest by how far it stood above the minimum.
pub fn stack_shares_setting(current: &[f64], index: usize, share: f64, absorber: Option<usize>) -> Vec<f64> {
    let total: f64 = current.iter().sum();
    if current.len() < 2 || index >= current.len() || total <= 0.0 || !share.is_finite() {
        return current.to_vec();
    }
    let mut shares: Vec<f64> = current.iter().map(|s| s / total).collect();
    if let Some(absorber) = absorber.filter(|a| *a != index && *a < shares.len()) {
        let pair = shares[index] + shares[absorber];
        if pair < 2.0 * MINIMUM_STACK_WINDOW_SHARE {
            return shares;
        }
        shares[index] = share.max(MINIMUM_STACK_WINDOW_SHARE).min(pair - MINIMUM_STACK_WINDOW_SHARE);
        shares[absorber] = pair - shares[index];
        return shares;
    }
    let target = clamped_stack_window_share(share, shares.len());
    let spare = 1.0 - target - MINIMUM_STACK_WINDOW_SHARE * (shares.len() as f64 - 1.0);
    let excess: Vec<f64> =
        (0..shares.len()).map(|i| if i == index { 0.0 } else { (shares[i] - MINIMUM_STACK_WINDOW_SHARE).max(0.0) }).collect();
    let total_excess: f64 = excess.iter().sum();
    (0..shares.len())
        .map(|i| {
            if i == index {
                target
            } else if total_excess <= 0.0 {
                (1.0 - target) / (shares.len() as f64 - 1.0)
            } else {
                MINIMUM_STACK_WINDOW_SHARE + spare * excess[i] / total_excess
            }
        })
        .collect()
}

/// Top plus bottom gap of a stacked window: outer at the stack's ends, inner between
/// windows (`stackVerticalGaps`, StackConstraints.swift).
pub fn stack_vertical_gaps(index: usize, count: usize, settings: &LayoutSettings) -> f64 {
    let inner = settings.inner_vertical_gap.max(0.0);
    let top = if index == 0 { settings.outer_top_gap.max(0.0) } else { inner };
    let bottom = if index + 1 == count { settings.outer_bottom_gap.max(0.0) } else { inner };
    top + bottom
}

fn store_shares(column: &mut Column, shares: Vec<f64>) {
    column.window_heights = Some(column.windows.iter().copied().zip(shares).collect());
}

/// `set-window-height` (`setFocusedWindowHeight`, CommandReducer.swift). A single
/// window always fills its column. Pixel heights count the window's own gaps.
pub fn set_window_height(column: &mut Column, change: WindowHeightChange, column_height: f64, settings: &LayoutSettings) {
    let count = column.windows.len();
    if count < 2 {
        return;
    }
    let current = stack_shares(column);
    let index = column.focused_window.min(count - 1);
    let share = match change {
        WindowHeightChange::Share(share) => share,
        WindowHeightChange::Adjust(delta) => current[index] + delta,
        WindowHeightChange::Pixels(pixels) => {
            if column_height <= 0.0 {
                return;
            }
            (pixels + stack_vertical_gaps(index, count, settings)) / column_height
        }
    };
    store_shares(column, stack_shares_setting(&current, index, share, None));
}

/// A native drag of one edge of a stacked window: only the neighbour across that edge
/// gives or takes the difference.
pub fn resize_stacked_window(column: &mut Column, index: usize, share: f64, top_edge: bool) {
    let count = column.windows.len();
    if count < 2 || index >= count {
        return;
    }
    let absorber = if top_edge { index.checked_sub(1) } else { (index + 1 < count).then_some(index + 1) };
    let current = stack_shares(column);
    store_shares(column, stack_shares_setting(&current, index, share, absorber));
}

pub fn reset_window_height(column: &mut Column) {
    column.window_heights = None;
}

/// Presets match within this share (CommandReducer.swift, `switchPresetWindowHeight`).
pub const PRESET_HEIGHT_TOLERANCE: f64 = 0.005;

/// `switch-preset-window-height`: the next preset as the stack can hold it, wrapping
/// after the last, matched against the share that was asked for.
pub fn switch_preset_window_height(column: &mut Column, presets: &[f64]) {
    let count = column.windows.len();
    if count < 2 || presets.is_empty() {
        return;
    }
    let index = column.focused_window.min(count - 1);
    let current = stack_shares(column);
    let requested = current[index];
    let reachable: Vec<f64> = presets.iter().map(|p| clamped_stack_window_share(*p, count)).collect();
    let share = match reachable.iter().position(|r| (r - requested).abs() < PRESET_HEIGHT_TOLERANCE) {
        Some(found) => reachable[(found + 1) % reachable.len()],
        None => reachable
            .iter()
            .copied()
            .filter(|r| *r > requested + PRESET_HEIGHT_TOLERANCE)
            .fold(None, |min: Option<f64>, r| Some(min.map_or(r, |m| m.min(r))))
            .unwrap_or(reachable[0]),
    };
    store_shares(column, stack_shares_setting(&current, index, share, None));
}

// MARK: Frames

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

// MARK: Scrolling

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
    let point = 1.0 / space.strip().width;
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

/// Pixel widths follow a monitor's size when a column moves to another monitor.
pub fn scale_pixel_widths(column: &mut Column, factor: f64) {
    if let ColumnWidth::Pixels(width) = column.width {
        column.width = ColumnWidth::Pixels(width * factor);
    }
    if let Some(ColumnWidth::Pixels(width)) = column.pre_maximized_width {
        column.pre_maximized_width = Some(ColumnWidth::Pixels(width * factor));
    }
}
