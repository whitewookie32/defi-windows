//! Config parsing, key bindings, commands, and window classification.

use defi::classify::*;
use defi::commands::{parse_command, Command, WorkspaceTarget};
use defi::config::Config;
use defi::keys::{default_keys, hotkey_parts, normalized_accelerator, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use defi::layout::{CenterFocusedColumn, ColumnWidth, ColumnWidthChange, Direction, WindowHeightChange};

fn command_for(config: &Config, accelerator: &str) -> Option<String> {
    let chord = normalized_accelerator(accelerator, &config.mod_value)?;
    config.binding_for_chord(&chord).map(|b| b.command_text.clone())
}

#[test]
fn defaults_match_the_original() {
    let config = Config::default();
    assert_eq!(config.mod_value, "ctrl+alt");
    let settings = config.layout_settings();
    assert_eq!(settings.default_column_width, 0.80);
    assert_eq!(settings.preset_column_widths, vec![0.33, 0.50, 0.66, 0.80]);
    assert_eq!(settings.inner_horizontal_gap, 4.0);
    assert_eq!(settings.outer_left_gap, 8.0);
    assert_eq!(settings.center_focused_column, CenterFocusedColumn::Never);
    assert_eq!(config.animation.stiffness, 800.0);
    assert_eq!(config.animation.damping_ratio, 0.9);
    assert_eq!(
        config.floating_apps,
        vec!["Raycast.exe".to_string(), "Skry.exe".to_string(), "Scry.exe".to_string(), "Taskmgr.exe".to_string()]
    );
}

#[test]
fn configured_floating_apps_are_case_insensitive_and_force_tiled_rules_win() {
    let defaults = Config::default();
    assert!(defaults.is_floating_app("Raycast.exe"));
    assert!(defaults.is_floating_app("C:\\Tools\\TASKMGR.EXE"));
    assert!(!defaults.is_floating_app("notaskmgr.exe"));
    assert!(defaults.decision("Raycast.exe", "", "").floating);

    let config = Config::parse(
        r#"[[rules]]
app_id = "Raycast.exe"
window = "force-tiled"
"#,
    )
    .unwrap();
    let decision = config.decision("Raycast.exe", "", "");
    assert!(!decision.floating);
    assert!(decision.force_tiling);
}

#[test]
fn app_id_rules_reject_empty_and_short_suffix_matches() {
    let config = Config::parse(
        r#"[workspaces]
names = ["dev"]
[[rules]]
app_id = "MyRay.exe"
workspace = "dev"
"#,
    )
    .unwrap();
    assert_eq!(config.decision("", "", "").workspace, None);
    assert_eq!(config.decision("C:\\Apps\\MyRay.exe", "", "").workspace.as_deref(), Some("dev"));
    assert_eq!(config.decision("Ray.exe", "", "").workspace, None);
}

#[test]
fn same_executable_name_trims_case_folds_and_rejects_empty() {
    assert!(same_executable_name("  Raycast.exe ", "C:\\Tools\\RAYCAST.EXE"));
    assert!(same_executable_name("/opt/app/Code.exe", "code.exe"));
    assert!(!same_executable_name("", ""));
    assert!(!same_executable_name("   ", "   "));
    assert!(!same_executable_name("C:\\Tools\\", "Tools"));
}

#[test]
fn built_in_shortcuts_use_three_layers() {
    let config = Config::default();
    assert_eq!(command_for(&config, "ctrl+alt-left").as_deref(), Some("focus-column left"));
    assert_eq!(command_for(&config, "mod-l").as_deref(), Some("focus-column right"));
    assert_eq!(command_for(&config, "mod-cmd-left").as_deref(), Some("move-column left"));
    assert_eq!(command_for(&config, "mod-shift-left").as_deref(), Some("focus-monitor left"));
    assert_eq!(command_for(&config, "mod-shift-cmd-h").as_deref(), Some("move-column-to-monitor left"));
    assert_eq!(command_for(&config, "mod-1").as_deref(), Some("focus-workspace-position 1"));
    assert_eq!(command_for(&config, "mod-v").as_deref(), Some("toggle-floating"));
    assert_eq!(command_for(&config, "mod-shift-f").as_deref(), Some("toggle-float-app"));
    assert_eq!(command_for(&config, "mod-[").as_deref(), Some("consume-or-expel-window left"));
    assert_eq!(command_for(&config, "mod-r").as_deref(), Some("cycle-width next"));
    assert_eq!(command_for(&config, "mod-shift-slash").as_deref(), Some("toggle-cheatsheet"));
}

#[test]
fn a_hyper_mod_moves_with_shift_and_leaves_monitors_unbound() {
    let keys = default_keys(&[], "ctrl+alt+cmd");
    let chord = |a: &str| normalized_accelerator(a, "ctrl+alt+cmd").unwrap();
    let find = |a: &str| keys.iter().find(|(k, _)| normalized_accelerator(k, "ctrl+alt+cmd").unwrap() == chord(a)).map(|(_, c)| c.clone());
    assert_eq!(find("mod-shift-left").as_deref(), Some("move-column left"));
    assert!(!keys.values().any(|c| c.starts_with("focus-monitor")));
}

#[test]
fn accelerators_normalize_aliases_and_windows_key_names() {
    assert_eq!(normalized_accelerator("Mod-Shift-Left", "ctrl+alt").as_deref(), Some("alt-ctrl-shift-left"));
    assert_eq!(normalized_accelerator("win-control-x", "ctrl+alt").as_deref(), Some("cmd-ctrl-x"));
    assert_eq!(normalized_accelerator("mod-;", "ctrl+alt").as_deref(), Some("alt-ctrl-semicolon"));
    assert_eq!(normalized_accelerator("mod", "ctrl+alt"), None);
    assert_eq!(normalized_accelerator("hyper-a", "ctrl+alt"), None);
    let (flags, key) = hotkey_parts("alt-cmd-ctrl-shift-left");
    assert_eq!(flags, MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN);
    assert_eq!(key, "left");
}

#[test]
fn named_workspaces_take_the_number_keys() {
    let config = Config::parse("[workspaces]\nnames = [\"dev\", \"web\"]\n").unwrap();
    assert_eq!(command_for(&config, "mod-2").as_deref(), Some("workspace web"));
    assert_eq!(command_for(&config, "mod-3").as_deref(), Some("focus-workspace-position 3"));
    assert_eq!(command_for(&config, "mod-cmd-1").as_deref(), Some("move-column-to-workspace-name dev"));
    assert_eq!(config.workspaces.default_name.as_deref(), Some("dev"));
}

#[test]
fn overrides_and_disabled_keys_change_the_defaults() {
    let config = Config::parse(
        "mod = \"alt\"\ndisabled_keys = [\"mod-f\"]\n[keys]\n\"mod-left\" = \"move-column left\"\n\"mod-p\" = \"toggle-pause\"\n",
    )
    .unwrap();
    assert_eq!(command_for(&config, "alt-left").as_deref(), Some("move-column left"));
    assert_eq!(command_for(&config, "alt-f"), None);
    assert_eq!(command_for(&config, "alt-p").as_deref(), Some("toggle-pause"));
}

#[test]
fn invalid_configs_are_rejected_with_the_setting_name() {
    for (source, expected) in [
        ("[layout]\ndefault_column_width = 2.0\n", "layout.default_column_width"),
        ("[layout]\npreset_column_widths = []\n", "layout.preset_column_widths"),
        ("[layout]\ngaps = 300\n", "layout.gaps"),
        ("[layout]\ncenter_focused_column = \"sometimes\"\n", "layout.center_focused_column"),
        ("mod = \"hyper\"\n", "mod"),
        ("[animation]\nstiffness = 10\n", "animation.stiffness"),
        ("[keys]\n\"mod-x\" = \"fly-away\"\n", "invalid command"),
        ("[[rules]]\napp_id = \"x\"\nworkspace = \"nowhere\"\n", "unknown workspace"),
        ("[workspaces]\nnames = [\"a b\"]\n", "workspace names"),
        ("[[rules]]\nworkspace = \"dev\"\n", "a rule needs"),
        ("[keys]\n\"mod-a\" = \"maximize-column\"\n\"ctrl+alt-a\" = \"center-column\"\n", "conflicting"),
    ] {
        let error = Config::parse(source).unwrap_err();
        assert!(error.contains(expected), "{source:?} gave {error:?}");
    }
}

#[test]
fn the_example_config_mirrors_the_original() {
    let config = Config::parse(defi::config::EXAMPLE_CONFIG).unwrap();
    assert_eq!(config.workspaces.names, vec!["dev", "web", "dev-secondary", "tools"]);
    assert_eq!(config.layout.gaps, 4.0);
    assert!(config.input.focus_follows_mouse && config.input.mouse_follows_focus);
    let decision = config.decision("Code.exe", "main.rs - defi", "Chrome_WidgetWin_1");
    assert_eq!(decision.workspace.as_deref(), Some("dev"));
    assert!(decision.follow_focus);
}

#[test]
fn rules_combine_in_file_order() {
    let config = Config::parse(
        r#"
[workspaces]
names = ["a", "b"]

[[rules]]
app_id = "code"
workspace = "a"
follow_focus = true

[[rules]]
title_regex = "^settings"
workspace = "b"
window = "force-floating"
initial_column_width = 0.5

[[rules]]
role = "ConsoleWindowClass"
window = "force-tiled"
"#,
    )
    .unwrap();
    let decision = config.decision("Code.exe", "Settings - Code", "Chrome_WidgetWin_1");
    assert_eq!(decision.workspace.as_deref(), Some("b"));
    assert!(decision.follow_focus && decision.floating);
    assert_eq!(decision.initial_column_width, Some(0.5));
    let decision = config.decision("conhost.exe", "cmd", "ConsoleWindowClass");
    assert!(decision.force_tiling && !decision.floating);
    assert_eq!(config.decision("notepad.exe", "x", "Notepad"), Default::default());
}

#[test]
fn commands_parse_like_the_original() {
    assert_eq!(parse_command("focus-column prev"), Ok(Command::FocusColumn(Direction::Previous)));
    assert_eq!(
        parse_command("move-column-to-workspace down"),
        Ok(Command::MoveColumnToWorkspace(WorkspaceTarget::Relative(Direction::Down), true))
    );
    assert_eq!(
        parse_command("send-window-to-workspace-position 3"),
        Ok(Command::MoveWindowToWorkspace(WorkspaceTarget::Position(3), false))
    );
    assert_eq!(
        parse_command("set-column-width +5%"),
        Ok(Command::SetColumnWidth(ColumnWidthChange::Adjust(ColumnWidth::Fraction(0.05))))
    );
    assert_eq!(parse_command("set-column-width 960"), Ok(Command::SetColumnWidth(ColumnWidthChange::Set(ColumnWidth::Pixels(960.0)))));
    assert_eq!(parse_command("set-window-height 40%"), Ok(Command::SetWindowHeight(WindowHeightChange::Share(0.4))));
    assert_eq!(parse_command("set-window-height -10%"), Ok(Command::SetWindowHeight(WindowHeightChange::Adjust(-0.1))));
    assert!(parse_command("move-window left").is_err());
    assert!(parse_command("set-column-width 0").is_err());
    assert!(parse_command("focus-workspace-position 0").is_err());
    assert_eq!(parse_command("toggle-float-app"), Ok(Command::ToggleFloatApp));
}

fn app_window() -> WindowTraits {
    WindowTraits {
        class: "Notepad".into(),
        title: "Untitled - Notepad".into(),
        style: WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX,
        ex_style: 0,
        visible: true,
        cloaked: false,
        minimized: false,
        has_owner: false,
        width: 800.0,
        height: 600.0,
        own: false,
    }
}

#[test]
fn ordinary_app_windows_tile() {
    assert_eq!(classify(&app_window()), Classification::Tile);
}

#[test]
fn system_prompt_executables_are_recognized_case_insensitively() {
    assert!(is_system_prompt("consent.exe"));
    assert!(is_system_prompt("SmartScreen.EXE"));
    assert!(is_system_prompt("CredentialUIBroker.exe"));
    assert!(!is_system_prompt("explorer.exe"));
    assert!(!is_system_prompt("other-smartscreen.exe"));
    assert!(is_quick_launch_overlay("C:\\Program Files\\Raycast\\Raycast.exe"));
    assert!(is_quick_launch_overlay("Skry.exe"));
    assert!(is_quick_launch_overlay("Scry.exe"));
    assert!(!is_quick_launch_overlay("Taskmgr.exe"));
}

#[test]
fn foreground_dialogs_are_distinct_from_other_floating_windows() {
    assert!(is_dialog("#32770", 0));
    assert!(is_dialog("CustomDialog", WS_EX_DLGMODALFRAME));
    assert!(!is_dialog("VideoPopup", WS_EX_TOPMOST));
}

#[test]
fn popups_tool_windows_and_dialogs_are_not_tiled() {
    let tool = WindowTraits { ex_style: WS_EX_TOOLWINDOW, ..app_window() };
    assert_eq!(classify(&tool), Classification::Skip);
    let popup = WindowTraits { style: WS_POPUP, ..app_window() };
    assert_eq!(classify(&popup), Classification::Skip);
    let dialog = WindowTraits { class: "#32770".into(), ..app_window() };
    assert_eq!(classify(&dialog), Classification::Float);
    let owned = WindowTraits { has_owner: true, ..app_window() };
    assert_eq!(classify(&owned), Classification::Float);
    let fixed = WindowTraits { style: WS_CAPTION, ..app_window() };
    assert_eq!(classify(&fixed), Classification::Float);
    let cloaked = WindowTraits { cloaked: true, ..app_window() };
    assert_eq!(classify(&cloaked), Classification::Ignore);
    let shell = WindowTraits { class: "Shell_TrayWnd".into(), ..app_window() };
    assert_eq!(classify(&shell), Classification::Ignore);
}

#[test]
fn rules_override_automatic_classification() {
    assert_eq!(with_rule(Classification::Float, false, true), Classification::Tile);
    assert_eq!(with_rule(Classification::Skip, false, true), Classification::Tile);
    assert_eq!(with_rule(Classification::Tile, true, false), Classification::Float);
    assert_eq!(with_rule(Classification::Skip, true, false), Classification::Float);
    assert_eq!(with_rule(Classification::Ignore, false, true), Classification::Ignore);
    assert_eq!(with_rule(Classification::Ignore, true, false), Classification::Ignore);
    assert!(is_system_prompt("consent.exe"));
}

#[test]
fn configured_quick_launch_apps_float_skipped_overlays_but_never_claim_ignored_windows() {
    let config = Config::default();
    let decision = config.decision("Raycast.exe", "", "");
    assert_eq!(with_rule(Classification::Skip, decision.floating, decision.force_tiling), Classification::Float);
    assert_eq!(with_rule(Classification::Ignore, decision.floating, decision.force_tiling), Classification::Ignore);
    assert!(is_system_prompt("smartscreen.exe"));
}

#[test]
fn cycle_windows_parses_and_is_bound_by_default() {
    assert_eq!(parse_command("cycle-windows next"), Ok(Command::CycleWindows(Direction::Next)));
    assert_eq!(parse_command("cycle-windows prev"), Ok(Command::CycleWindows(Direction::Previous)));
    assert!(parse_command("cycle-windows left").is_err());
    let config = Config::default();
    assert_eq!(command_for(&config, "mod-tab").as_deref(), Some("cycle-windows next"));
    assert_eq!(command_for(&config, "mod-shift-tab").as_deref(), Some("cycle-windows previous"));
}

#[test]
fn the_wheel_modifier_follows_mod_and_rejects_nonsense() {
    let config = Config::default();
    assert!(config.input.cycle_wheel);
    assert_eq!(config.cycle_wheel_modifiers(), Some(MOD_CONTROL | MOD_ALT));
    let config = Config::parse("[input]\ncycle_wheel_modifier = \"cmd+shift\"").unwrap();
    assert_eq!(config.cycle_wheel_modifiers(), Some(MOD_WIN | MOD_SHIFT));
    assert!(Config::parse("[input]\ncycle_wheel_modifier = \"hyper\"").is_err());
    assert!(Config::default().layout.fill_single_window);
}

#[test]
fn display_fill_split_and_saved_layout_defaults_and_validation() {
    let defaults = Config::default();
    assert_eq!(defaults.layout.fill_percent, 100.0);
    assert_eq!(defaults.layout.two_window_split, 0.50);
    assert_eq!(defaults.layout.three_window_center, 0.60);
    assert!(defaults.displays.is_empty());
    assert!(defaults.saved_layouts.is_empty());

    let settings = defaults.layout_settings();
    assert_eq!(settings.display_fill_percent, 100.0);
    assert_eq!(settings.two_window_split, 0.50);
    assert_eq!(settings.three_window_center, 0.60);

    for (source, expected) in [
        ("[layout]\nfill_percent = 0\n", "layout.fill_percent"),
        ("[layout]\nfill_percent = 101\n", "layout.fill_percent"),
        ("[layout]\ntwo_window_split = 0.24\n", "layout.two_window_split"),
        ("[layout]\ntwo_window_split = 0.76\n", "layout.two_window_split"),
        ("[layout]\nthree_window_center = 0.39\n", "layout.three_window_center"),
        ("[layout]\nthree_window_center = 0.71\n", "layout.three_window_center"),
        ("[displays.DISPLAY1]\nfill_percent = 0\n", "displays.DISPLAY1.fill_percent"),
        ("[displays.DISPLAY1]\ntwo_window_split = 0.9\n", "displays.DISPLAY1.two_window_split"),
        ("[displays.DISPLAY1]\nthree_window_center = 0.2\n", "displays.DISPLAY1.three_window_center"),
        ("[[saved_layouts]]\nname = \"  \"\nsetup = \"DISPLAY1\"\n", "saved_layouts.name"),
        ("[[saved_layouts]]\nname = \"Work\"\nsetup = \"  \"\n", "saved_layouts.setup"),
        ("[[saved_layouts]]\nname = \"Dup\"\nsetup = \"DISPLAY1+DISPLAY1\"\n", "saved_layouts.setup"),
        ("[[saved_layouts]]\nname = \"EmptyToken\"\nsetup = \"DISPLAY1+\"\n", "saved_layouts.setup"),
        (
            "[[saved_layouts]]\nname = \"Work\"\nsetup = \"DISPLAY1\"\n[saved_layouts.displays.DISPLAY1]\nfill_percent = 0\n",
            "fill_percent",
        ),
        (
            "[[saved_layouts]]\nname = \"Work\"\nsetup = \"DISPLAY1+DISPLAY2\"\n[[saved_layouts]]\nname = \"work\"\nsetup = \"DISPLAY2+DISPLAY1\"\n",
            "duplicate",
        ),
        (
            "[[saved_layouts]]\nname = \"A\"\nsetup = \"DISPLAY1\"\nactive = true\n[[saved_layouts]]\nname = \"B\"\nsetup = \"display1\"\nactive = true\n",
            "active",
        ),
    ] {
        let error = Config::parse(source).unwrap_err();
        assert!(error.contains(expected), "{source:?} gave {error:?}");
    }

    assert_eq!(Config::parse("[layout]\nfill_percent = 1\n").unwrap().layout.fill_percent, 1.0);
    assert_eq!(Config::parse("[layout]\nfill_percent = 25\n").unwrap().layout.fill_percent, 25.0);
}

#[test]
fn display_setup_key_normalizes_and_sorts_names() {
    use defi::config::display_setup_key_from_names;
    assert_eq!(display_setup_key_from_names([r"\\.\DISPLAY2", "display1"]), "DISPLAY1+DISPLAY2");
    assert_eq!(display_setup_key_from_names(["  laptop  "]), "LAPTOP");
    assert_eq!(display_setup_key_from_names(["", "   "]), "");
}

#[test]
fn effective_display_layout_resolves_saved_layout_then_display_then_defaults() {
    let config = Config::parse(
        r#"
[layout]
fill_percent = 95
two_window_split = 0.55
three_window_center = 0.58

[displays.display1]
fill_percent = 85
two_window_split = 0.60

[[saved_layouts]]
name = "Daily"
setup = "DISPLAY2+DISPLAY1"
active = true

[saved_layouts.displays.DISPLAY1]
fill_percent = 70

[[saved_layouts]]
name = "Other"
setup = "DISPLAY1"
active = false

[saved_layouts.displays.DISPLAY1]
fill_percent = 50
"#,
    )
    .unwrap();

    // Active saved layout overrides fill_percent; two_window_split comes from [displays]; three_window_center from [layout].
    assert_eq!(config.effective_display_layout("DISPLAY1+DISPLAY2", r"\\.\DISPLAY1"), (70.0, 0.60, 0.58));
    // Display without saved override falls back to [displays] (none) then [layout].
    assert_eq!(config.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (95.0, 0.55, 0.58));
    // Non-matching setup does NOT fall back by monitor count; it resolves [displays] -> [layout].
    assert_eq!(config.effective_display_layout("DISPLAY1+DISPLAY3", "DISPLAY1"), (85.0, 0.60, 0.58));
    // Single-monitor setup has no active saved layout ("Other" is inactive), so it uses [displays] -> [layout].
    assert_eq!(config.effective_display_layout("DISPLAY1", "DISPLAY1"), (85.0, 0.60, 0.58));
}

#[test]
fn rail_config_defaults_and_validates_edge() {
    let defaults = Config::default();
    assert!(defaults.rail.enabled);
    assert_eq!(defaults.rail.edge, "left");

    let right = Config::parse("[rail]\nenabled = false\nedge = \"right\"\n").unwrap();
    assert!(!right.rail.enabled);
    assert_eq!(right.rail.edge, "right");

    let left = Config::parse("[rail]\nedge = \"left\"\n").unwrap();
    assert!(left.rail.enabled);
    assert_eq!(left.rail.edge, "left");

    for bad in ["top", "bottom", "LEFT", ""] {
        let err = Config::parse(&format!("[rail]\nedge = \"{bad}\"\n")).unwrap_err();
        assert_eq!(err, "invalid value: rail.edge", "edge={bad:?}");
    }
}

#[test]
fn focus_to_largest_defaults_true_and_parses_false() {
    assert!(Config::default().layout.focus_to_largest);
    assert!(Config::default().layout_settings().focus_to_largest);
    let off = Config::parse("[layout]\nfocus_to_largest = false\n").unwrap();
    assert!(!off.layout.focus_to_largest);
    assert!(!off.layout_settings().focus_to_largest);
}
