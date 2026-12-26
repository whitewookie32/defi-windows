//! Which top-level windows Defi tiles, floats, or leaves alone. The original decides
//! from macOS Accessibility roles; this is the Windows counterpart, decided from window
//! styles so it can be tested anywhere. Rules (`window = "force-tiled"` /
//! `"force-floating"`) override the automatic result.

pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;

/// Window classes of the shell and of transient system surfaces.
const SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "NotifyIconOverflowWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskListThumbnailWnd",
    "Xaml_WindowedPopupClass",
    "#32768",
    "tooltips_class32",
    "IME",
    "MSCTFIME UI",
    "SysShadow",
];

/// Classes of standard dialog boxes, which float.
const DIALOG_CLASSES: &[&str] = &["#32770", "OperationStatusWindow"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowTraits {
    pub class: String,
    pub title: String,
    pub style: u32,
    pub ex_style: u32,
    pub visible: bool,
    pub cloaked: bool,
    pub minimized: bool,
    pub has_owner: bool,
    pub width: f64,
    pub height: f64,
    /// A window of this process, such as the tray's message window.
    pub own: bool,
}

impl WindowTraits {
    pub fn visible_top_level(&self) -> bool {
        self.visible && !self.cloaked && !self.minimized && self.style & WS_CHILD == 0
    }
}

pub fn is_dialog(class: &str, ex_style: u32) -> bool {
    DIALOG_CLASSES.contains(&class) || ex_style & WS_EX_DLGMODALFRAME != 0
}

/// Returns the executable file name from a full path or bare executable string.
pub fn executable_name(app_id: &str) -> &str {
    app_id.rsplit(['\\', '/']).next().unwrap_or(app_id).trim()
}

/// Case-insensitively compares two executable names or paths by their file name.
pub fn same_executable_name(left: &str, right: &str) -> bool {
    let (left, right) = (executable_name(left), executable_name(right));
    !left.is_empty() && left.eq_ignore_ascii_case(right)
}

fn matches_executable_list(app_id: &str, names: &[&str]) -> bool {
    let executable = executable_name(app_id);
    !executable.is_empty() && names.iter().any(|name| executable.eq_ignore_ascii_case(name))
}

/// Security prompts are presented independently of Defi workspaces.
pub fn is_system_prompt(app_id: &str) -> bool {
    matches_executable_list(app_id, &["consent.exe", "smartscreen.exe", "credentialuibroker.exe"])
}

/// Apps in the default floating list that behave like quick-launch overlays.
/// Their native frames should be preserved as much as possible when raised.
pub fn is_quick_launch_overlay(app_id: &str) -> bool {
    matches_executable_list(app_id, &["raycast.exe", "skry.exe", "scry.exe"])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classification {
    /// Never managed: hidden, child, shell, or our own windows.
    Ignore,
    /// Not managed unless a rule forces tiling: tool windows, menus, splash screens.
    Skip,
    /// Managed on a workspace without joining the strip: dialogs and fixed-size windows.
    Float,
    Tile,
}

pub fn classify(traits: &WindowTraits) -> Classification {
    if !traits.visible_top_level() || traits.own || SHELL_CLASSES.contains(&traits.class.as_str()) {
        return Classification::Ignore;
    }
    let is_app_window = traits.ex_style & WS_EX_APPWINDOW != 0;
    if traits.ex_style & WS_EX_TOOLWINDOW != 0 && !is_app_window {
        return Classification::Skip;
    }
    if traits.ex_style & WS_EX_NOACTIVATE != 0 {
        return Classification::Skip;
    }
    if traits.width < 40.0 || traits.height < 40.0 {
        return Classification::Skip;
    }
    let has_caption = traits.style & WS_CAPTION == WS_CAPTION;
    let resizable = traits.style & WS_THICKFRAME != 0;
    // Borderless popups without a caption are menus, splash screens and overlays.
    if traits.style & WS_POPUP != 0 && !has_caption && !resizable {
        return Classification::Skip;
    }
    if traits.title.trim().is_empty() && !has_caption {
        return Classification::Skip;
    }
    if traits.has_owner
        || is_dialog(&traits.class, traits.ex_style)
        || traits.ex_style & WS_EX_TOPMOST != 0
        || !resizable
    {
        return Classification::Float;
    }
    Classification::Tile
}

/// Applies a rule's `window` setting: forced tiling also tiles windows that would float
/// or be skipped, never ones that are ignored outright.
pub fn with_rule(classification: Classification, force_floating: bool, force_tiling: bool) -> Classification {
    match classification {
        Classification::Ignore => Classification::Ignore,
        _ if force_tiling => Classification::Tile,
        _ if force_floating => Classification::Float,
        Classification::Skip => Classification::Skip,
        other => other,
    }
}
