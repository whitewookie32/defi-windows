//! The scrolling strip and placement planning, ported from Defi's DefiCore tests in spirit.

use defi::anim::{AnimatedRect, Spring};
use defi::classify::Classification;
use defi::config::Config;
use defi::geometry::Rect;
use defi::layout::{
    CenterFocusedColumn, Column, ColumnWidth, ColumnWidthChange, Direction, FocusLayer,
    LayoutSettings, Space, WindowHeightChange, WindowId, Workspace, WorkspaceKind,
};
use defi::state::{MonitorInfo, NewWindow, Placement, State};

fn space() -> Space {
    Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: LayoutSettings::default() }
}

fn gapless() -> Space {
    let settings = LayoutSettings {
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        ..Default::default()
    };
    Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings }
}

fn workspace_with(windows: &[WindowId], width: f64, space: &Space) -> Workspace {
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    for &id in windows {
        ws.insert_column(Column::new(id, ColumnWidth::Fraction(width)), true, space);
    }
    ws
}

fn frame(ws: &Workspace, space: &Space, id: WindowId) -> Rect {
    ws.frames(space).into_iter().find(|(w, _)| *w == id).unwrap().1
}

fn monitor(id: &str, x: f64, y: f64, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: id.into(),
        name: id.into(),
        frame: Rect::new(x, y, 1920.0, 1080.0),
        work_area: Rect::new(x, y, 1920.0, 1032.0),
        scale: 1.0,
        primary,
    }
}

fn window_on(id: u64, x: f64) -> NewWindow {
    NewWindow {
        id,
        app_id: "app.exe".into(),
        title: format!("W{id}"),
        class: "AppWindow".into(),
        frame: Rect::new(x + 100.0, 100.0, 800.0, 600.0),
        classification: Classification::Tile,
        owner: None,
        focused: true,
        at_startup: false,
    }
}

fn placement(state: &State, id: WindowId) -> Placement {
    state.plan().into_iter().find(|p| p.window == id).unwrap()
}

fn gapless_config(default_width: f64, contain_to_monitor: bool) -> Config {
    Config::parse(&format!(
        "[layout]\nfill_single_window = false\ncontain_to_monitor = {contain_to_monitor}\ndefault_column_width = {default_width}\ngaps = 0\n"
    ))
    .unwrap()
}

#[test]
fn new_windows_add_a_column_after_the_focused_one() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    assert_eq!(ws.focused_column, 2);
    ws.focus_column(Direction::First, &space).unwrap();
    ws.insert_column(Column::new(4, ColumnWidth::Fraction(0.5)), true, &space);
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![1, 4, 2, 3]);
    assert_eq!(ws.focused_column, 1);
}

#[test]
fn unfocused_insertion_keeps_the_selection() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    ws.insert_column(Column::new(3, ColumnWidth::Fraction(0.5)), false, &space);
    assert_eq!(ws.selected_window(), Some(2));
    assert_eq!(ws.columns.len(), 3);
}

#[test]
fn fractions_summing_to_one_fill_the_screen_with_exact_gaps() {
    let space = space();
    let ws = workspace_with(&[1, 2], 0.5, &space);
    let (a, b) = (frame(&ws, &space, 1), frame(&ws, &space, 2));
    // Outer gaps of 8 at the screen edges, 4 + 4 between the windows.
    assert_eq!(a.x, 8.0);
    assert_eq!(b.right(), 992.0);
    assert!((b.x - a.right() - 8.0).abs() < 1e-9);
    assert!((a.width - b.width).abs() < 1e-9);
    assert_eq!(a.y, 8.0);
    assert_eq!(a.bottom(), 792.0);
}

#[test]
fn focusing_an_off_screen_column_scrolls_just_enough_to_reveal_it() {
    let mut state = State::new(gapless_config(0.8, true), vec![monitor("one", 0.0, 0.0, true)]);
    state.window_opened(window_on(1, 0.0));
    state.window_opened(window_on(2, 0.0));
    state.window_opened(window_on(3, 0.0));
    // The last column is selected, so the strip ends at its right edge.
    assert!((state.active_workspace(0).scroll_offset - 1.4).abs() < 1e-9);
    assert!(placement(&state, 1).parked);
    state.execute(&defi::commands::Command::FocusColumn(Direction::Left));
    assert!((state.active_workspace(0).scroll_offset - 0.8).abs() < 1e-9);
    state.execute(&defi::commands::Command::FocusColumn(Direction::Left));
    assert_eq!(state.active_workspace(0).scroll_offset, 0.0);
    let first = placement(&state, 1);
    assert_eq!(first.frame.x, 0.0);
    assert!(!first.parked);
}

#[test]
fn a_visible_column_does_not_scroll() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.3, &space);
    let before = ws.scroll_offset;
    ws.focus_column(Direction::Left, &space).unwrap();
    assert_eq!(ws.scroll_offset, before);
}

#[test]
fn always_centers_and_on_overflow_centers_only_when_columns_cannot_share_the_screen() {
    let mut space = gapless();
    space.settings.center_focused_column = CenterFocusedColumn::Always;
    let ws = workspace_with(&[1, 2], 0.5, &space);
    assert!((ws.scroll_offset - 0.25).abs() < 1e-9);

    space.settings.center_focused_column = CenterFocusedColumn::OnOverflow;
    let mut ws = workspace_with(&[1, 2, 3], 0.6, &space);
    ws.focus_column(Direction::Left, &space).unwrap();
    // 0.6 + 0.6 overflows the screen, so column 2 is centered.
    assert!((ws.scroll_offset - (0.6 + 0.3 - 0.5)).abs() < 1e-9);
    let mut ws = workspace_with(&[1, 2, 3], 0.4, &space);
    let before = ws.scroll_offset;
    ws.focus_column(Direction::Left, &space).unwrap();
    assert_eq!(ws.scroll_offset, before);
}

#[test]
fn center_column_pins_until_another_column_is_selected() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.3, &space);
    ws.focus_column(Direction::First, &space).unwrap();
    ws.center_focused_column(&space);
    assert!((ws.scroll_offset - (0.15 - 0.5)).abs() < 1e-9);
    assert!(ws.scroll_focus.unwrap().pinned);
    ws.focus_column(Direction::Right, &space).unwrap();
    assert!(!ws.scroll_focus.unwrap().pinned);
}

#[test]
fn center_visible_columns_centers_the_group() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2], 0.36, &space);
    ws.focus_column(Direction::First, &space).unwrap();
    assert_eq!(ws.scroll_offset, 0.0);
    ws.center_visible_columns(&space);
    assert!((ws.scroll_offset - (0.36 - 0.5)).abs() < 1e-9);
}

#[test]
fn cycle_width_wraps_and_steps_from_off_preset_widths() {
    let mut space = gapless();
    space.settings.preset_column_widths = vec![0.33, 0.5, 0.66, 0.8];
    let mut ws = workspace_with(&[1], 0.8, &space);
    ws.cycle_focused_width(Direction::Next, None, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.33));
    ws.cycle_focused_width(Direction::Previous, None, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.8));
    ws.columns[0].width = ColumnWidth::Fraction(0.6);
    ws.cycle_focused_width(Direction::Next, None, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.66));
    ws.columns[0].width = ColumnWidth::Pixels(600.0);
    ws.cycle_focused_width(Direction::Previous, None, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.5));
}

#[test]
fn maximize_toggles_and_restores_the_previous_width() {
    let mut space = gapless();
    space.settings.preset_column_widths = vec![0.33, 0.5];
    let mut ws = workspace_with(&[1], 0.5, &space);
    ws.maximize_focused_column(&space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(1.0));
    ws.maximize_focused_column(&space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.5));
    // Cycling from a maximized column lands on the first preset that is not full width.
    ws.maximize_focused_column(&space);
    ws.cycle_focused_width(Direction::Next, None, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.33));
    assert_eq!(ws.columns[0].pre_maximized_width, None);
}

#[test]
fn set_width_clamps_and_keeps_units() {
    let space = space();
    let mut ws = workspace_with(&[1], 0.5, &space);
    ws.set_focused_column_width(ColumnWidthChange::Adjust(ColumnWidth::Fraction(0.1)), &space);
    assert!(matches!(ws.columns[0].width, ColumnWidth::Fraction(w) if (w - 0.6).abs() < 1e-9));
    // Default gaps are 4 px on each side (8 px total) on a 1008 px strip; 492 + 8 = 500 px.
    let strip_width = space.strip().width;
    ws.set_focused_column_width(ColumnWidthChange::Set(ColumnWidth::Pixels(strip_width / 2.0 - 8.0)), &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Pixels(strip_width / 2.0));
    ws.set_focused_column_width(ColumnWidthChange::Set(ColumnWidth::Fraction(3.0)), &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(1.0));
    ws.set_focused_column_width(ColumnWidthChange::Adjust(ColumnWidth::Fraction(-2.0)), &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Fraction(0.05));
}

#[test]
fn width_commands_claim_automatic_split_widths_and_resize_learning_keeps_pixels() {
    let space = gapless();
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    // Two automatic columns split the strip 50/50 under fill_single_window.
    assert!((frame(&ws, &space, 2).width - 500.0).abs() < 1e-9);
    ws.set_focused_column_width(ColumnWidthChange::Adjust(ColumnWidth::Fraction(0.1)), &space);
    assert!(matches!(ws.columns[1].width, ColumnWidth::Fraction(w) if (w - 0.6).abs() < 1e-9));
    assert!(!ws.columns[1].automatic_width);

    ws.focus_column(Direction::First, &space).unwrap();
    let left = frame(&ws, &space, 1);
    ws.learn_window_resize(1, Rect::new(left.x, left.y, 350.0, left.height), &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Pixels(350.0));
    assert!(!ws.columns[0].automatic_width);
}

#[test]
fn taken_columns_scale_pixel_widths_and_preserve_window_width_when_split_out() {
    let space = gapless();
    let mut src = workspace_with(&[1, 2], 0.5, &space);
    src.join_focused_window(Direction::Left, &space).unwrap();
    src.columns[0].width = ColumnWidth::Pixels(500.0);
    src.columns[0].automatic_width = true;
    let carried = src.take_focused_column(true, &space).unwrap();
    assert_eq!(src.columns[0].windows, vec![1]);

    let wider = Space { viewport: Rect::new(0.0, 0.0, 2000.0, 800.0), ..gapless() };
    let mut dst = Workspace::new("dst", WorkspaceKind::Named);
    let inserted = dst.insert_taken_column(carried, space.strip().width, true, &wider);
    assert_eq!(inserted, Some(2));
    assert_eq!(dst.columns[0].width, ColumnWidth::Pixels(1000.0));
    assert!(dst.columns[0].automatic_width);
}

#[test]
fn intrinsic_columns_include_horizontal_gaps_and_startup_insertion_repairs_scroll() {
    let space = space();
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_at_startup(Workspace::column_for_intrinsic(1, 600.0, &space), true, &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Pixels(608.0));
    assert_eq!(frame(&ws, &space, 1).width, space.strip().width - 8.0);
    ws.insert_at_startup(Column::new(2, ColumnWidth::Fraction(0.8)), true, &space);
    assert_eq!(ws.selected_window(), Some(2));
    assert!(ws.scroll_offset > 0.0);
}

#[test]
fn move_column_swaps_neighbours_and_moves_to_the_ends() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    ws.move_focused_window(Direction::Left, &space).unwrap();
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![1, 3, 2]);
    ws.move_focused_window(Direction::First, &space).unwrap();
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![3, 1, 2]);
    assert_eq!(ws.focused_column, 0);
}

#[test]
fn join_unjoin_consume_and_swap_build_and_split_stacks() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    assert_eq!(ws.columns.len(), 2);
    assert_eq!(ws.columns[1].windows, vec![2, 3]);
    assert_eq!(ws.selected_window(), Some(3));

    // In a stack, consume-or-expel expels to that side.
    ws.consume_or_expel_focused_window(Direction::Right, &space).unwrap();
    assert_eq!(ws.columns.len(), 3);
    assert_eq!(ws.columns[2].windows, vec![3]);
    // Alone, it joins the stack on that side.
    ws.consume_or_expel_focused_window(Direction::Left, &space).unwrap();
    assert_eq!(ws.columns[1].windows, vec![2, 3]);

    ws.unjoin_focused_window(Direction::Right, &space).unwrap();
    assert_eq!(ws.columns.len(), 3);

    ws.focus_column(Direction::First, &space).unwrap();
    ws.swap_focused_window(Direction::Right, &space).unwrap();
    assert_eq!(ws.columns[0].windows, vec![2]);
    assert_eq!(ws.columns[1].windows, vec![1]);
    assert_eq!(ws.selected_window(), Some(1));
}

#[test]
fn stacks_split_evenly_and_height_commands_keep_relative_heights() {
    let mut space = gapless();
    space.viewport.height = 900.0;
    space.settings.preset_window_heights = vec![0.33, 0.5, 0.66];
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    ws.focus_column(Direction::First, &space).unwrap();
    ws.join_focused_window(Direction::Right, &space).unwrap();
    assert_eq!(ws.columns[0].windows, vec![2, 3, 1]);
    let heights = [frame(&ws, &space, 2).height, frame(&ws, &space, 3).height, frame(&ws, &space, 1).height];
    assert!(heights.iter().all(|h| (h - 300.0).abs() < 1e-9));

    ws.focus_window(Direction::First).unwrap();
    ws.set_focused_window_height(WindowHeightChange::Share(0.5), &space);
    assert!((frame(&ws, &space, 2).height - 450.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).height - 225.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 1).height - 225.0).abs() < 1e-9);

    ws.set_focused_window_height(WindowHeightChange::Share(0.99), &space);
    assert!((frame(&ws, &space, 3).height - 45.0).abs() < 1e-9);

    ws.switch_preset_window_height(&space);
    assert!((frame(&ws, &space, 2).height - 900.0 * 0.33).abs() < 1e-9);
    ws.reset_focused_window_height();
    for id in [2, 3, 1] {
        assert!((frame(&ws, &space, id).height - 300.0).abs() < 1e-9);
    }
}

#[test]
fn moving_a_window_in_its_stack_keeps_focus_on_it() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    ws.move_focused_window(Direction::Up, &space).unwrap();
    assert_eq!(ws.columns[0].windows, vec![2, 1]);
    assert_eq!(ws.selected_window(), Some(2));
    ws.focus_window(Direction::Down).unwrap();
    assert_eq!(ws.selected_window(), Some(1));
}

#[test]
fn removing_windows_closes_empty_columns_and_clamps_focus() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    assert!(ws.remove_window(3, &space));
    assert_eq!(ws.columns.len(), 2);
    assert_eq!(ws.selected_window(), Some(2));
    assert!(!ws.remove_window(42, &space));
}

#[test]
fn expand_column_takes_the_free_space_beside_visible_columns() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2], 0.33, &space);
    ws.expand_focused_column(&space);
    assert!(matches!(ws.columns[1].width, ColumnWidth::Fraction(w) if (w - 0.67).abs() < 1e-9));
    assert_eq!(ws.scroll_offset, 0.0);
}

#[test]
fn parked_windows_wait_at_the_nearest_side_edge_away_from_other_displays() {
    let mut state = State::new(gapless_config(0.5, false), vec![monitor("main", 0.0, 0.0, true)]);
    state.window_opened(window_on(1, 0.0));
    state.window_opened(window_on(2, 0.0));
    state.window_opened(window_on(3, 0.0));
    let parked = placement(&state, 1);
    assert!(parked.parked);
    assert_eq!(parked.frame.x, -parked.frame.width + 1.0);

    // With a display on the left, the window parks at the right edge instead.
    state.set_monitors(vec![monitor("left", -1920.0, 0.0, false), monitor("main", 0.0, 0.0, true)]);
    let parked = placement(&state, 1);
    assert!(parked.parked);
    assert_eq!(parked.frame.x, 1920.0 - 1.0);
}

#[test]
fn contained_parked_windows_wait_off_every_display_when_no_edge_is_clear() {
    let left = monitor("left", 0.0, 0.0, true);
    let middle = monitor("middle", 1920.0, 0.0, false);
    let right = monitor("right", 3840.0, 0.0, false);
    let below = monitor("below", 1920.0, 1080.0, false);
    let mut state = State::new(gapless_config(0.5, true), vec![left.clone(), middle.clone()]);
    state.window_opened(window_on(1, 1920.0));
    state.window_opened(window_on(2, 1920.0));
    state.window_opened(window_on(3, 1920.0));
    // One free edge: the usual sliver spot.
    let free = placement(&state, 1);
    assert!(free.parked);
    assert_eq!(free.frame.x, 3840.0 - 1.0);

    // Neighbours on both sides and below: without containment, parking overlaps below;
    // with containment, it moves below every display and overlaps none of them.
    state.set_monitors(vec![left.clone(), middle.clone(), right.clone(), below.clone()]);
    state.set_config(gapless_config(0.5, false));
    let uncontained = placement(&state, 1);
    assert!(uncontained.parked);
    assert!(uncontained.frame.intersection_area(&below.frame) > 0.0);

    state.set_config(gapless_config(0.5, true));
    let contained = placement(&state, 1);
    assert!(contained.parked);
    assert!(contained.frame.y >= below.frame.bottom());
    for display in [left.frame, middle.frame, right.frame, below.frame] {
        assert_eq!(contained.frame.intersection_area(&display), 0.0);
    }
}

#[test]
fn partly_scrolled_columns_are_trimmed_only_at_an_edge_shared_with_another_display() {
    let left = monitor("left", 0.0, 0.0, true);
    let right = monitor("right", 1920.0, 0.0, false);
    let mut state = State::new(gapless_config(0.6, true), vec![left.clone(), right]);
    state.window_opened(window_on(1, 0.0));
    state.window_opened(window_on(2, 0.0));
    state.window_opened(window_on(3, 0.0));
    // Over empty desktop on the left, column 2 keeps its full width.
    let over_empty = placement(&state, 2);
    assert!(!over_empty.parked);
    assert!((over_empty.frame.x - -384.0).abs() < 1e-9, "over_empty={over_empty:?}");
    assert!((over_empty.frame.width - 1152.0).abs() < 1e-9, "over_empty={over_empty:?}");

    // Scrolling left makes column 2 overhang onto the right monitor, so it is clipped.
    state.execute(&defi::commands::Command::FocusColumn(Direction::First));
    let clipped = placement(&state, 2);
    assert!(!clipped.parked);
    assert_eq!(clipped.frame, Rect::new(1152.0, 0.0, 768.0, 1032.0));

    // Removing the right monitor leaves empty desktop, so clipping stops.
    state.set_monitors(vec![left]);
    let unclipped = placement(&state, 2);
    assert_eq!(unclipped.frame, Rect::new(1152.0, 0.0, 1152.0, 1032.0));
}

#[test]
fn other_windows_keep_the_minimum_and_split_the_rest_by_their_excess() {
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 1000.0), ..gapless() };
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    ws.focus_column(Direction::First, &space).unwrap();
    ws.join_focused_window(Direction::Right, &space).unwrap();
    ws.focus_window(Direction::First).unwrap();
    ws.set_focused_window_height(WindowHeightChange::Share(0.6), &space);
    // Drag window 2's bottom edge to 0.3 so the stack holds 0.6 / 0.3 / 0.1.
    let second = frame(&ws, &space, 3);
    ws.learn_window_resize(3, Rect::new(second.x, second.y, second.width, 300.0), &space);
    assert!((frame(&ws, &space, 2).height - 600.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).height - 300.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 1).height - 100.0).abs() < 1e-9);

    ws.focus_window(Direction::First).unwrap();
    ws.set_focused_window_height(WindowHeightChange::Share(0.2), &space);
    let spare = 1.0 - 0.2 - 0.1;
    let h1 = frame(&ws, &space, 3).height / 1000.0;
    let h2 = frame(&ws, &space, 1).height / 1000.0;
    assert!((h1 - (0.05 + spare * 0.25 / 0.30)).abs() < 1e-9);
    assert!((h2 - (0.05 + spare * 0.05 / 0.30)).abs() < 1e-9);
    let total: f64 = [2, 3, 1].into_iter().map(|id| frame(&ws, &space, id).height).sum();
    assert!((total - 1000.0).abs() < 1e-9);
}

#[test]
fn dragging_a_stack_edge_moves_only_the_neighbour_across_it() {
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 1000.0), ..gapless() };
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    ws.focus_column(Direction::First, &space).unwrap();
    ws.join_focused_window(Direction::Right, &space).unwrap();
    ws.focus_window(Direction::First).unwrap();
    ws.set_focused_window_height(WindowHeightChange::Share(0.4), &space);
    // Stack is now 0.4 / 0.3 / 0.3; drag the middle window's top edge up so it takes 0.5.
    let middle = frame(&ws, &space, 3);
    ws.learn_window_resize(3, Rect::new(middle.x, middle.y - 200.0, middle.width, 500.0), &space);
    assert!((frame(&ws, &space, 2).height - 200.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).height - 500.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 1).height - 300.0).abs() < 1e-9);
}

#[test]
fn preset_heights_step_through_what_the_stack_can_hold() {
    let mut space = gapless();
    space.viewport.height = 1000.0;
    space.settings.preset_window_heights = vec![0.33, 0.5, 0.66];
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    // An even split of 0.5 matches the 0.50 preset, so the next one is 0.66.
    ws.switch_preset_window_height(&space);
    assert!((frame(&ws, &space, 2).height - 660.0).abs() < 1e-9);
    ws.switch_preset_window_height(&space);
    assert!((frame(&ws, &space, 2).height - 330.0).abs() < 1e-9);
}

#[test]
fn pixel_heights_count_the_windows_own_gaps() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    // The lower window has an inner gap of 4 above and the outer gap of 8 below.
    ws.set_focused_window_height(WindowHeightChange::Pixels(388.0), &space);
    assert!((frame(&ws, &space, 2).height - 388.0).abs() < 1e-9);
}

#[test]
fn the_spring_follows_the_originals_closed_form() {
    let spring = Spring { stiffness: 800.0, damping_ratio: 0.9 };
    assert!((spring.omega() - 800f64.sqrt()).abs() < 1e-12);
    assert_eq!(spring.remaining(0.0, 0.0), 1.0);
    assert_eq!(spring.rate(0.0, 0.0), 0.0);
    // A short move still lasts the minimum; a long one lasts longer, within the settle time.
    assert_eq!(spring.visual_stop(1.0, 0.0), 0.12);
    let long = spring.visual_stop(2000.0, 0.0);
    assert!(long > 0.12 && long <= spring.settling_duration());
    assert!(spring.remaining(long, 0.0).abs() * 2000.0 < 2.0);
}

#[test]
fn the_spring_settles_on_its_target() {
    let spring = Spring { stiffness: 800.0, damping_ratio: 0.9 };
    let mut rect = AnimatedRect::at(Rect::new(0.0, 0.0, 100.0, 100.0));
    let target = Rect::new(500.0, 20.0, 300.0, 100.0);
    let mut frames = 0;
    while !rect.step(&spring, target, 1.0 / 60.0) {
        frames += 1;
        assert!(frames < 120, "the spring should settle within two seconds");
    }
    assert_eq!(rect.rect(), target);
}

#[test]
fn display_fill_applies_to_multi_column_strips_and_bypasses_lone_windows() {
    let settings = LayoutSettings {
        display_fill_percent: 80.0,
        two_window_split: 0.60,
        three_window_center: 0.60,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings };

    // Lone window fills 100% of full strip (outer gaps 8 px on each side), bypassing 80% Display Fill.
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    let lone = frame(&ws, &space, 1);
    assert!((lone.x - 8.0).abs() < 1e-9, "{lone:?}");
    assert!((lone.right() - 992.0).abs() < 1e-9, "{lone:?}");

    // Two automatic columns fill the centered 80% strip (width 793.6, x 103.2) split 60/40.
    // Full strip: [4.0, 996.0], width 992.0; 80% strip: [103.2, 896.8], width 793.6.
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    let (left, right) = (frame(&ws, &space, 1), frame(&ws, &space, 2));
    assert!((left.x - 107.2).abs() < 1e-9, "{left:?}");
    assert!((right.right() - 892.8).abs() < 1e-9, "{right:?}");
    assert!((right.x - left.right() - 8.0).abs() < 1e-9, "{left:?} {right:?}");
    let left_slot = left.width + 8.0;
    let right_slot = right.width + 8.0;
    assert!((left_slot / (left_slot + right_slot) - 0.60).abs() < 1e-9);
    assert!((right_slot / (left_slot + right_slot) - 0.40).abs() < 1e-9);
}

#[test]
fn three_automatic_columns_fill_20_60_20_and_preserve_manual_widths() {
    let mut settings = LayoutSettings {
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        three_window_center: 0.60,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: settings.clone() };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    ws.insert_column(Column::automatic(3, 0.8), true, &space);
    assert!((frame(&ws, &space, 1).width - 200.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 600.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).width - 200.0).abs() < 1e-9);
    assert_eq!(ws.scroll_offset, 0.0);

    // Custom center share 0.50 -> 25/50/25.
    settings.three_window_center = 0.50;
    let custom_space = Space { viewport: space.viewport, settings: settings.clone() };
    assert!((frame(&ws, &custom_space, 1).width - 250.0).abs() < 1e-9);
    assert!((frame(&ws, &custom_space, 2).width - 500.0).abs() < 1e-9);
    assert!((frame(&ws, &custom_space, 3).width - 250.0).abs() < 1e-9);

    // Resizing column 1 to 300 px keeps it manual; columns 2 and 3 split the remaining 700 px
    // proportionally to their target weights (0.60 : 0.20 = 3 : 1 -> 525 and 175).
    let first = frame(&ws, &space, 1);
    ws.learn_window_resize(1, Rect::new(first.x, first.y, 300.0, first.height), &space);
    assert!((frame(&ws, &space, 1).width - 300.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 525.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).width - 175.0).abs() < 1e-9);

    // Resizing column 1 to 900 px leaves less than MINIMUM_LEARNED_WIDTH for the sides, so
    // automatic columns fall back to stored widths instead of collapsing below 80 px.
    let first = frame(&ws, &space, 1);
    ws.learn_window_resize(1, Rect::new(first.x, first.y, 900.0, first.height), &space);
    assert!((frame(&ws, &space, 1).width - 900.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 800.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).width - 800.0).abs() < 1e-9);
}

#[test]
fn display_fill_scales_proportionally_across_dpi_and_four_columns_scroll() {
    let base = LayoutSettings {
        display_fill_percent: 80.0,
        two_window_split: 0.50,
        ..Default::default()
    };
    let s1 = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: base.scaled(1.0) };
    let s15 = Space { viewport: Rect::new(0.0, 0.0, 1500.0, 1200.0), settings: base.scaled(1.5) };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &s1);
    ws.insert_column(Column::automatic(2, 0.8), true, &s1);
    let (a1, b1) = (frame(&ws, &s1, 1), frame(&ws, &s1, 2));
    let (a15, b15) = (frame(&ws, &s15, 1), frame(&ws, &s15, 2));
    assert!((a15.x - a1.x * 1.5).abs() < 1e-9);
    assert!((a15.width - a1.width * 1.5).abs() < 1e-9);
    assert!((b15.x - b1.x * 1.5).abs() < 1e-9);
    assert!((b15.width - b1.width * 1.5).abs() < 1e-9);

    // Adding two more columns (4 total) scrolls horizontally at default_column_width inside the 80% strip.
    ws.insert_column(Column::automatic(3, 0.8), true, &s1);
    ws.insert_column(Column::automatic(4, 0.8), true, &s1);
    let strip_width = 992.0 * 0.8;
    assert!((frame(&ws, &s1, 4).width - (strip_width * 0.8 - 8.0)).abs() < 1e-9);
    assert!(ws.scroll_offset > 2.0);
}

#[test]
fn display_fill_and_learn_resize_agree_on_centered_strip() {
    let settings = LayoutSettings {
        display_fill_percent: 80.0,
        two_window_split: 0.50,
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    // Centered 80% strip is [100, 900]; each column starts at 400 px.
    let left = frame(&ws, &space, 1);
    assert!((left.x - 100.0).abs() < 1e-9);
    assert!((left.width - 400.0).abs() < 1e-9);

    // Resizing col 1 to 300 px leaves 500 px for col 2 inside the centered strip.
    ws.learn_window_resize(1, Rect::new(left.x, left.y, 300.0, left.height), &space);
    assert_eq!(ws.columns[0].width, ColumnWidth::Pixels(300.0));
    assert!((frame(&ws, &space, 1).width - 300.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 500.0).abs() < 1e-9);
}

#[test]
fn display_fill_enforces_minimum_usable_width_on_narrow_viewports() {
    let settings = LayoutSettings {
        display_fill_percent: 40.0,
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        ..Default::default()
    };
    // 40% of 300 = 120, clamped up to MINIMUM_LEARNED_WIDTH * 2 = 160 for 2 columns.
    let space = Space { viewport: Rect::new(0.0, 0.0, 300.0, 600.0), settings };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    let (a, b) = (frame(&ws, &space, 1), frame(&ws, &space, 2));
    assert!((a.x - 70.0).abs() < 1e-9, "{a:?}");
    assert!((a.width - 80.0).abs() < 1e-9, "{a:?}");
    assert!((b.width - 80.0).abs() < 1e-9, "{b:?}");
}

#[test]
fn two_automatic_columns_fill_the_strip_even_when_default_width_sum_is_below_one() {
    let settings = LayoutSettings {
        default_column_width: 0.40,
        two_window_split: 0.65,
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.40), true, &space);
    ws.insert_column(Column::automatic(2, 0.40), true, &space);
    assert!((frame(&ws, &space, 1).width - 650.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 350.0).abs() < 1e-9);
}

#[test]
fn display_fill_applies_to_single_stack_and_disabled_auto_fill_only_bypasses_lone_window() {
    let base = LayoutSettings {
        display_fill_percent: 60.0,
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        ..Default::default()
    };
    let on = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: LayoutSettings { fill_single_window: true, ..base.clone() } };
    let off = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: LayoutSettings { fill_single_window: false, ..base } };

    // Lone single window with fill_single_window = true bypasses Display Fill.
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &on);
    let lone = frame(&ws, &on, 1);
    assert!((lone.x - 0.0).abs() < 1e-9 && (lone.width - 1000.0).abs() < 1e-9, "{lone:?}");

    // With fill_single_window = false, even one single window uses the centered 60% strip (width 600, x 200).
    let single_off = frame(&ws, &off, 1);
    assert!((single_off.x - 200.0).abs() < 1e-9, "{single_off:?}");
    assert!((single_off.width - 480.0).abs() < 1e-9, "{single_off:?}");

    // A single column with a vertical stack applies Display Fill even when fill_single_window = true.
    ws.insert_column(Column::automatic(2, 0.8), true, &on);
    ws.join_focused_window(Direction::Left, &on).unwrap();
    assert_eq!(ws.columns.len(), 1);
    assert_eq!(ws.columns[0].windows.len(), 2);
    let stacked = frame(&ws, &on, 1);
    assert!((stacked.x - 200.0).abs() < 1e-9, "{stacked:?}");
    assert!((stacked.width - 480.0).abs() < 1e-9, "{stacked:?}");
}

#[test]
fn parking_and_pointer_focus_respect_centered_display_fill_strip() {
    let config = Config::parse(
        "[layout]\nfill_percent = 60\nfill_single_window = false\ndefault_column_width = 0.8\ngaps = 0\n[input]\nfocus_follows_mouse_max_scroll_amount = 0.0\n",
    )
    .unwrap();
    let mut state = State::new(config, vec![monitor("main", 0.0, 0.0, true)]);
    for id in 1..=4 {
        state.window_opened(window_on(id, 0.0));
    }
    // Focused column is 4, so column 1 sits outside the centered 60% strip.
    assert!(placement(&state, 1).parked);
    assert!(!state.pointer_focus_allowed(1));
    assert!(!placement(&state, 4).parked);

    // Move focus to column 1: column 4 is now parked outside the centered strip.
    state.execute(&defi::commands::Command::FocusColumn(Direction::First));
    assert!(!placement(&state, 1).parked);
    assert!(placement(&state, 4).parked);
    assert!(!state.pointer_focus_allowed(4));
}

#[test]
fn moving_a_lone_pixel_column_scales_using_its_actual_strip_width() {
    let config = Config::parse("[layout]\nfill_percent = 50\nfill_single_window = false\ngaps = 0\n").unwrap();
    let left = MonitorInfo {
        id: "left".into(),
        name: "left".into(),
        frame: Rect::new(0.0, 0.0, 1000.0, 800.0),
        work_area: Rect::new(0.0, 0.0, 1000.0, 800.0),
        scale: 1.0,
        primary: true,
    };
    let right = MonitorInfo {
        id: "right".into(),
        name: "right".into(),
        frame: Rect::new(1000.0, 0.0, 2000.0, 800.0),
        work_area: Rect::new(1000.0, 0.0, 2000.0, 800.0),
        scale: 1.0,
        primary: false,
    };
    let mut state = State::new(config, vec![left, right]);
    state.window_opened(window_on(1, 0.0));
    let f = placement(&state, 1).frame;
    state.window_resized(1, Rect::new(f.x, f.y, 300.0, f.height));
    state.execute(&defi::commands::Command::MoveColumnToMonitor(Direction::Right));
    // Source strip: 500 px -> Target strip: 1000 px -> 300 px scales to 600 px.
    assert_eq!(state.active_workspace(1).columns[0].width, ColumnWidth::Pixels(600.0));
}

#[test]
fn promote_focused_to_largest_swaps_contents_in_three_and_asymmetric_two_splits() {
    let settings = LayoutSettings {
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        three_window_center: 0.60,
        two_window_split: 0.50,
        focus_to_largest: true,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: settings.clone() };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    ws.insert_column(Column::automatic(3, 0.8), true, &space);

    // Focusing left (0) swaps window 1 into center (1); focusing right (2) swaps window 3 in.
    ws.select(1);
    assert!(ws.promote_focused_to_largest(&space));
    assert_eq!(ws.focused_column, 1);
    assert_eq!(ws.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), vec![2, 1, 3]);
    assert!(!ws.promote_focused_to_largest(&space), "already in center is a no-op");
    ws.select(3);
    assert!(ws.promote_focused_to_largest(&space));
    assert_eq!(ws.focused_column, 1);
    assert_eq!(ws.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), vec![2, 3, 1]);

    // Equal 50/50 2-window split does not swap; asymmetric 65/35 and 35/65 swap into the larger side.
    let mut ws2 = Workspace::new("two", WorkspaceKind::Named);
    ws2.insert_column(Column::automatic(1, 0.8), true, &space);
    ws2.insert_column(Column::automatic(2, 0.8), true, &space);
    ws2.select(2);
    assert!(!ws2.promote_focused_to_largest(&space));
    let left_big = Space {
        viewport: space.viewport,
        settings: LayoutSettings { two_window_split: 0.65, ..settings.clone() },
    };
    assert!(ws2.promote_focused_to_largest(&left_big));
    assert_eq!(ws2.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), vec![2, 1]);
    assert_eq!(ws2.focused_column, 0);
    let right_big = Space {
        viewport: space.viewport,
        settings: LayoutSettings { two_window_split: 0.35, ..settings },
    };
    assert!(ws2.promote_focused_to_largest(&right_big));
    assert_eq!(ws2.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(ws2.focused_column, 1);
}

#[test]
fn promote_focused_to_largest_keeps_manual_widths_stack_heights_and_respects_guards() {
    let settings = LayoutSettings {
        inner_horizontal_gap: 0.0,
        inner_vertical_gap: 0.0,
        outer_top_gap: 0.0,
        outer_right_gap: 0.0,
        outer_bottom_gap: 0.0,
        outer_left_gap: 0.0,
        three_window_center: 0.60,
        focus_to_largest: true,
        ..Default::default()
    };
    let space = Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: settings.clone() };
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    ws.insert_column(Column::automatic(1, 0.8), true, &space);
    ws.insert_column(Column::automatic(2, 0.8), true, &space);
    ws.insert_column(Column::automatic(3, 0.8), true, &space);
    // Stack window 4 under 1 and give window 4 a custom height share.
    ws.insert_column_at(1, Column::automatic(4, 0.8), true, &space);
    ws.join_focused_window(Direction::Left, &space).unwrap();
    // Manually widen center column (2) to 70% so sides share 15% / 15%.
    ws.select(2);
    ws.set_focused_column_width(ColumnWidthChange::Set(ColumnWidth::Fraction(0.70)), &space);
    ws.select(4);
    ws.set_focused_window_height(WindowHeightChange::Share(0.30), &space);
    assert!(ws.promote_focused_to_largest(&space));
    assert_eq!(ws.focused_column, 1);
    assert_eq!(ws.columns[1].windows, vec![1, 4]);
    assert_eq!(ws.columns[1].focused_window, 1);
    assert_eq!(ws.columns[1].width, ColumnWidth::Fraction(0.70));
    assert!(!ws.columns[1].automatic_width);
    assert!((frame(&ws, &space, 1).width - 700.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 2).width - 150.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 3).width - 150.0).abs() < 1e-9);
    assert!((frame(&ws, &space, 4).height - 240.0).abs() < 1e-9);

    // Guards: disabled flag, floating focus layer, maximized column, and 4+ columns.
    ws.select(2);
    let disabled = Space {
        viewport: space.viewport,
        settings: LayoutSettings { focus_to_largest: false, ..settings },
    };
    assert!(!ws.promote_focused_to_largest(&disabled));
    ws.focused_layer = FocusLayer::Floating;
    assert!(!ws.promote_focused_to_largest(&space));
    ws.focused_layer = FocusLayer::Tiled;
    ws.maximize_focused_column(&space);
    ws.select(3);
    assert!(!ws.promote_focused_to_largest(&space));
    ws.select(2);
    ws.maximize_focused_column(&space);
    ws.insert_column(Column::automatic(5, 0.8), true, &space);
    assert_eq!(ws.columns.len(), 4);
    ws.select(1);
    assert!(!ws.promote_focused_to_largest(&space));
}
