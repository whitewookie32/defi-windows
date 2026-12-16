//! The scrolling strip, ported from Defi's DefiCore tests in spirit.

use defi::anim::{AnimatedRect, Spring};
use defi::geometry::Rect;
use defi::layout::*;
use defi::parking::{clip_to_display, contained_parked_frame, is_parked, parked_frame};

fn space() -> Space {
    Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings: LayoutSettings::default() }
}

fn gapless() -> Space {
    let mut settings = LayoutSettings::default();
    settings.inner_horizontal_gap = 0.0;
    settings.inner_vertical_gap = 0.0;
    settings.outer_top_gap = 0.0;
    settings.outer_right_gap = 0.0;
    settings.outer_bottom_gap = 0.0;
    settings.outer_left_gap = 0.0;
    Space { viewport: Rect::new(0.0, 0.0, 1000.0, 800.0), settings }
}

fn workspace_with(windows: &[WindowId], width: f64, space: &Space) -> Workspace {
    let mut ws = Workspace::new("test", WorkspaceKind::Named);
    for &id in windows {
        insert_new_window(&mut ws, Column::new(id, ColumnWidth::Fraction(width)), true, space);
    }
    ws
}

fn frame(ws: &Workspace, space: &Space, id: WindowId) -> Rect {
    compute_layout(ws, space).into_iter().find(|(w, _)| *w == id).unwrap().1
}

#[test]
fn new_windows_add_a_column_after_the_focused_one() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    assert_eq!(ws.focused_column, 2);
    focus_column(&mut ws, Direction::First, &space).unwrap();
    insert_new_window(&mut ws, Column::new(4, ColumnWidth::Fraction(0.5)), true, &space);
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![1, 4, 2, 3]);
    assert_eq!(ws.focused_column, 1);
}

#[test]
fn unfocused_insertion_keeps_the_selection() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    insert_new_window(&mut ws, Column::new(3, ColumnWidth::Fraction(0.5)), false, &space);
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
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.8, &space);
    // The last column is selected, so the strip ends at its right edge.
    assert!((ws.scroll_offset - 1.4).abs() < 1e-9);
    assert!(is_parked(&frame(&ws, &space, 1), &space.viewport));
    focus_column(&mut ws, Direction::Left, &space).unwrap();
    assert!((ws.scroll_offset - 0.8).abs() < 1e-9);
    focus_column(&mut ws, Direction::Left, &space).unwrap();
    assert_eq!(ws.scroll_offset, 0.0);
    let first = frame(&ws, &space, 1);
    assert_eq!(first.x, 0.0);
    assert!(!is_parked(&first, &space.viewport));
}

#[test]
fn a_visible_column_does_not_scroll() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.3, &space);
    let before = ws.scroll_offset;
    focus_column(&mut ws, Direction::Left, &space).unwrap();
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
    focus_column(&mut ws, Direction::Left, &space).unwrap();
    // 0.6 + 0.6 overflows the screen, so column 2 is centered.
    assert!((ws.scroll_offset - (0.6 + 0.3 - 0.5)).abs() < 1e-9);
    let mut ws = workspace_with(&[1, 2, 3], 0.4, &space);
    let before = ws.scroll_offset;
    focus_column(&mut ws, Direction::Left, &space).unwrap();
    assert_eq!(ws.scroll_offset, before);
}

#[test]
fn center_column_pins_until_another_column_is_selected() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.3, &space);
    focus_column(&mut ws, Direction::First, &space).unwrap();
    center_column(&mut ws, &space);
    assert!((ws.scroll_offset - (0.15 - 0.5)).abs() < 1e-9);
    assert!(ws.scroll_focus.unwrap().pinned);
    focus_column(&mut ws, Direction::Right, &space).unwrap();
    assert!(!ws.scroll_focus.unwrap().pinned);
}

#[test]
fn center_visible_columns_centers_the_group() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2], 0.36, &space);
    focus_column(&mut ws, Direction::First, &space).unwrap();
    assert_eq!(ws.scroll_offset, 0.0);
    center_visible_columns(&mut ws, &space);
    assert!((ws.scroll_offset - (0.36 - 0.5)).abs() < 1e-9);
}

#[test]
fn cycle_width_wraps_and_steps_from_off_preset_widths() {
    let presets = [0.33, 0.5, 0.66, 0.8];
    let mut column = Column::new(1, ColumnWidth::Fraction(0.8));
    cycle_width(&mut column, Direction::Next, &presets, Some(1000.0));
    assert_eq!(column.width, ColumnWidth::Fraction(0.33));
    cycle_width(&mut column, Direction::Previous, &presets, Some(1000.0));
    assert_eq!(column.width, ColumnWidth::Fraction(0.8));
    column.width = ColumnWidth::Fraction(0.6);
    cycle_width(&mut column, Direction::Next, &presets, Some(1000.0));
    assert_eq!(column.width, ColumnWidth::Fraction(0.66));
    column.width = ColumnWidth::Pixels(600.0);
    cycle_width(&mut column, Direction::Previous, &presets, Some(1000.0));
    assert_eq!(column.width, ColumnWidth::Fraction(0.5));
}

#[test]
fn maximize_toggles_and_restores_the_previous_width() {
    let mut column = Column::new(1, ColumnWidth::Fraction(0.5));
    maximize_column(&mut column, 0.8);
    assert_eq!(column.width, ColumnWidth::Fraction(1.0));
    maximize_column(&mut column, 0.8);
    assert_eq!(column.width, ColumnWidth::Fraction(0.5));
    // Cycling from a maximized column lands on the first preset that is not full width.
    maximize_column(&mut column, 0.8);
    cycle_width(&mut column, Direction::Next, &[0.33, 0.5], Some(1000.0));
    assert_eq!(column.width, ColumnWidth::Fraction(0.33));
    assert_eq!(column.pre_maximized_width, None);
}

#[test]
fn set_width_clamps_and_keeps_units() {
    let mut column = Column::new(1, ColumnWidth::Fraction(0.5));
    set_width(&mut column, ColumnWidthChange::Adjust(ColumnWidth::Fraction(0.1)), 1000.0, 8.0);
    assert!(matches!(column.width, ColumnWidth::Fraction(w) if (w - 0.6).abs() < 1e-9));
    set_width(&mut column, ColumnWidthChange::Set(ColumnWidth::Pixels(492.0)), 1000.0, 8.0);
    assert_eq!(column.width, ColumnWidth::Pixels(500.0));
    set_width(&mut column, ColumnWidthChange::Set(ColumnWidth::Fraction(3.0)), 1000.0, 8.0);
    assert_eq!(column.width, ColumnWidth::Fraction(1.0));
    set_width(&mut column, ColumnWidthChange::Adjust(ColumnWidth::Fraction(-2.0)), 1000.0, 8.0);
    assert_eq!(column.width, ColumnWidth::Fraction(0.05));
}

#[test]
fn move_column_swaps_neighbours_and_moves_to_the_ends() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    move_focused_window(&mut ws, Direction::Left, &space).unwrap();
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![1, 3, 2]);
    move_focused_window(&mut ws, Direction::First, &space).unwrap();
    let order: Vec<_> = ws.columns.iter().map(|c| c.windows[0]).collect();
    assert_eq!(order, vec![3, 1, 2]);
    assert_eq!(ws.focused_column, 0);
}

#[test]
fn join_unjoin_consume_and_swap_build_and_split_stacks() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    join_focused_window(&mut ws, Direction::Left, &space).unwrap();
    assert_eq!(ws.columns.len(), 2);
    assert_eq!(ws.columns[1].windows, vec![2, 3]);
    assert_eq!(ws.selected_window(), Some(3));

    // In a stack, consume-or-expel expels to that side.
    consume_or_expel_focused_window(&mut ws, Direction::Right, &space).unwrap();
    assert_eq!(ws.columns.len(), 3);
    assert_eq!(ws.columns[2].windows, vec![3]);
    // Alone, it joins the stack on that side.
    consume_or_expel_focused_window(&mut ws, Direction::Left, &space).unwrap();
    assert_eq!(ws.columns[1].windows, vec![2, 3]);

    unjoin_focused_window(&mut ws, Direction::Right, &space).unwrap();
    assert_eq!(ws.columns.len(), 3);

    focus_column(&mut ws, Direction::First, &space).unwrap();
    swap_focused_window(&mut ws, Direction::Right, &space).unwrap();
    assert_eq!(ws.columns[0].windows, vec![2]);
    assert_eq!(ws.columns[1].windows, vec![1]);
    assert_eq!(ws.selected_window(), Some(1));
}

#[test]
fn stacks_split_evenly_and_height_commands_keep_relative_heights() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    join_focused_window(&mut ws, Direction::Left, &space).unwrap();
    focus_column(&mut ws, Direction::First, &space).unwrap();
    join_focused_window(&mut ws, Direction::Right, &space).unwrap();
    let column = &mut ws.columns[0];
    assert_eq!(column.windows, vec![2, 3, 1]);
    let heights = stack_slot_heights(column, 900.0);
    assert!(heights.iter().all(|h| (h - 300.0).abs() < 1e-9));

    column.focused_window = 0;
    set_window_height(column, WindowHeightChange::Share(0.5), 900.0, &space.settings);
    let shares = stack_shares(column);
    assert!((shares[0] - 0.5).abs() < 1e-9);
    assert!((shares[1] - 0.25).abs() < 1e-9 && (shares[2] - 0.25).abs() < 1e-9);

    set_window_height(column, WindowHeightChange::Share(0.99), 900.0, &space.settings);
    let shares = stack_shares(column);
    assert!((shares[1] - MINIMUM_STACK_WINDOW_SHARE).abs() < 1e-9);

    switch_preset_window_height(column, &[0.33, 0.5, 0.66]);
    assert!((stack_shares(column)[0] - 0.33).abs() < 1e-9);
    reset_window_height(column);
    assert!(stack_shares(column).iter().all(|s| (s - 1.0 / 3.0).abs() < 1e-9));
}

#[test]
fn moving_a_window_in_its_stack_keeps_focus_on_it() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    join_focused_window(&mut ws, Direction::Left, &space).unwrap();
    move_focused_window(&mut ws, Direction::Up, &space).unwrap();
    assert_eq!(ws.columns[0].windows, vec![2, 1]);
    assert_eq!(ws.selected_window(), Some(2));
    focus_window(&mut ws, Direction::Down).unwrap();
    assert_eq!(ws.selected_window(), Some(1));
}

#[test]
fn removing_windows_closes_empty_columns_and_clamps_focus() {
    let space = space();
    let mut ws = workspace_with(&[1, 2, 3], 0.5, &space);
    assert!(remove_window(&mut ws, 3, &space));
    assert_eq!(ws.columns.len(), 2);
    assert_eq!(ws.selected_window(), Some(2));
    assert!(!remove_window(&mut ws, 42, &space));
}

#[test]
fn expand_column_takes_the_free_space_beside_visible_columns() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2], 0.33, &space);
    expand_column_to_available_width(&mut ws, &space);
    assert!(matches!(ws.columns[1].width, ColumnWidth::Fraction(w) if (w - 0.67).abs() < 1e-9));
    assert_eq!(ws.scroll_offset, 0.0);
}

#[test]
fn parked_windows_wait_at_the_nearest_side_edge_away_from_other_displays() {
    let display = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let work = Rect::new(0.0, 0.0, 1920.0, 1032.0);
    let left_window = Rect::new(-500.0, 8.0, 800.0, 1000.0);
    let parked = parked_frame(left_window, display, work, &[]);
    assert_eq!(parked.x, -800.0 + 1.0);
    // With a display on the left, the window parks at the right edge instead.
    let parked = parked_frame(left_window, display, work, &[Rect::new(-1920.0, 0.0, 1920.0, 1080.0)]);
    assert_eq!(parked.x, 1920.0 - 1.0);
}

#[test]
fn contained_parked_windows_wait_off_every_display_when_no_edge_is_clear() {
    let display = Rect::new(1920.0, 0.0, 1920.0, 1080.0);
    let work = Rect::new(1920.0, 0.0, 1920.0, 1032.0);
    let window = Rect::new(1500.0, 8.0, 800.0, 1000.0);
    let left = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let right = Rect::new(3840.0, 0.0, 1920.0, 1080.0);
    // One free edge: the usual sliver spot.
    let free = contained_parked_frame(window, display, work, &[left]);
    assert_eq!(free, parked_frame(window, display, work, &[left]));
    // Neighbours on both sides and below: under every display, on none of them.
    let below = Rect::new(1920.0, 1080.0, 1920.0, 1080.0);
    assert!(parked_frame(window, display, work, &[left, right, below]).intersection_area(&below) > 0.0);
    let parked = contained_parked_frame(window, display, work, &[left, right, below]);
    assert!(parked.y >= 2160.0);
    for other in [left, right, below, display] {
        assert_eq!(parked.intersection_area(&other), 0.0);
    }
}

#[test]
fn partly_scrolled_columns_are_trimmed_only_at_an_edge_shared_with_another_display() {
    let display = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let right = Rect::new(1920.0, 0.0, 1920.0, 1080.0);
    let overhanging = Rect::new(1500.0, 8.0, 1000.0, 1000.0);
    assert_eq!(clip_to_display(overhanging, display, &[right]), Rect::new(1500.0, 8.0, 420.0, 1000.0));
    // Over empty desktop the column keeps its size and just runs off screen.
    let off_left = Rect::new(-400.0, 8.0, 1000.0, 1000.0);
    assert_eq!(clip_to_display(off_left, display, &[right]), off_left);
    assert_eq!(clip_to_display(overhanging, display, &[]), overhanging);
}

#[test]
fn other_windows_keep_the_minimum_and_split_the_rest_by_their_excess() {
    // stackShares: 0.6 / 0.3 / 0.1, setting the first to 0.2.
    let shares = stack_shares_setting(&[0.6, 0.3, 0.1], 0, 0.2, None);
    let spare = 1.0 - 0.2 - 0.1;
    assert!((shares[1] - (0.05 + spare * 0.25 / 0.30)).abs() < 1e-9);
    assert!((shares[2] - (0.05 + spare * 0.05 / 0.30)).abs() < 1e-9);
    assert!((shares.iter().sum::<f64>() - 1.0).abs() < 1e-9);
}

#[test]
fn dragging_a_stack_edge_moves_only_the_neighbour_across_it() {
    let shares = stack_shares_setting(&[0.4, 0.3, 0.3], 1, 0.5, Some(0));
    assert!((shares[0] - 0.2).abs() < 1e-9);
    assert!((shares[1] - 0.5).abs() < 1e-9);
    assert!((shares[2] - 0.3).abs() < 1e-9);
}

#[test]
fn preset_heights_step_through_what_the_stack_can_hold() {
    let space = gapless();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    join_focused_window(&mut ws, Direction::Left, &space).unwrap();
    let column = &mut ws.columns[0];
    // An even split of 0.5 matches the 0.50 preset, so the next one is 0.66.
    switch_preset_window_height(column, &[0.33, 0.5, 0.66]);
    assert!((stack_shares(column)[1] - 0.66).abs() < 1e-9);
    switch_preset_window_height(column, &[0.33, 0.5, 0.66]);
    assert!((stack_shares(column)[1] - 0.33).abs() < 1e-9);
}

#[test]
fn pixel_heights_count_the_windows_own_gaps() {
    let space = space();
    let mut ws = workspace_with(&[1, 2], 0.5, &space);
    join_focused_window(&mut ws, Direction::Left, &space).unwrap();
    let column = &mut ws.columns[0];
    // The lower window has an inner gap of 4 above and the outer gap of 8 below.
    set_window_height(column, WindowHeightChange::Pixels(388.0), 800.0, &space.settings);
    assert!((stack_shares(column)[1] - 0.5).abs() < 1e-9);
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
