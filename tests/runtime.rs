//! Monitors, workspaces, and window lifecycle through the runtime state.

use defi::classify::Classification;
use defi::commands::parse_command;
use defi::config::Config;
use defi::demo::Desktop;
use defi::geometry::Rect;
use defi::layout::WorkspaceKind;
use defi::state::{MonitorInfo, NewWindow, State};

fn monitor(id: &str, x: f64, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: id.into(),
        name: id.into(),
        frame: Rect::new(x, 0.0, 1920.0, 1080.0),
        work_area: Rect::new(x, 0.0, 1920.0, 1032.0),
        scale: 1.0,
        primary,
    }
}

fn window(id: u64, app: &str, x: f64) -> NewWindow {
    NewWindow {
        id,
        app_id: app.into(),
        title: app.into(),
        class: "AppWindow".into(),
        frame: Rect::new(x + 100.0, 100.0, 800.0, 600.0),
        classification: Classification::Tile,
        owner: None,
        focused: true,
        at_startup: false,
    }
}

fn run(state: &mut State, command: &str) {
    let effects = state.execute(&parse_command(command).unwrap());
    if let Some(focus) = effects.focus {
        state.window_focused(focus);
    }
}

#[test]
fn each_monitor_keeps_one_empty_trailing_workspace() {
    let mut desktop = Desktop::new(Config::default());
    assert_eq!(desktop.state.monitors[0].workspaces.len(), 1);
    desktop.open("a.exe", "A");
    let kinds: Vec<_> = desktop.state.monitors[0].workspaces.iter().map(|w| w.kind).collect();
    assert_eq!(kinds, vec![WorkspaceKind::Ordinary, WorkspaceKind::Trailing]);
    desktop.press("mod-u");
    assert_eq!(desktop.state.monitors[0].active_index(), 1);
    desktop.press("mod-i");
    // The emptied trailing workspace stays the only one at the bottom.
    assert_eq!(desktop.state.monitors[0].workspaces.len(), 2);
}

#[test]
fn an_emptied_ordinary_workspace_disappears_once_inactive() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    desktop.open("b.exe", "B");
    desktop.press("mod-cmd-u");
    assert_eq!(desktop.state.monitors[0].workspaces.len(), 3);
    desktop.press("mod-i");
    let effects = desktop.state.window_closed(a);
    assert!(effects.relayout);
    // Workspace 1 is empty but active, so it stays until focus leaves it.
    desktop.press("mod-u");
    assert_eq!(desktop.state.monitors[0].workspaces.len(), 2);
}

#[test]
fn windows_on_inactive_workspaces_are_parked() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    desktop.press("mod-u");
    let b = desktop.open("b.exe", "B");
    assert!(desktop.is_parked(a));
    assert!(!desktop.is_parked(b));
    // Focusing a parked window natively shows its workspace.
    desktop.state.window_focused(a);
    assert!(!desktop.is_parked(a));
    assert!(desktop.is_parked(b));
}

#[test]
fn rules_send_windows_to_named_workspaces_and_follow_focus() {
    let config = Config::parse(
        "[workspaces]\nnames = [\"dev\", \"web\"]\n[[rules]]\napp_id = \"msedge\"\nworkspace = \"web\"\nfollow_focus = true\n[[rules]]\napp_id = \"slack\"\nworkspace = \"web\"\n",
    )
    .unwrap();
    let mut state = State::new(config, vec![monitor("one", 0.0, true)]);
    assert_eq!(state.monitors[0].active, "dev");
    state.window_opened(window(1, "Code.exe", 0.0));
    state.window_opened(window(2, "slack.exe", 0.0));
    assert_eq!(state.monitors[0].active, "dev", "a rule without follow_focus stays in the background");
    state.window_opened(window(3, "msedge.exe", 0.0));
    assert_eq!(state.monitors[0].active, "web");
    assert_eq!(state.selected_window(), Some(3));
    run(&mut state, "workspace dev");
    assert_eq!(state.selected_window(), Some(1));
}

#[test]
fn closing_the_focused_window_focuses_the_next_selection() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let c = desktop.open("c.exe", "C");
    // Opening c promotes it into the 60% center: [a, c, b].
    assert_eq!(desktop.state.desktop_windows(0), vec![a, c, b]);
    desktop.press("mod-right");
    // Focusing b swaps it into the center: [a, b, c]; closing b focuses c.
    assert_eq!(desktop.state.desktop_windows(0), vec![a, b, c]);
    let effects = desktop.state.window_closed(b);
    assert_eq!(effects.focus, Some(c));
}

#[test]
fn open_focused_false_gives_focus_back() {
    let config = Config::parse("[[rules]]\ntitle = \"quiet\"\nopen_focused = false\n").unwrap();
    let mut state = State::new(config, vec![monitor("one", 0.0, true)]);
    state.window_opened(window(1, "a.exe", 0.0));
    let mut quiet = window(2, "b.exe", 0.0);
    quiet.title = "quiet window".into();
    let effects = state.window_opened(quiet);
    assert_eq!(effects.focus, Some(1));
    assert_eq!(state.selected_window(), Some(1));
}

#[test]
fn owned_dialogs_float_on_their_owners_workspace() {
    let mut state = State::new(Config::default(), vec![monitor("one", 0.0, true)]);
    state.window_opened(window(1, "a.exe", 0.0));
    let mut dialog = window(2, "a.exe", 0.0);
    dialog.owner = Some(1);
    dialog.classification = Classification::Float;
    state.window_opened(dialog);
    let ws = state.active_workspace(0);
    assert_eq!(ws.floating, vec![2]);
    assert_eq!(ws.columns.len(), 1);
    // A floating window keeps its own frame.
    let placement = state.plan().into_iter().find(|p| p.window == 2).unwrap();
    assert_eq!(placement.frame, Rect::new(100.0, 100.0, 800.0, 600.0));
}

#[test]
fn toggling_a_tiled_window_restores_its_original_frame() {
    let mut state = State::new(Config::default(), vec![monitor("one", 0.0, true)]);
    let mut app = window(42, "editor.exe", 0.0);
    app.frame = Rect::new(137.0, 91.0, 920.0, 680.0);
    state.window_opened(app);

    let effects = state.execute(&parse_command("toggle-floating").unwrap());
    assert!(effects.relayout);
    let placement = state.plan().into_iter().find(|p| p.window == 42).unwrap();
    assert_eq!(placement.frame, Rect::new(137.0, 91.0, 920.0, 680.0));
    assert_eq!(state.active_workspace(0).floating, vec![42]);
}

#[test]
fn toggling_a_maximized_window_uses_a_centered_seventy_percent_frame() {
    let mut state = State::new(Config::default(), vec![monitor("one", 0.0, true)]);
    let mut app = window(43, "editor.exe", 0.0);
    app.frame = Rect::new(0.0, 0.0, 1920.0, 1032.0);
    state.window_opened(app);

    state.execute(&parse_command("toggle-floating").unwrap());
    let placement = state.plan().into_iter().find(|p| p.window == 43).unwrap();
    let expected = Rect::new(288.0, 154.8, 1344.0, 722.4);
    assert!((placement.frame.x - expected.x).abs() < 1e-6);
    assert!((placement.frame.y - expected.y).abs() < 1e-6);
    assert!((placement.frame.width - expected.width).abs() < 1e-6);
    assert!((placement.frame.height - expected.height).abs() < 1e-6);
}

#[test]
fn toggle_float_app_changes_open_windows_and_returns_the_app_id_for_persistence() {
    let mut state = State::new(Config::default(), vec![monitor("one", 0.0, true)]);
    state.window_opened(window(44, "Raycast.exe", 0.0));
    assert_eq!(state.active_workspace(0).floating, vec![44]);

    let effects = state.execute(&parse_command("toggle-float-app").unwrap());
    assert_eq!(effects.toggle_float_app.as_deref(), Some("Raycast.exe"));
    assert!(state.active_workspace(0).floating.is_empty());
    assert_eq!(state.active_workspace(0).columns[0].windows, vec![44]);

    state.execute(&parse_command("toggle-float-app").unwrap());
    assert_eq!(state.active_workspace(0).floating, vec![44]);
}

#[test]
fn config_reload_re_evaluates_apps_and_preserves_session_override_until_rule_changes() {
    let mut state = State::new(Config::default(), vec![monitor("one", 0.0, true)]);
    state.window_opened(window(45, "Raycast.exe", 0.0));
    assert_eq!(state.active_workspace(0).floating, vec![45]);
    state.set_config(Config::parse("floating_apps = []\n").unwrap());
    assert!(state.active_workspace(0).floating.is_empty());
    assert_eq!(state.active_workspace(0).columns[0].windows, vec![45]);

    state.execute(&parse_command("toggle-floating").unwrap());
    assert_eq!(state.active_workspace(0).floating, vec![45]);
    state.set_config(Config::default());
    assert_eq!(state.active_workspace(0).floating, vec![45], "manual override survives ordinary reloads");

    let force_tiled = Config::parse(
        r#"[[rules]]
app_id = "Raycast.exe"
window = "force-tiled"
"#,
    )
    .unwrap();
    state.set_config(force_tiled);
    assert!(state.active_workspace(0).floating.is_empty());
    assert_eq!(state.active_workspace(0).columns[0].windows, vec![45]);
}

#[test]
fn monitors_are_reached_by_direction() {
    let mut state = State::new(Config::default(), vec![monitor("right", 1920.0, false), monitor("left", 0.0, true)]);
    assert_eq!(state.monitors[0].info.id, "left");
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 1920.0));
    assert_eq!(state.locate(2).unwrap().0, 1);
    run(&mut state, "focus-monitor left");
    assert_eq!(state.focused_monitor, 0);
    run(&mut state, "move-column-to-monitor right");
    assert_eq!(state.focused_monitor, 1);
    assert_eq!(state.active_workspace(1).columns.len(), 2);
    assert_eq!(state.selected_window(), Some(1));
}

#[test]
fn a_vanished_monitor_hands_its_workspaces_to_the_primary() {
    let mut state = State::new(Config::default(), vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 1920.0));
    state.set_monitors(vec![monitor("left", 0.0, true)]);
    assert_eq!(state.monitors.len(), 1);
    assert!(state.locate(1).is_some());
    assert!(state.monitors[0].workspaces.last().unwrap().is_empty());
}

#[test]
fn a_native_resize_keeps_the_new_width_in_pixels() {
    let mut desktop = Desktop::new(Config::parse("[layout]\nfill_single_window = false").unwrap());
    let a = desktop.open("a.exe", "A");
    let frame = desktop.frame_of(a).unwrap();
    desktop.state.window_resized(a, Rect::new(frame.x, frame.y, 700.0, frame.height));
    let width = desktop.state.active_workspace(0).columns[0].width;
    assert_eq!(width, defi::layout::ColumnWidth::Pixels(708.0));
    assert!((desktop.frame_of(a).unwrap().width - 700.0).abs() < 1e-9);
}

#[test]
fn the_self_test_passes() {
    let report = defi::selftest::run();
    for step in &report.steps {
        assert!(step.passed, "{}: {}", step.step, step.detail);
    }
}

#[test]
fn no_window_reaches_onto_a_neighbouring_monitor() {
    let monitors = vec![monitor("left", 0.0, true), monitor("middle", 1920.0, false), monitor("right", 3840.0, false)];
    let mut state = State::new(Config::default(), monitors);
    for id in 1..=4 {
        state.window_opened(window(id, "a.exe", 1920.0));
    }
    let middle = state.monitors[1].info.frame;
    let neighbours = [state.monitors[0].info.frame, state.monitors[2].info.frame];
    let placements = state.plan();
    assert!(placements.iter().any(|p| p.parked));
    for placement in &placements {
        for other in &neighbours {
            assert_eq!(placement.frame.intersection_area(other), 0.0, "{placement:?} reaches {other:?}");
        }
        if !placement.parked {
            assert!(placement.frame.x >= middle.x && placement.frame.right() <= middle.right());
        }
    }
}

#[test]
fn contain_to_monitor_can_be_turned_off() {
    let config = Config::parse("[layout]\ncontain_to_monitor = false\n").unwrap();
    assert!(!config.layout.contain_to_monitor);
    assert!(Config::default().layout.contain_to_monitor);
}

#[test]
fn dropping_a_window_on_another_monitor_moves_it_there_and_focuses_it() {
    let mut state = State::new(Config::default(), vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 0.0));
    state.window_opened(window(3, "c.exe", 1920.0));
    assert_eq!(state.locate(1).unwrap().0, 0);
    let dropped = Rect::new(2200.0, 200.0, 800.0, 600.0);
    let effects = state.window_dropped(1, dropped, 2500.0, 210.0).expect("moved to the right monitor");
    assert_eq!(effects.focus, Some(1));
    assert_eq!(state.locate(1).unwrap().0, 1);
    assert_eq!(state.focused_monitor, 1);
    assert_eq!(state.selected_window(), Some(1));
    assert_eq!(state.active_workspace(1).columns.len(), 2);
    assert_eq!(state.active_workspace(0).columns.len(), 1);
    // Its tile is on the right monitor.
    let placement = state.plan().into_iter().find(|p| p.window == 1).unwrap();
    assert!(placement.frame.x >= 1920.0);
}

#[test]
fn dropping_a_window_on_its_own_monitor_leaves_it_to_snap_back() {
    let mut state = State::new(Config::default(), vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 0.0));
    assert!(state.window_dropped(1, Rect::new(300.0, 200.0, 800.0, 600.0), 600.0, 210.0).is_none());
    assert_eq!(state.locate(1).unwrap().0, 0);
}

#[test]
fn a_dragged_window_leaves_its_stack_alone_behind() {
    let mut state = State::new(Config::default(), vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 0.0));
    run(&mut state, "consume-or-expel-window left");
    assert_eq!(state.active_workspace(0).columns.len(), 1);
    state.window_dropped(2, Rect::new(2200.0, 200.0, 800.0, 600.0), 2500.0, 210.0).unwrap();
    assert_eq!(state.active_workspace(0).columns[0].windows, vec![1]);
    assert_eq!(state.active_workspace(1).columns[0].windows, vec![2]);
}

#[test]
fn a_monitor_back_from_sleep_gets_its_windows_and_workspace_back() {
    let both = vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)];
    let mut state = State::new(Config::default(), both.clone());
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 1920.0));
    state.window_opened(window(3, "c.exe", 1920.0));
    run(&mut state, "focus-monitor left");
    // The right monitor drops out while the PC sleeps: its windows go to the left one.
    state.set_monitors(vec![monitor("left", 0.0, true)]);
    assert_eq!(state.locate(2).unwrap().0, 0);
    // It comes back on wake: windows 2 and 3 return to it, window 1 stays left.
    state.set_monitors(both);
    assert_eq!(state.locate(1).unwrap().0, 0);
    assert_eq!(state.locate(2).unwrap().0, 1);
    assert_eq!(state.locate(3).unwrap().0, 1);
    assert_eq!(state.active_workspace(1).columns.len(), 2);
    assert_eq!(state.active_workspace(0).columns.len(), 1);
    assert_eq!(state.monitors[0].info.id, "left");
    assert!(state.departed.is_empty());
    for placement in state.plan().into_iter().filter(|p| p.window != 1 && !p.parked) {
        assert!(placement.frame.x >= 1920.0);
    }
}

#[test]
fn a_renumbered_monitor_is_recognised_by_its_position() {
    let mut state = State::new(Config::default(), vec![monitor("DISPLAY1", 0.0, true), monitor("DISPLAY2", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 1920.0));
    state.set_monitors(vec![monitor("DISPLAY1", 0.0, true)]);
    state.set_monitors(vec![monitor("DISPLAY1", 0.0, true), monitor("DISPLAY3", 1920.0, false)]);
    assert_eq!(state.locate(1).unwrap().0, 1);
}

#[test]
fn focus_stays_on_the_same_monitor_when_one_returns_to_its_left() {
    let both = vec![monitor("left", 0.0, false), monitor("right", 1920.0, true)];
    let mut state = State::new(Config::default(), both.clone());
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 1920.0));
    state.set_monitors(vec![monitor("right", 1920.0, true)]);
    state.window_focused(2);
    state.set_monitors(both);
    assert_eq!(state.monitors[state.focused_monitor].info.id, "right");
    assert_eq!(state.locate(1).unwrap().0, 0);
}

// MARK: A lone window fills the screen

#[test]
fn a_lone_window_fills_the_screen_until_a_second_one_opens() {
    let mut desktop = Desktop::new(Config::default());
    let viewport = desktop.state.space(0).viewport;
    let a = desktop.open("a.exe", "A");
    let full = desktop.frame_of(a).unwrap();
    assert!((full.x - viewport.x - 8.0).abs() < 1e-6);
    assert!((full.width - (viewport.width - 16.0)).abs() < 1e-6);

    let b = desktop.open("b.exe", "B");
    let (left, right) = (desktop.frame_of(a).unwrap(), desktop.frame_of(b).unwrap());
    assert!((left.x - full.x).abs() < 1e-6, "{left:?}");
    assert!((right.x + right.width - (full.x + full.width)).abs() < 1e-6, "{right:?}");
    assert!((left.width - right.width).abs() < 1e-6);
    assert!((right.x - (left.x + left.width) - 8.0).abs() < 1e-6, "an inner gap between them");

    let effects = desktop.state.window_closed(b);
    desktop.apply(&effects);
    let again = desktop.frame_of(a).unwrap();
    assert!((again.width - full.width).abs() < 1e-6 && (again.x - full.x).abs() < 1e-6);

    let b = desktop.open("b.exe", "B");
    assert!((desktop.frame_of(a).unwrap().width - left.width).abs() < 1e-6);
    assert!((desktop.frame_of(b).unwrap().x - right.x).abs() < 1e-6, "reopening splits the same way");
}

#[test]
fn a_second_window_takes_the_space_a_resized_window_leaves() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    desktop.press("mod-left");
    let frame = desktop.frame_of(a).unwrap();
    desktop.state.window_resized(a, Rect::new(frame.x, frame.y, 500.0, frame.height));
    desktop.apply(&Default::default());
    assert_eq!(desktop.state.active_workspace(0).columns[0].width, defi::layout::ColumnWidth::Pixels(508.0));
    let (left, right) = (desktop.frame_of(a).unwrap(), desktop.frame_of(b).unwrap());
    assert!((left.width - 500.0).abs() < 1e-6, "{left:?}");
    assert!((right.x - (left.x + left.width) - 8.0).abs() < 1e-6, "{right:?}");
    assert!((right.x + right.width - (1600.0 - 8.0)).abs() < 1e-6, "{right:?}");

    let effects = desktop.state.window_closed(b);
    desktop.apply(&effects);
    assert!((desktop.frame_of(a).unwrap().width - (1600.0 - 16.0)).abs() < 1e-6);
    let c = desktop.open("c.exe", "C");
    assert!((desktop.frame_of(a).unwrap().width - 500.0).abs() < 1e-6, "the manual width survives");
    assert!((desktop.frame_of(c).unwrap().x - right.x).abs() < 1e-6);
}

#[test]
fn width_commands_start_from_the_split_width_and_keep_their_result() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let strip = desktop.state.space(0).strip().width;
    desktop.press("mod-r");
    assert_eq!(desktop.state.active_workspace(0).columns[1].width, defi::layout::ColumnWidth::Fraction(0.66));
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.66 - 8.0)).abs() < 1e-6);
    assert!((desktop.frame_of(a).unwrap().width - (strip * 0.34 - 8.0)).abs() < 1e-6, "the other column gives way");
}

#[test]
fn three_automatic_windows_fill_20_60_20() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let c = desktop.open("c.exe", "C");
    let strip = desktop.state.space(0).strip().width;
    // The newly opened/focused window c takes the 60% center slot: [a, c, b].
    assert!((desktop.frame_of(a).unwrap().width - (strip * 0.20 - 8.0)).abs() < 1e-6);
    assert!((desktop.frame_of(c).unwrap().width - (strip * 0.60 - 8.0)).abs() < 1e-6);
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.20 - 8.0)).abs() < 1e-6);
}

#[test]
fn four_windows_scroll_at_their_own_widths() {
    let mut desktop = Desktop::new(Config::default());
    desktop.open("a.exe", "A");
    desktop.open("b.exe", "B");
    desktop.open("c.exe", "C");
    let d = desktop.open("d.exe", "D");
    let strip = desktop.state.space(0).strip().width;
    // Opening c promotes it to center before d inserts after it ([a, c, d, b]), so d scrolls past 1.0 strip.
    assert!((desktop.frame_of(d).unwrap().width - (strip * 0.8 - 8.0)).abs() < 1e-6);
    assert!(desktop.state.active_workspace(0).scroll_offset > 1.0);
}

#[test]
fn a_maximized_column_leaves_the_second_window_its_default_width() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    desktop.press("mod-f");
    let b = desktop.open("b.exe", "B");
    let strip = desktop.state.space(0).strip().width;
    assert!((desktop.frame_of(a).unwrap().width - (strip - 8.0)).abs() < 1e-6);
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.8 - 8.0)).abs() < 1e-6);
}

#[test]
fn a_lone_window_keeps_its_width_when_fill_is_off() {
    let mut desktop = Desktop::new(Config::parse("[layout]\nfill_single_window = false").unwrap());
    let a = desktop.open("a.exe", "A");
    let strip = desktop.state.space(0).strip().width;
    assert!((desktop.frame_of(a).unwrap().width - (strip * 0.8 - 8.0)).abs() < 1e-6);
}

#[test]
fn a_lone_stacked_column_keeps_its_width() {
    let mut desktop = Desktop::new(Config::default());
    let _a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    desktop.press("mod-leftbracket");
    assert_eq!(desktop.state.active_workspace(0).columns.len(), 1);
    let strip = desktop.state.space(0).strip().width;
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.8 - 8.0)).abs() < 1e-6);
}

// MARK: Cycling through windows

fn focused(desktop: &Desktop) -> Option<u64> {
    desktop.state.selected_window()
}

#[test]
fn cycling_visits_every_window_and_wraps_around() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let c = desktop.open("c.exe", "C");
    let d = desktop.open("d.exe", "D");
    // Order after opening 3rd (promoted to center) then 4th (inserted right of center): [a, c, d, b].
    assert_eq!(focused(&desktop), Some(d));
    let viewport = desktop.state.space(0).viewport;
    for expected in [b, a, c, d, b] {
        desktop.press("mod-tab");
        assert_eq!(focused(&desktop), Some(expected));
        // The chosen window is scrolled fully into view.
        let frame = desktop.frame_of(expected).unwrap();
        assert!(frame.x >= viewport.x - 1e-6 && frame.x + frame.width <= viewport.x + viewport.width + 1e-6);
    }
    for expected in [d, c, a, b] {
        desktop.press("mod-shift-tab");
        assert_eq!(focused(&desktop), Some(expected));
    }
    desktop.press("mod-n");
    assert_eq!(focused(&desktop), Some(a));
    desktop.press("mod-shift-n");
    assert_eq!(focused(&desktop), Some(b));
}

#[test]
fn cycling_includes_stacked_and_floating_windows() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    desktop.press("mod-leftbracket");
    let f = desktop.open_as("f.exe", "F", Classification::Float);
    assert_eq!(desktop.state.desktop_windows(0), vec![a, b, f]);
    assert_eq!(focused(&desktop), Some(f));
    desktop.press("mod-tab");
    assert_eq!(focused(&desktop), Some(a));
    desktop.press("mod-tab");
    assert_eq!(focused(&desktop), Some(b));
    desktop.press("mod-tab");
    assert_eq!(focused(&desktop), Some(f));
}

#[test]
fn the_wheel_cycles_the_monitor_under_the_pointer() {
    let mut state = State::new(Config::default(), vec![monitor("left", 0.0, true), monitor("right", 1920.0, false)]);
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 0.0));
    state.window_opened(window(3, "c.exe", 1920.0));
    state.window_opened(window(4, "d.exe", 1920.0));
    run(&mut state, "focus-monitor left");
    assert_eq!(state.focused_monitor, 0);
    let effects = state.cycle_windows_at(2500.0, 500.0, defi::layout::Direction::Next);
    assert_eq!(state.focused_monitor, 1);
    assert_eq!(effects.focus, Some(3));
    assert!(!effects.warp_pointer);
}

#[test]
fn choosing_a_window_from_the_list_brings_its_desktop_forward() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    desktop.press("mod-u");
    let b = desktop.open("b.exe", "B");
    assert_eq!(desktop.state.monitors[0].active_index(), 1);
    let effects = desktop.state.choose_window(a);
    assert_eq!(effects.focus, Some(a));
    assert_eq!(desktop.state.monitors[0].active_index(), 0);
    assert!(desktop.state.locate(b).is_some());
}

#[test]
fn display_setup_switches_saved_layouts_on_connect_disconnect_and_activate() {
    let config = Config::parse(
        r#"
[[saved_layouts]]
name = "Laptop Daily"
setup = "DISPLAY1"
active = true

[saved_layouts.displays.DISPLAY1]
fill_percent = 90
two_window_split = 0.50

[[saved_layouts]]
name = "Laptop Focus"
setup = "DISPLAY1"
active = false

[saved_layouts.displays.DISPLAY1]
fill_percent = 65
two_window_split = 0.60

[[saved_layouts]]
name = "Docked Daily"
setup = "DISPLAY1+DISPLAY2"
active = true

[saved_layouts.displays.DISPLAY1]
fill_percent = 80
two_window_split = 0.40

[saved_layouts.displays.DISPLAY2]
fill_percent = 70
two_window_split = 0.55
three_window_center = 0.50
"#,
    )
    .unwrap();

    let d1 = monitor(r"\\.\DISPLAY1", 0.0, true);
    let d2 = monitor(r"\\.\DISPLAY2", 1920.0, false);
    let mut state = State::new(config, vec![d1.clone()]);
    assert_eq!(state.display_setup_key(), "DISPLAY1");
    assert_eq!(state.space(0).settings.display_fill_percent, 90.0);
    assert_eq!(state.space(0).settings.two_window_split, 0.50);

    // Unknown layout name or one belonging to another setup returns false and leaves state intact.
    assert!(!state.activate_saved_layout("Docked Daily"));
    assert_eq!(state.space(0).settings.display_fill_percent, 90.0);

    // Switch active layout on laptop setup.
    assert!(state.activate_saved_layout("laptop focus"));
    assert_eq!(state.space(0).settings.display_fill_percent, 65.0);
    assert_eq!(state.space(0).settings.two_window_split, 0.60);

    // Connecting external monitor switches to the docked setup's active Saved Layout.
    state.set_monitors(vec![d1.clone(), d2.clone()]);
    assert_eq!(state.display_setup_key(), "DISPLAY1+DISPLAY2");
    assert_eq!(state.space(0).settings.display_fill_percent, 80.0);
    assert_eq!(state.space(0).settings.two_window_split, 0.40);
    assert_eq!(state.space(1).settings.display_fill_percent, 70.0);
    assert_eq!(state.space(1).settings.three_window_center, 0.50);

    // Verify rendered frames on monitor 1 reflect the docked Display Fill and split.
    state.window_opened(window(1, "a.exe", 0.0));
    state.window_opened(window(2, "b.exe", 0.0));
    let full = 1920.0 - 8.0; // gaps = 8 -> outer 8 - inner 4 = 4 on each side
    let strip = full * 0.80;
    let first = state.plan().into_iter().find(|p| p.window == 1).unwrap().frame;
    assert!((first.width - (strip * 0.40 - 8.0)).abs() < 1e-6, "{first:?}");

    // Disconnecting the external monitor switches back to the laptop setup's last active layout
    // ("Laptop Focus") without overwriting docked settings.
    state.set_monitors(vec![d1.clone()]);
    assert_eq!(state.display_setup_key(), "DISPLAY1");
    assert_eq!(state.space(0).settings.display_fill_percent, 65.0);
    assert_eq!(state.space(0).settings.two_window_split, 0.60);

    // Reconnecting restores the docked setup again.
    state.set_monitors(vec![d1, d2]);
    assert_eq!(state.display_setup_key(), "DISPLAY1+DISPLAY2");
    assert_eq!(state.space(0).settings.display_fill_percent, 80.0);
    assert_eq!(state.space(1).settings.display_fill_percent, 70.0);
}

#[test]
fn minimizing_retains_window_skips_plan_and_activate_from_rail_restores_it() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let f = desktop.open_as("f.exe", "F", Classification::Float);
    let ws0 = desktop.state.monitors[0].workspaces[0].id.clone();

    // Minimize focused floating window: focus moves to a visible window on the workspace.
    let effects = desktop.state.window_minimized(f);
    assert!(effects.relayout);
    assert_eq!(effects.focus, Some(b));
    let mf = desktop.state.windows.get(&f).expect("minimized window stays in state");
    assert!(mf.minimized);
    assert_eq!(mf.minimized_workspace.as_deref(), Some(ws0.as_str()));
    assert!(!desktop.state.plan().iter().any(|p| p.window == f));
    assert!(!desktop.state.desktop_windows(0).contains(&f));

    // Minimize focused tiled window b: focus advances to a.
    let effects = desktop.state.window_minimized(b);
    assert!(effects.relayout);
    assert_eq!(effects.focus, Some(a));
    assert_eq!(desktop.state.focused_window, Some(a));
    assert!(!desktop.state.plan().iter().any(|p| p.window == b));
    assert_eq!(desktop.state.desktop_windows(0), vec![a]);

    // Minimize last visible window a: focused_window clears and no minimized window receives focus.
    let effects = desktop.state.window_minimized(a);
    assert!(effects.relayout);
    assert_eq!(effects.focus, None);
    assert_eq!(desktop.state.focused_window, None);
    assert!(desktop.state.plan().is_empty());
    assert!(desktop.state.desktop_windows(0).is_empty());

    // Switch to workspace 2 and open c, then click minimized b from the rail.
    desktop.press("mod-u");
    let c = desktop.open("c.exe", "C");
    assert_eq!(desktop.state.monitors[0].active_index(), 1);
    let effects = desktop.state.activate_from_rail(b);
    assert!(effects.relayout);
    assert_eq!(effects.restore, Some(b));
    assert_eq!(effects.focus, Some(b));
    assert_eq!(desktop.state.monitors[0].active_index(), 0);
    let mb = desktop.state.windows.get(&b).unwrap();
    assert!(!mb.minimized);
    assert_eq!(mb.minimized_workspace, None);
    assert!(desktop.state.plan().iter().any(|p| p.window == b));

    // Clicking non-minimized c switches back without emitting restore.
    let effects = desktop.state.activate_from_rail(c);
    assert_eq!(effects.restore, None);
    assert_eq!(effects.focus, Some(c));
    assert_eq!(desktop.state.monitors[0].active_index(), 1);

    // Restoring directly clears minimized state and re-emits focus.
    let effects = desktop.state.window_restored(f);
    assert!(effects.relayout);
    assert_eq!(effects.focus, Some(f));
    assert!(!desktop.state.windows.get(&f).unwrap().minimized);
    assert!(desktop.state.plan().iter().any(|p| p.window == f));
}

#[test]
fn window_rail_reserves_zero_pixels_and_scales_on_both_edges() {
    let left_cfg = Config::parse("[rail]\nenabled = true\nedge = \"left\"\n").unwrap();
    let off_cfg = Config::parse("[rail]\nenabled = false\nedge = \"left\"\n").unwrap();
    let right_scaled_cfg = Config::parse("[rail]\nenabled = true\nedge = \"right\"\n").unwrap();

    let mut d_on = Desktop::new(left_cfg);
    let mut d_off = Desktop::new(off_cfg);
    for d in [&mut d_on, &mut d_off] {
        d.open("Code.exe", "Code");
        d.open("WindowsTerminal.exe", "Term");
    }
    assert_eq!(d_on.state.space(0).viewport, d_off.state.space(0).viewport);
    assert_eq!(d_on.state.plan(), d_off.state.plan());
    assert!(defi::rail::build_rail(&d_off.state, 0, false).is_none());
    assert!(defi::rail::build_rail(&d_on.state, 99, false).is_none());

    let notch = defi::rail::build_rail(&d_on.state, 0, false).unwrap();
    assert_eq!(notch.edge, defi::rail::RailEdge::Left);
    assert!(!notch.expanded);
    assert!(notch.items.is_empty());
    assert_eq!(notch.minimized_separator_y, None);
    assert_eq!(notch.frame, Rect::new(0.0, (852.0 - 96.0) / 2.0, 6.0, 96.0));
    assert!(defi::rail::contains_point(&notch, 1.0, notch.frame.center_y()));
    assert!(!defi::rail::contains_point(&notch, 10.0, notch.frame.center_y()));
    assert_eq!(defi::rail::hit_test(&notch, 1.0, notch.frame.center_y()), None);

    let scaled_monitor = MonitorInfo {
        id: "scaled".into(),
        name: "scaled".into(),
        frame: Rect::new(1920.0, 0.0, 2400.0, 1500.0),
        work_area: Rect::new(1920.0, 0.0, 2400.0, 1440.0),
        scale: 1.5,
        primary: true,
    };
    let mut state = State::new(right_scaled_cfg, vec![scaled_monitor]);
    state.window_opened(window(1, "Code.exe", 1920.0));
    state.window_opened(window(2, "msedge.exe", 1920.0));
    state.window_minimized(2);

    let right_notch = defi::rail::build_rail(&state, 0, false).unwrap();
    assert_eq!(right_notch.edge, defi::rail::RailEdge::Right);
    assert_eq!(right_notch.frame, Rect::new(1920.0 + 2400.0 - 9.0, (1440.0 - 144.0) / 2.0, 9.0, 144.0));

    let expanded = defi::rail::build_rail(&state, 0, true).unwrap();
    let expected_h = 2.0 * 48.0 + 15.0;
    assert_eq!(expanded.frame, Rect::new(1920.0 + 2400.0 - 270.0, (1440.0 - expected_h) / 2.0, 270.0, expected_h));
    assert_eq!(expanded.minimized_separator_y, Some(expanded.frame.y + 48.0 + 7.5));
}

#[test]
fn window_rail_orders_active_and_minimized_items_and_hit_tests() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("WindowsTerminal.exe", "Term");
    let b = desktop.open("Code.exe", "Code");
    let c = desktop.open("msedge.exe", "Edge");
    let d = desktop.open("Obsidian.exe", "Notes");
    let f = desktop.open_as("Calculator.exe", "Calc", Classification::Float);
    let m_active = desktop.open("notepad.exe", "MinActive");
    desktop.press("mod-u");
    let m_other = desktop.open("slack.exe", "MinOther");
    desktop.press("mod-i");
    desktop.state.window_minimized(m_active);
    desktop.state.window_minimized(m_other);
    desktop.state.window_focused(a);

    let view = defi::rail::build_rail(&desktop.state, 0, true).unwrap();
    assert!(view.expanded);
    let kinds: Vec<(u64, defi::rail::RailItemKind)> = view.items.iter().map(|i| (i.window, i.kind)).collect();
    // Opening c swapped it into center before d opened right of c -> [a, c, d, b].
    assert_eq!(
        kinds,
        vec![
            (a, defi::rail::RailItemKind::Focused),
            (c, defi::rail::RailItemKind::Visible),
            (d, defi::rail::RailItemKind::Parked),
            (b, defi::rail::RailItemKind::Parked),
            (f, defi::rail::RailItemKind::Floating),
            (m_active, defi::rail::RailItemKind::Minimized),
            (m_other, defi::rail::RailItemKind::Minimized),
        ]
    );
    assert!(view.minimized_separator_y.is_some());
    assert!(view.items.iter().all(|i| !i.badge.is_empty() && !i.label.is_empty()));

    let active_item = view.items.iter().find(|i| i.window == b).unwrap();
    let min_item = view.items.iter().find(|i| i.window == m_other).unwrap();
    assert_eq!(defi::rail::hit_test(&view, active_item.rect.center_x(), active_item.rect.center_y()), Some(b));
    assert_eq!(defi::rail::hit_test(&view, min_item.rect.center_x(), min_item.rect.center_y()), Some(m_other));
    assert_eq!(defi::rail::hit_test(&view, 500.0, 500.0), None);
    let sep_y = view.minimized_separator_y.unwrap();
    assert_eq!(defi::rail::hit_test(&view, view.frame.center_x(), sep_y), None);

    // Click minimized item from rail -> restore + focus effects.
    let clicked = defi::rail::hit_test(&view, min_item.rect.center_x(), min_item.rect.center_y()).unwrap();
    let effects = desktop.state.activate_from_rail(clicked);
    assert_eq!(effects.restore, Some(m_other));
    assert_eq!(effects.focus, Some(m_other));
}

#[test]
fn preview_renders_window_rail_notch_on_configured_edge() {
    let left = defi::demo::screenshot_scene(Config::parse("[rail]\nenabled = true\nedge = \"left\"\n").unwrap());
    let right = defi::demo::screenshot_scene(Config::parse("[rail]\nenabled = true\nedge = \"right\"\n").unwrap());
    let off = defi::demo::screenshot_scene(Config::parse("[rail]\nenabled = false\nedge = \"left\"\n").unwrap());

    let c_left = left.render();
    let c_right = right.render();
    let c_off = off.render();
    let left_notch = defi::rail::build_rail(&left.state, 0, false).unwrap().frame;
    let right_notch = defi::rail::build_rail(&right.state, 0, false).unwrap().frame;

    let diff = |a: &defi::preview::Canvas, b: &defi::preview::Canvas, r: Rect| -> usize {
        let (x0, y0, x1, y1) = (r.x as usize, r.y as usize, r.right() as usize, r.bottom() as usize);
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = (y * a.width + x) * 4;
                a.pixels[i..i + 4] != b.pixels[i..i + 4]
            })
            .count()
    };
    assert!(diff(&c_left, &c_off, left_notch) > 0, "left notch pixels must change when enabled");
    assert_eq!(diff(&c_left, &c_off, right_notch), 0, "right edge stays untouched for left rail");
    assert!(diff(&c_right, &c_off, right_notch) > 0, "right notch pixels must change when enabled on right");
    assert_eq!(diff(&c_right, &c_off, left_notch), 0, "left edge stays untouched for right rail");
}

#[test]
fn minimizing_one_of_two_tiled_windows_expands_remaining_and_updates_status() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let viewport = desktop.state.space(0).viewport;
    assert!(desktop.state.status_line().ends_with("column 2/2"));

    let effects = desktop.state.window_minimized(b);
    assert!(effects.relayout);
    assert_eq!(effects.focus, Some(a));
    assert!(desktop.state.status_line().ends_with("column 1/1"));
    let frame = desktop.frame_of(a).unwrap();
    assert!((frame.width - (viewport.width - 16.0)).abs() < 1e-6, "{frame:?}");
}

#[test]
fn closing_last_visible_window_does_not_focus_or_restore_minimized_window() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    desktop.state.window_minimized(a);
    assert!(desktop.state.windows.get(&a).unwrap().minimized);

    let effects = desktop.state.window_closed(b);
    assert_eq!(effects.focus, None);
    assert!(desktop.state.windows.get(&a).unwrap().minimized);
    assert!(desktop.state.active_workspace(0).is_empty());
}

#[test]
fn minimizing_all_windows_switching_workspace_and_clicking_rail_restores_slot() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let ws1_id = desktop.state.monitors[0].workspaces[0].id.clone();

    desktop.state.window_minimized(a);
    desktop.state.window_minimized(b);
    desktop.press("mod-u");
    assert_eq!(desktop.state.monitors[0].active_index(), 1);
    assert_eq!(desktop.state.monitors[0].workspaces[0].id, ws1_id, "workspace with minimized windows stays alive");

    // Click minimized b in rail -> switches back to ws1 and restores b at its slot.
    let effects = desktop.state.activate_from_rail(b);
    assert_eq!(effects.restore, Some(b));
    assert_eq!(effects.focus, Some(b));
    assert_eq!(desktop.state.monitors[0].active, ws1_id);
    assert_eq!(desktop.state.monitors[0].workspaces[0].columns[0].windows, vec![b]);

    // Restoring a inserts it back at column index 0 (before b).
    let effects = desktop.state.window_restored(a);
    assert_eq!(effects.focus, Some(a));
    assert_eq!(
        desktop.state.monitors[0].workspaces[0].columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(),
        vec![a, b]
    );
}

#[test]
fn closing_minimized_window_removes_it_and_allows_workspace_pruning() {
    let mut desktop = Desktop::new(Config::default());
    let a = desktop.open("a.exe", "A");
    let ws1_id = desktop.state.monitors[0].workspaces[0].id.clone();
    desktop.state.window_minimized(a);
    desktop.press("mod-u");
    desktop.open("b.exe", "B");
    assert!(desktop.state.find_workspace(&ws1_id).is_some());

    desktop.state.window_closed(a);
    assert!(!desktop.state.windows.contains_key(&a));
    assert!(desktop.state.find_workspace(&ws1_id).is_none());
}

#[test]
fn focus_to_largest_swaps_on_every_focus_path_and_preserves_move_column() {
    let mut desktop = Desktop::new(Config::default());
    let strip = desktop.state.space(0).strip().width;
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let c = desktop.open("c.exe", "C");
    // New 3rd window swaps into center.
    assert_eq!(desktop.state.desktop_windows(0), vec![a, c, b]);
    assert!((desktop.frame_of(c).unwrap().width - (strip * 0.60 - 8.0)).abs() < 1e-6);

    // window_focused (click) promotes left window into center.
    desktop.state.window_focused(a);
    assert_eq!(desktop.state.desktop_windows(0), vec![c, a, b]);
    assert!((desktop.frame_of(a).unwrap().width - (strip * 0.60 - 8.0)).abs() < 1e-6);

    // Keyboard focus (mod-right) promotes right window into center.
    desktop.press("mod-right");
    assert_eq!(desktop.state.desktop_windows(0), vec![c, b, a]);
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.60 - 8.0)).abs() < 1e-6);

    // choose_window promotes chosen window into center.
    desktop.state.choose_window(c);
    assert_eq!(desktop.state.desktop_windows(0), vec![b, c, a]);

    // activate_from_rail promotes window (and restored minimized window).
    desktop.state.activate_from_rail(a);
    assert_eq!(desktop.state.desktop_windows(0), vec![b, a, c]);
    desktop.state.window_minimized(c);
    let effects = desktop.state.activate_from_rail(c);
    assert_eq!(effects.restore, Some(c));
    assert_eq!(desktop.state.desktop_windows(0), vec![b, c, a]);

    // MoveColumn does NOT get undone by swap-on-focus.
    desktop.press("mod-cmd-left");
    assert_eq!(desktop.state.desktop_windows(0), vec![c, b, a]);
    assert_eq!(desktop.state.selected_window(), Some(c));

    // Disabling focus_to_largest keeps static positions; reloading true promotes immediately.
    let off = Config::parse("[layout]\nfocus_to_largest = false\n").unwrap();
    desktop.state.set_config(off);
    desktop.state.window_focused(a);
    assert_eq!(desktop.state.desktop_windows(0), vec![c, b, a]);
    desktop.state.set_config(Config::default());
    assert_eq!(desktop.state.desktop_windows(0), vec![c, a, b]);
}

#[test]
fn asymmetric_two_window_split_swaps_and_mouse_follows_focus_warps() {
    let cfg = Config::parse(
        "[layout]\ntwo_window_split = 0.70\n[input]\nmouse_follows_focus = true\n",
    )
    .unwrap();
    let mut desktop = Desktop::new(cfg);
    let strip = desktop.state.space(0).strip().width;
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    // Newly opened focused window b takes the 70% slot on the left.
    assert_eq!(desktop.state.desktop_windows(0), vec![b, a]);
    assert!((desktop.frame_of(b).unwrap().width - (strip * 0.70 - 8.0)).abs() < 1e-6);

    let effects = desktop.state.window_focused(a);
    assert!(effects.warp_pointer, "swapping focused window should warp pointer when mouse_follows_focus is on");
    assert_eq!(desktop.state.desktop_windows(0), vec![a, b]);
    assert!((desktop.frame_of(a).unwrap().width - (strip * 0.70 - 8.0)).abs() < 1e-6);
}

#[test]
fn mod_tab_cycles_all_three_tiled_and_floating_without_ping_ponging() {
    let mut desktop = Desktop::new(Config::default());
    let strip = desktop.state.space(0).strip().width;
    let a = desktop.open("a.exe", "A");
    let b = desktop.open("b.exe", "B");
    let c = desktop.open("c.exe", "C");
    let f = desktop.open_as("f.exe", "F", Classification::Float);
    // Starting order: [a, c, b, f], focused on f.
    assert_eq!(desktop.state.desktop_windows(0), vec![a, c, b, f]);

    let mut seen = Vec::new();
    for _ in 0..4 {
        desktop.press("mod-tab");
        let sel = desktop.state.selected_window().unwrap();
        seen.push(sel);
        if sel != f {
            assert!((desktop.frame_of(sel).unwrap().width - (strip * 0.60 - 8.0)).abs() < 1e-6);
        }
    }
    assert_eq!(seen, vec![a, c, b, f]);

    let mut back = Vec::new();
    for _ in 0..4 {
        desktop.press("mod-shift-tab");
        back.push(desktop.state.selected_window().unwrap());
    }
    assert_eq!(back, vec![b, c, a, f]);
}
