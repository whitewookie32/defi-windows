//! The Windows daemon: `SetWinEventHook` reports windows appearing, closing, gaining
//! focus and being resized; `RegisterHotKey` delivers shortcuts; `DeferWindowPos` places
//! windows; a notification-area icon pauses and quits. Everything decides through
//! [`State`], so the behaviour is the one the unit tests check.

mod rail;
mod settings;
mod tray;
mod win;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, VkKeyScanW, HOT_KEY_MODIFIERS, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON,
    VK_LWIN, VK_MENU, VK_RBUTTON, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::{AnimatedRect, Motion, Spring};
use crate::classify::{classify, is_system_prompt, Classification, WS_EX_NOACTIVATE};
use crate::commands::Command;
use crate::config::Config;
use crate::geometry::Rect;
use crate::keys::{hotkey_parts, virtual_key, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use crate::layout::{Direction, WindowId};
use crate::logging;
use crate::state::{Effects, NewWindow, State};
use tray::Tray;
use win::wide;

const WM_APP_EVENTS: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
/// One wheel step with the cycling modifier held: `wparam` 1 for next, 0 for previous,
/// `lparam` the pointer position.
const WM_APP_CYCLE: u32 = WM_APP + 3;
/// `defi-settings.exe` failed: open the native settings window instead.
const WM_APP_NATIVE_SETTINGS: u32 = WM_APP + 4;
/// Hover or click activity from a native Window Rail overlay.
const WM_APP_RAIL: u32 = WM_APP + 5;
/// One notch of a mouse wheel; touchpads send smaller steps that add up to it.
const WHEEL_DELTA: i32 = 120;

const TIMER_ANIMATION: usize = 1;
const TIMER_CONFIG: usize = 2;
const TIMER_POINTER: usize = 3;
const TIMER_MONITORS: usize = 4;
/// Displays come and go for a few seconds while Windows wakes or a dock reconnects;
/// monitor changes are applied once nothing has changed for this long.
const MONITOR_SETTLE_MS: u32 = 1500;
// Power notices (winuser.h): resumed after sleep, by the system or by the user.
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
/// The original reloads its config 0.2 s after the last change (`scheduleReload`,
/// DaemonConfiguration.swift); the file is checked this often for changes.
const CONFIG_RELOAD_DELAY: Duration = Duration::from_millis(200);
const CONFIG_POLL_MS: u32 = 100;
/// The original caps its animation timer at 120 Hz (`beginFrameAnimationActivity`).
const MAXIMUM_FRAME_RATE: f64 = 120.0;

// WinEvent constants (winuser.h).
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MOVESIZESTART: u32 = 0x000A;
const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

/// After a close, Windows activates whatever window is next in Z order, which may be a
/// parked one on another workspace; within this window Defi restores its own choice.
const CLOSE_FOCUS_GRACE: Duration = Duration::from_millis(400);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<(u32, WindowId)>> = const { RefCell::new(VecDeque::new()) };
    static UI: RefCell<Vec<UiAction>> = const { RefCell::new(Vec::new()) };
    static MAIN_WINDOW: Cell<isize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Parked windows and where to bring them back, for the panic hook.
    static RESCUE: RefCell<Vec<(WindowId, Rect)>> = const { RefCell::new(Vec::new()) };
    /// The modifiers that make the wheel cycle windows; 0 while off or paused.
    static WHEEL_MODIFIERS: Cell<u32> = const { Cell::new(0) };
    static WHEEL_TURNED: Cell<i32> = const { Cell::new(0) };
}

/// Work that runs a modal loop, done after the app state is released.
enum UiAction {
    Message(String, String),
    Open(String),
    Menu,
    WindowMenu,
    Settings(PathBuf),
    NativeSettings(PathBuf),
}

struct Animator {
    shown: HashMap<WindowId, AnimatedRect>,
    targets: HashMap<WindowId, Rect>,
    applied: HashMap<WindowId, Rect>,
    running: bool,
    last_tick: Instant,
}

struct App {
    window: HWND,
    state: State,
    config_path: PathBuf,
    config_stamp: Option<SystemTime>,
    /// A changed file stamp and when it was first seen, waiting for the reload delay.
    pending_config: Option<(Option<SystemTime>, Instant)>,
    paused: bool,
    hooks: Vec<HWINEVENTHOOK>,
    mouse_hook: Option<HHOOK>,
    hotkeys: Vec<Command>,
    tray: Tray,
    rail: rail::RailOverlays,
    animator: Animator,
    last_close: Option<Instant>,
    hover: Option<(WindowId, Instant)>,
    suppress_hover_at: Option<(i32, i32)>,
    dragging: Option<WindowId>,
}

pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn alert(text: &str) {
    win::message_box(text, "Defi", MB_OK | MB_ICONWARNING);
}

/// Returns connected Windows display metadata for external crates such as `defi-settings`.
pub fn monitors() -> Vec<crate::state::MonitorInfo> {
    win::monitors()
}

pub fn run(config_path: PathBuf) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, true, w!("Local\\DefiScrollingTilingWindowManager"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err("Defi is already running. Use its icon in the notification area to pause or quit it.".into());
        }
    }
    // As the original: the config folder is created, never the file.
    if let Some(parent) = config_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let config = Config::load(&config_path).map_err(|e| format!("{}: {e}", config_path.display()))?;
    logging::line(&format!("starting with {}", config_path.display()));
    let window = create_main_window()?;
    MAIN_WINDOW.with(|cell| cell.set(window.0 as isize));
    TASKBAR_CREATED.with(|cell| cell.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }));
    install_panic_hook();

    let state = State::new(config, win::monitors());
    let mut app = App {
        window,
        state,
        config_stamp: modified(&config_path),
        pending_config: None,
        config_path,
        paused: false,
        hooks: Vec::new(),
        mouse_hook: None,
        hotkeys: Vec::new(),
        tray: Tray::new(window, WM_APP_TRAY),
        rail: rail::RailOverlays::new(),
        animator: Animator {
            shown: HashMap::new(),
            targets: HashMap::new(),
            applied: HashMap::new(),
            running: false,
            last_tick: Instant::now(),
        },
        last_close: None,
        hover: None,
        suppress_hover_at: None,
        dragging: None,
    };
    app.manage_existing_windows();
    app.install_hooks();
    app.register_hotkeys();
    app.update_mouse_hook();
    app.start_timers();
    app.relayout(false);
    APP.with(|cell| *cell.borrow_mut() = Some(app));

    unsafe {
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if settings::handle(&message) {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    APP.with(|cell| {
        if let Some(mut app) = cell.borrow_mut().take() {
            app.shutdown();
        }
    });
    logging::line("stopped");
    Ok(())
}

fn create_main_window() -> Result<HWND, String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("DefiDaemon"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A hidden top-level window, not a message-only one, so display changes reach it.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("DefiDaemon"),
            w!("Defi"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| format!("cannot create the daemon window: {e}"))
    }
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn with_app(action: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                action(app);
            }
        }
    });
}

fn queue_ui(action: UiAction) {
    UI.with(|ui| ui.borrow_mut().push(action));
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_HOTKEY => with_app(|app| app.hotkey(wparam.0)),
        WM_TIMER => with_app(|app| app.timer(wparam.0)),
        WM_APP_EVENTS => drain_events(),
        WM_APP_TRAY => {
            let mouse = (lparam.0 & 0xFFFF) as u32;
            if mouse == WM_RBUTTONUP {
                queue_ui(UiAction::Menu);
            } else if mouse == WM_LBUTTONUP {
                queue_ui(UiAction::WindowMenu);
            }
        }
        WM_APP_CYCLE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f64, ((lparam.0 >> 16) & 0xFFFF) as i16 as f64);
            let direction = if wparam.0 == 1 { Direction::Next } else { Direction::Previous };
            with_app(|app| {
                let effects = app.state.cycle_windows_at(x, y, direction);
                app.apply(effects);
            });
        }
        WM_APP_NATIVE_SETTINGS => with_app(|app| queue_ui(UiAction::NativeSettings(app.config_path.clone()))),
        WM_APP_RAIL => with_app(|app| app.drain_rail_actions()),
        WM_DISPLAYCHANGE => with_app(|app| app.schedule_monitors()),
        WM_SETTINGCHANGE if wparam.0 as u32 == SPI_SETWORKAREA.0 => with_app(|app| app.schedule_monitors()),
        WM_DPICHANGED => with_app(|app| app.schedule_monitors()),
        WM_POWERBROADCAST => {
            if matches!(wparam.0, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) {
                with_app(|app| app.schedule_monitors());
            }
            return LRESULT(1);
        }
        WM_DESTROY => {
            MAIN_WINDOW.with(|w| w.set(0));
            PostQuitMessage(0);
        }
        other if other != 0 && other == TASKBAR_CREATED.with(Cell::get) => with_app(|app| app.tray.add()),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    run_ui_actions();
    LRESULT(0)
}

fn run_ui_actions() {
    loop {
        let Some(action) = UI.with(|ui| ui.borrow_mut().pop()) else { break };
        match action {
            UiAction::Message(title, text) => win::message_box(&text, &title, MB_OK | MB_ICONINFORMATION),
            UiAction::Open(target) => {
                let (operation, file) = (wide("open"), wide(&target));
                unsafe {
                    ShellExecuteW(None, PCWSTR(operation.as_ptr()), PCWSTR(file.as_ptr()), None, None, SW_SHOWNORMAL);
                }
            }
            UiAction::Menu => {
                let mut context = None;
                with_app(|app| {
                    let foreground = win::foreground();
                    let app_id = foreground
                        .map(|id| (id, win::app_id(win::hwnd(id))))
                        .filter(|(_, app_id)| !app_id.is_empty() && !is_system_prompt(app_id))
                        .map(|(_, app_id)| app_id);
                    let always_float = app_id.as_ref().is_some_and(|id| app.state.config.is_floating_app(id));
                    context = Some((app.window, app.state.status_line(), app.paused, app_id, always_float, foreground));
                });
                if let Some((window, status, paused, app_id, always_float, foreground)) = context {
                    let chosen = tray::show_menu(window, &status, paused, app_id.as_deref(), always_float);
                    with_app(|app| app.menu(chosen, app_id.as_deref(), foreground));
                }
            }
            UiAction::WindowMenu => {
                let mut context = None;
                with_app(|app| {
                    let mi = app.state.focused_monitor;
                    let ids = app.state.desktop_windows(mi);
                    let selected = app.state.selected_window();
                    let entries: Vec<(String, bool)> = ids.iter().map(|&id| (app.window_label(id), Some(id) == selected)).collect();
                    let desktop = app.state.workspace_label(mi, app.state.monitors[mi].active_index());
                    context = Some((app.window, desktop, ids, entries));
                });
                if let Some((window, desktop, ids, entries)) = context {
                    let chosen = tray::show_window_menu(window, &desktop, &entries);
                    with_app(|app| match chosen.checked_sub(tray::MENU_WINDOW).and_then(|i| ids.get(i)) {
                        Some(&id) => {
                            let effects = app.state.choose_window(id);
                            app.apply(effects);
                        }
                        None => app.menu(chosen, None, None),
                    });
                }
            }
            UiAction::Settings(path) => {
                let main = HWND(MAIN_WINDOW.with(Cell::get) as *mut std::ffi::c_void);
                settings::open(&path, main, WM_APP_NATIVE_SETTINGS);
            }
            UiAction::NativeSettings(path) => settings::open_native(&path),
        }
    }
}

/// With the cycling modifiers held, a wheel turn cycles windows instead of scrolling.
unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let wanted = WHEEL_MODIFIERS.with(Cell::get);
    if code == HC_ACTION as i32 && wparam.0 as u32 == WM_MOUSEWHEEL && wanted != 0 && held_modifiers() == wanted {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let delta = (info.mouseData >> 16) as u16 as i16 as i32;
        let turned = WHEEL_TURNED.with(|t| {
            let total = t.get() + delta;
            t.set(total % WHEEL_DELTA);
            total / WHEEL_DELTA
        });
        let main = HWND(MAIN_WINDOW.with(Cell::get) as *mut std::ffi::c_void);
        let position = ((info.pt.y as u16 as isize) << 16) | info.pt.x as u16 as isize;
        // Turning the wheel down, towards you, moves to the next window.
        for _ in 0..turned.unsigned_abs() {
            let next = if turned < 0 { 1 } else { 0 };
            let _ = PostMessageW(Some(main), WM_APP_CYCLE, WPARAM(next), LPARAM(position));
        }
        return LRESULT(1);
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn held_modifiers() -> u32 {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) as u16 & 0x8000 != 0 };
    let mut flags = 0;
    if down(VK_CONTROL) {
        flags |= MOD_CONTROL;
    }
    if down(VK_MENU) {
        flags |= MOD_ALT;
    }
    if down(VK_SHIFT) {
        flags |= MOD_SHIFT;
    }
    if down(VK_LWIN) || down(VK_RWIN) {
        flags |= MOD_WIN;
    }
    flags
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // Only whole windows, not their parts.
    if object != 0 || child != 0 || window.is_invalid() {
        return;
    }
    let was_empty = EVENTS.with(|events| {
        let mut events = events.borrow_mut();
        events.push_back((event, win::id(window)));
        events.len() == 1
    });
    if was_empty {
        let main = HWND(MAIN_WINDOW.with(Cell::get) as *mut std::ffi::c_void);
        let _ = PostMessageW(Some(main), WM_APP_EVENTS, WPARAM(0), LPARAM(0));
    }
}

fn drain_events() {
    loop {
        let Some((event, window)) = EVENTS.with(|events| events.borrow_mut().pop_front()) else { break };
        with_app(|app| app.event(event, window));
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        logging::line(&format!("panic: {info}"));
        // Bring parked windows back so nothing is left off screen.
        let rescue = RESCUE.with(|r| r.try_borrow().map(|r| r.clone()).unwrap_or_default());
        let frames: Vec<(WindowId, Rect, bool)> = rescue.into_iter().map(|(id, rect)| (id, rect, true)).collect();
        win::apply_frames(&frames);
        previous(info);
    }));
}

impl App {
    fn install_hooks(&mut self) {
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ];
        for (min, max) in ranges {
            let hook = unsafe {
                SetWinEventHook(min, max, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            };
            if !hook.is_invalid() {
                self.hooks.push(hook);
            }
        }
    }

    /// The wheel hook stays installed only while wheel cycling is on.
    fn update_mouse_hook(&mut self) {
        let input = &self.state.config.input;
        let modifiers = if input.cycle_wheel && !self.paused { self.state.config.cycle_wheel_modifiers().unwrap_or(0) } else { 0 };
        WHEEL_MODIFIERS.with(|m| m.set(modifiers));
        if modifiers != 0 && self.mouse_hook.is_none() {
            let instance = unsafe { GetModuleHandleW(None) }.ok();
            match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), instance.map(Into::into), 0) } {
                Ok(hook) => self.mouse_hook = Some(hook),
                Err(error) => logging::line(&format!("mouse wheel cycling unavailable: {error}")),
            }
        } else if modifiers == 0 {
            if let Some(hook) = self.mouse_hook.take() {
                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        }
    }

    /// A window's live title and program, for the window list.
    fn window_label(&self, id: WindowId) -> String {
        let title = win::title(win::hwnd(id));
        let managed = self.state.windows.get(&id);
        let title = if title.is_empty() { managed.map(|m| m.title.clone()).unwrap_or_default() } else { title };
        let app = managed.map(|m| m.app_id.trim_end_matches(".exe").to_string()).unwrap_or_default();
        let mut title: String = title.chars().take(60).collect();
        if title.is_empty() {
            title = app.clone();
        }
        if app.is_empty() || title.to_lowercase().contains(&app.to_lowercase()) {
            title
        } else {
            format!("{title}  ({app})")
        }
    }

    fn register_hotkeys(&mut self) {
        self.unregister_hotkeys();
        let mut unavailable = Vec::new();
        for binding in &self.state.config.bindings {
            let (modifiers, key) = hotkey_parts(&binding.chord);
            let vk = virtual_key(&key).map(u32::from).or_else(|| {
                let c = key.encode_utf16().next()?;
                let scan = unsafe { VkKeyScanW(c) };
                (scan != -1).then_some((scan as u16 & 0xFF) as u32)
            });
            let Some(vk) = vk else {
                unavailable.push(binding.accelerator.clone());
                continue;
            };
            let id = self.hotkeys.len() as i32 + 1;
            if unsafe { RegisterHotKey(Some(self.window), id, HOT_KEY_MODIFIERS(modifiers), vk) }.is_ok() {
                self.hotkeys.push(binding.command.clone());
            } else {
                unavailable.push(binding.accelerator.clone());
                self.hotkeys.push(Command::DiagnosticMark);
                unsafe {
                    let _ = UnregisterHotKey(Some(self.window), id);
                }
            }
        }
        if !unavailable.is_empty() {
            logging::line(&format!("shortcuts taken by Windows or another app: {}", unavailable.join(", ")));
            self.tray.notify(
                "Some Defi shortcuts are unavailable",
                &format!("{} shortcut(s) are used by Windows or another app; see the log.", unavailable.len()),
                true,
            );
        }
    }

    fn unregister_hotkeys(&mut self) {
        for id in 1..=self.hotkeys.len() as i32 {
            unsafe {
                let _ = UnregisterHotKey(Some(self.window), id);
            }
        }
        self.hotkeys.clear();
    }

    fn start_timers(&mut self) {
        unsafe {
            SetTimer(Some(self.window), TIMER_CONFIG, CONFIG_POLL_MS, None);
            SetTimer(Some(self.window), TIMER_POINTER, self.state.config.input.focus_follows_mouse_delay_ms.clamp(15, 100), None);
        }
    }

    /// Windows already open at startup join the strip of the monitor they are on, in
    /// their left-to-right order.
    fn manage_existing_windows(&mut self) {
        let foreground = win::foreground();
        let mut found: Vec<(NewWindow, f64)> = win::top_level_windows()
            .into_iter()
            .filter_map(|id| self.describe(id, foreground == Some(id), true))
            .map(|new| {
                let x = new.frame.x;
                (new, x)
            })
            .collect();
        found.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        for (new, _) in found {
            self.state.window_opened(new);
        }
    }

    /// Reads a window for management; `None` when it is ignored outright.
    fn describe(&self, id: WindowId, focused: bool, at_startup: bool) -> Option<NewWindow> {
        let window = win::hwnd(id);
        let traits = win::traits(window);
        if !traits.visible_top_level() || traits.own {
            return None;
        }
        let app_id = win::app_id(window);
        if is_system_prompt(&app_id) {
            if !at_startup && traits.ex_style & WS_EX_NOACTIVATE == 0 {
                win::raise_prompt(window);
            }
            return None;
        }
        if win::is_elevated(window) == Some(true) {
            return None;
        }
        let automatic_classification = classify(&traits);
        if automatic_classification == Classification::Ignore {
            return None;
        }
        // Skipped windows still reach the state, where a force-tiled rule may claim them.
        let decision = self.state.config.decision(&app_id, &traits.title, &traits.class);
        let effective_classification =
            crate::classify::with_rule(automatic_classification, decision.floating, decision.force_tiling);
        let original_frame = win::visible_frame(window).unwrap_or_default();
        if effective_classification == Classification::Tile && win::is_maximized(window) {
            win::restore(window);
        }
        Some(NewWindow {
            id,
            app_id,
            title: traits.title,
            class: traits.class,
            frame: original_frame,
            classification: automatic_classification,
            owner: win::owner(window).map(win::id),
            focused,
            at_startup,
        })
    }

    fn event(&mut self, event: u32, id: WindowId) {
        if self.paused {
            return;
        }
        let managed = self.state.windows.contains_key(&id);
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                // Events are queued. A dialog may already be in front by the time we get here.
                if win::foreground() != Some(id) {
                    return;
                }
                if managed {
                    let recently_closed = self.last_close.is_some_and(|t| t.elapsed() < CLOSE_FOCUS_GRACE);
                    let elsewhere = self.state.locate(id).is_some_and(|(mi, wi)| !self.state.is_active(mi, wi));
                    if recently_closed && elsewhere {
                        let selected = self.state.selected_window();
                        if let Some(selected) = selected {
                            win::focus(selected);
                        }
                        return;
                    }
                    let effects = self.state.window_focused(id);
                    self.apply(effects);
                } else if let Some(new) = self.describe(id, true, false) {
                    let effects = self.state.window_opened(new);
                    self.apply(effects);
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                if !managed {
                    if let Some(new) = self.describe(id, win::foreground() == Some(id), false) {
                        let effects = self.state.window_opened(new);
                        self.apply(effects);
                    }
                }
            }
            EVENT_SYSTEM_MINIMIZEEND => {
                if managed {
                    if self.state.windows.get(&id).is_some_and(|w| w.minimized) {
                        let effects = self.state.window_restored(id);
                        self.apply(effects);
                    }
                } else if let Some(new) = self.describe(id, win::foreground() == Some(id), false) {
                    let effects = self.state.window_opened(new);
                    self.apply(effects);
                }
            }
            EVENT_SYSTEM_MINIMIZESTART => {
                if managed {
                    self.animator.forget(id);
                    let effects = self.state.window_minimized(id);
                    self.apply(effects);
                }
            }
            EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if managed {
                    self.last_close = Some(Instant::now());
                    self.animator.forget(id);
                    let effects = self.state.window_closed(id);
                    self.apply(effects);
                }
            }
            EVENT_SYSTEM_MOVESIZESTART => {
                if managed {
                    self.dragging = Some(id);
                }
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                self.dragging = None;
                if managed {
                    if let Some(frame) = win::visible_frame(win::hwnd(id)) {
                        self.animator.place(id, frame);
                        // Dropped on another monitor: the window moves to that monitor.
                        let (x, y) = win::cursor().map_or((frame.center_x(), frame.center_y()), |(x, y)| (x as f64, y as f64));
                        if let Some(effects) = self.state.window_dropped(id, frame, x, y) {
                            self.apply(effects);
                            return;
                        }
                        let effects = self.state.window_resized(id, frame);
                        // A tiled window that was only dragged snaps back to its tile.
                        let effects = Effects { relayout: true, ..effects };
                        self.apply(effects);
                    }
                }
            }
            _ => {}
        }
    }

    fn hotkey(&mut self, id: usize) {
        let Some(command) = id.checked_sub(1).and_then(|i| self.hotkeys.get(i)).cloned() else { return };
        if self.paused && command != Command::TogglePause && command != Command::Quit {
            return;
        }
        if matches!(command, Command::ToggleFloating | Command::ToggleFloatApp) {
            let Some(foreground) = win::foreground() else { return };
            let live_app = win::app_id(win::hwnd(foreground));
            if is_system_prompt(&live_app) {
                return;
            }
            self.sync_foreground_window(foreground, command == Command::ToggleFloating);
            let foreground_managed = self.state.windows.contains_key(&foreground);
            if command == Command::ToggleFloating && (!foreground_managed || self.state.focused_window != Some(foreground)) {
                return;
            }
            if command == Command::ToggleFloatApp
                && !live_app.is_empty()
                && (!foreground_managed || self.state.focused_window != Some(foreground))
            {
                let effects = self.state.toggle_float_app_for(&live_app);
                self.apply(effects);
                return;
            }
        }
        let effects = self.state.execute(&command);
        self.apply(effects);
    }

    fn sync_foreground_window(&mut self, foreground: WindowId, adopt_skip: bool) {
        if !win::is_window(foreground) {
            return;
        }
        if self.state.focused_window == Some(foreground) && self.state.windows.contains_key(&foreground) {
            return;
        }
        if self.state.windows.contains_key(&foreground) {
            let effects = self.state.window_focused(foreground);
            self.apply(effects);
        } else if let Some(mut new) = self.describe(foreground, true, false) {
            // A safe popup/overlay is normally skipped. An explicit float toggle is
            // the user's request to manage this one window for the current session.
            if adopt_skip && new.classification == Classification::Skip {
                new.classification = Classification::Tile;
            }
            let effects = self.state.window_opened(new);
            self.apply(effects);
        }
    }

    fn apply(&mut self, effects: Effects) {
        let mut rail_synced = false;
        if effects.toggle_float_app.is_some() {
            let floating_apps = self.state.config.floating_apps.clone();
            self.persist_floating_apps(&floating_apps);
        }
        if let Some(window) = effects.restore {
            win::restore(win::hwnd(window));
        }
        if effects.relayout {
            self.relayout(true);
            rail_synced = !self.paused;
        }
        if let Some(window) = effects.focus {
            if win::focus(window) && effects.warp_pointer {
                self.warp_pointer_to(window);
            }
        } else if effects.warp_pointer {
            if let Some(window) = self.state.focused_window {
                self.warp_pointer_to(window);
            }
        }
        if effects.cheatsheet {
            queue_ui(UiAction::Message("Defi shortcuts".into(), self.state.cheatsheet_text()));
        }
        if let Some(notice) = effects.notice {
            logging::line(&notice);
            self.tray.notify("Defi", notice.lines().next().unwrap_or_default(), false);
        }
        if effects.open_settings {
            queue_ui(UiAction::Settings(self.config_path.clone()));
        }
        if effects.reload_config {
            self.reload_config(true);
            rail_synced = true;
        }
        if effects.toggle_pause {
            self.set_paused(!self.paused);
            rail_synced = true;
        }
        if effects.quit {
            unsafe {
                let _ = DestroyWindow(self.window);
            }
        } else if !rail_synced {
            self.sync_rail();
        }
        self.tray.set_tooltip(&format!("Defi - {}{}", self.state.status_line(), if self.paused { " (paused)" } else { "" }));
    }

    fn menu(&mut self, chosen: usize, app_id: Option<&str>, foreground: Option<WindowId>) {
        match chosen {
            tray::MENU_SETTINGS => queue_ui(UiAction::Settings(self.config_path.clone())),
            tray::MENU_TOGGLE_FLOATING => {
                let Some(foreground) = foreground else { return };
                if is_system_prompt(&win::app_id(win::hwnd(foreground))) {
                    return;
                }
                self.sync_foreground_window(foreground, true);
                if !self.state.windows.contains_key(&foreground) || self.state.focused_window != Some(foreground) {
                    return;
                }
                let effects = self.state.execute(&Command::ToggleFloating);
                self.apply(effects);
            }
            tray::MENU_TOGGLE_FLOAT_APP => {
                if let Some(app_id) = app_id.filter(|id| !id.is_empty()) {
                    let effects = self.state.toggle_float_app_for(app_id);
                    self.apply(effects);
                }
            }
            tray::MENU_NEXT_WINDOW | tray::MENU_PREVIOUS_WINDOW => {
                let direction = if chosen == tray::MENU_NEXT_WINDOW { Direction::Next } else { Direction::Previous };
                let effects = self.state.execute(&Command::CycleWindows(direction));
                self.apply(effects);
            }
            tray::MENU_PAUSE => self.set_paused(!self.paused),
            tray::MENU_RELOAD => self.reload_config(true),
            tray::MENU_OPEN_CONFIG => self.open_config(),
            tray::MENU_SHORTCUTS => queue_ui(UiAction::Message("Defi shortcuts".into(), self.state.cheatsheet_text())),
            tray::MENU_OPEN_LOG => queue_ui(UiAction::Open(logging::log_path().display().to_string())),
            tray::MENU_QUIT => unsafe {
                let _ = DestroyWindow(self.window);
            },
            _ => {}
        }
    }

    /// Writes the effective app list through the shared config store, retaining comments and rules.
    fn persist_floating_apps(&mut self, floating_apps: &[String]) {
        match crate::config::store::persist_floating_apps(&self.config_path, floating_apps) {
            Ok(_) => self.reload_config(true),
            Err(error) => {
                logging::line(&format!("could not save floating_apps: {error}"));
                self.tray.notify("Defi config error", &format!("Could not save floating_apps to config.toml: {error}"), true);
            }
        }
    }

    fn open_config(&self) {
        if let Err(error) = crate::config::store::ensure_starter_file(&self.config_path) {
            logging::line(&format!("could not create starter config: {error}"));
            self.tray.notify("Defi config error", &error, true);
            return;
        }
        queue_ui(UiAction::Open(self.config_path.display().to_string()));
    }

    fn reload_config(&mut self, announce: bool) {
        self.config_stamp = modified(&self.config_path);
        match Config::load(&self.config_path) {
            Ok(config) => {
                self.state.set_config(config);
                self.register_hotkeys();
                self.update_mouse_hook();
                unsafe {
                    SetTimer(Some(self.window), TIMER_POINTER, self.state.config.input.focus_follows_mouse_delay_ms.clamp(15, 100), None);
                }
                logging::line("config reloaded");
                if announce {
                    self.tray.notify("Defi", "Config reloaded.", false);
                }
                self.relayout(true);
            }
            Err(error) => {
                // The last valid configuration stays in effect.
                logging::line(&format!("config error: {error}"));
                self.tray.notify("Defi config error", &error, true);
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        if paused {
            self.stop_animation();
            self.restore_parked();
            // Keep only the shortcuts that resume or quit.
            let resume: Vec<usize> = self
                .hotkeys
                .iter()
                .enumerate()
                .filter(|(_, c)| !matches!(c, Command::TogglePause | Command::Quit))
                .map(|(i, _)| i + 1)
                .collect();
            for id in resume {
                unsafe {
                    let _ = UnregisterHotKey(Some(self.window), id as i32);
                }
            }
            self.tray.notify("Defi paused", "Windows are no longer arranged.", false);
        } else {
            self.register_hotkeys();
            self.resync();
            self.relayout(true);
        }
        self.update_mouse_hook();
        self.sync_rail();
        self.tray.set_tooltip(&format!("Defi - {}{}", self.state.status_line(), if paused { " (paused)" } else { "" }));
    }

    fn sync_rail(&mut self) {
        self.rail.sync(&self.state, self.paused);
    }

    fn drain_rail_actions(&mut self) {
        for action in rail::drain_actions() {
            if self.paused {
                continue;
            }
            match action {
                rail::RailAction::Hover { rail_id, expanded } => {
                    if self.rail.set_expanded(rail_id, expanded) {
                        self.sync_rail();
                    }
                }
                rail::RailAction::Click { rail_id, window } => {
                    let collapsed = self.rail.set_expanded(rail_id, false);
                    if let Some(window) = window {
                        let effects = self.state.activate_from_rail(window);
                        self.apply(effects);
                    } else if collapsed {
                        self.sync_rail();
                    }
                }
            }
        }
    }

    /// After a pause: forget windows that are gone and adopt ones that appeared.
    fn resync(&mut self) {
        let known: Vec<WindowId> = self.state.windows.keys().copied().collect();
        for id in known {
            let window = win::hwnd(id);
            let traits = win::traits(window);
            let minimized = self.state.windows.get(&id).is_some_and(|w| w.minimized);
            if !win::is_window(id) || (!minimized && classify(&traits) == Classification::Ignore) {
                self.animator.forget(id);
                self.state.window_closed(id);
            }
        }
        let foreground = win::foreground();
        for id in win::top_level_windows() {
            if !self.state.windows.contains_key(&id) {
                if let Some(new) = self.describe(id, foreground == Some(id), false) {
                    self.state.window_opened(new);
                }
            }
        }
        if let Some(foreground) = foreground {
            self.state.window_focused(foreground);
        }
    }

    /// Applies monitor changes once they settle, so a wake that drops and re-adds
    /// displays does not shuffle windows onto the primary and back.
    fn schedule_monitors(&mut self) {
        unsafe {
            SetTimer(Some(self.window), TIMER_MONITORS, MONITOR_SETTLE_MS, None);
        }
    }

    fn monitors_changed(&mut self) {
        let monitors = win::monitors();
        if monitors.is_empty() {
            return;
        }
        self.state.set_monitors(monitors);
        if !self.paused {
            self.relayout(true);
        } else {
            self.sync_rail();
        }
    }

    fn timer(&mut self, timer: usize) {
        match timer {
            TIMER_ANIMATION => self.tick(),
            TIMER_CONFIG => {
                // Like the original's watcher: reload once the file has been quiet for
                // 0.2 s after a change, so a save in several writes reloads once.
                let stamp = modified(&self.config_path);
                if stamp == self.config_stamp {
                    self.pending_config = None;
                } else {
                    match self.pending_config {
                        Some((seen, since)) if seen == stamp => {
                            if since.elapsed() >= CONFIG_RELOAD_DELAY {
                                self.pending_config = None;
                                self.reload_config(true);
                            }
                        }
                        _ => self.pending_config = Some((stamp, Instant::now())),
                    }
                }
            }
            TIMER_POINTER => self.pointer_focus(),
            TIMER_MONITORS => {
                unsafe {
                    let _ = KillTimer(Some(self.window), TIMER_MONITORS);
                }
                self.monitors_changed();
            }
            _ => {}
        }
    }

    fn warp_pointer_to(&mut self, window: WindowId) {
        if let Some(frame) = self.animator.targets.get(&window) {
            let inside = win::cursor().is_some_and(|(x, y)| frame.contains_point(x as f64, y as f64));
            if !inside {
                win::set_cursor(frame.center_x(), frame.center_y());
                self.suppress_hover_at = win::cursor();
                self.hover = Some((window, Instant::now()));
            }
        }
    }

    /// `focus_follows_mouse`: a window the pointer rests on for the configured delay
    /// takes focus when it needs no more scrolling than allowed.
    fn pointer_focus(&mut self) {
        if self.paused || !self.state.config.input.focus_follows_mouse {
            return;
        }
        let buttons = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000 != 0 };
        if buttons || self.animator.running {
            return;
        }
        let cursor = win::cursor();
        if let Some((sx, sy)) = self.suppress_hover_at {
            let Some((cx, cy)) = cursor else { return };
            if (cx - sx).abs() <= 2 && (cy - sy).abs() <= 2 {
                return;
            }
            self.suppress_hover_at = None;
        }
        let Some(window) = win::window_under_cursor() else { return };
        let delay = Duration::from_millis(self.state.config.input.focus_follows_mouse_delay_ms as u64);
        match self.hover {
            Some((hovered, since)) if hovered == window => {
                if since.elapsed() >= delay && self.state.pointer_focus_allowed(window) && win::foreground() != Some(window) {
                    if win::focus(window) {
                        let effects = self.state.window_focused(window);
                        self.apply(effects);
                    }
                }
            }
            _ => self.hover = Some((window, Instant::now())),
        }
    }

    // MARK: Layout

    fn relayout(&mut self, animate: bool) {
        if self.paused {
            return;
        }
        let plan = self.state.plan();
        let new_targets: HashMap<WindowId, Rect> = plan.iter().map(|p| (p.window, p.frame)).collect();
        if new_targets != self.animator.targets {
            self.suppress_hover_at = win::cursor();
            self.hover = None;
        }
        let animator = &mut self.animator;
        animator.targets = new_targets;
        animator.shown.retain(|id, _| animator.targets.contains_key(id));
        animator.applied.retain(|id, _| animator.targets.contains_key(id));
        for placement in &plan {
            animator.shown.entry(placement.window).or_insert_with(|| {
                AnimatedRect::at(win::visible_frame(win::hwnd(placement.window)).unwrap_or(placement.frame))
            });
        }
        let rescue: Vec<(WindowId, Rect)> = plan
            .iter()
            .filter(|p| p.parked)
            .filter_map(|p| self.state.locate(p.window).map(|(mi, _)| (p.window, rescue_frame(p.frame, self.state.monitors[mi].info.work_area))))
            .collect();
        RESCUE.with(|r| *r.borrow_mut() = rescue);

        if !animate || !self.state.config.animation.enabled {
            let frames: Vec<(WindowId, Rect)> = self.animator.targets.iter().map(|(id, r)| (*id, *r)).collect();
            for (id, rect) in &frames {
                self.animator.shown.insert(*id, AnimatedRect::at(*rect));
            }
            self.push_frames(frames);
            self.stop_animation();
            self.sync_rail();
            return;
        }
        if !self.animator.running {
            self.animator.running = true;
            self.animator.last_tick = Instant::now();
            // As the original: the display's refresh rate, at most 120 Hz.
            let interval = (1000.0 / win::refresh_rate().min(MAXIMUM_FRAME_RATE)).floor() as u32;
            unsafe {
                SetTimer(Some(self.window), TIMER_ANIMATION, interval.max(USER_TIMER_MINIMUM), None);
            }
        }
        self.tick();
        self.sync_rail();
    }

    /// One animation frame: positions follow the spring, sizes change at once so apps
    /// redraw their content only once per layout change.
    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.animator.last_tick).as_secs_f64().clamp(0.0, 0.05);
        self.animator.last_tick = now;
        let spring = Spring {
            stiffness: self.state.config.animation.stiffness,
            damping_ratio: self.state.config.animation.damping_ratio,
        };
        let mut frames = Vec::new();
        let mut settled = true;
        for (id, target) in &self.animator.targets {
            if self.dragging == Some(*id) {
                continue;
            }
            let shown = self.animator.shown.entry(*id).or_insert_with(|| AnimatedRect::at(*target));
            shown.width = Motion::still(target.width);
            shown.height = Motion::still(target.height);
            spring.step(&mut shown.x, target.x, dt);
            spring.step(&mut shown.y, target.y, dt);
            settled &= shown.rect() == *target;
            frames.push((*id, shown.rect()));
        }
        self.push_frames(frames);
        if settled {
            self.stop_animation();
        }
    }

    fn push_frames(&mut self, frames: Vec<(WindowId, Rect)>) {
        let mut batch = Vec::new();
        for (id, rect) in frames {
            let rect = rect.rounded();
            let previous = self.animator.applied.get(&id).copied();
            if previous == Some(rect) {
                continue;
            }
            let resize = previous.is_none_or(|p| p.width != rect.width || p.height != rect.height);
            self.animator.applied.insert(id, rect);
            batch.push((id, rect, resize));
        }
        win::apply_frames(&batch);
        if !batch.is_empty() {
            self.raise_active_floaters();
        }
    }

    fn raise_active_floaters(&self) {
        for monitor in &self.state.monitors {
            let workspace = &monitor.workspaces[monitor.active_index()];
            let focused = workspace.selected_floating_window();
            for &window in workspace.floating.iter().filter(|&&id| Some(id) != focused) {
                let _ = win::raise_floating(window);
            }
            if let Some(window) = focused {
                let _ = win::raise_floating(window);
            }
        }
    }

    fn stop_animation(&mut self) {
        if self.animator.running {
            self.animator.running = false;
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_ANIMATION);
            }
        }
    }

    /// Brings every parked window back on screen, for pause and quit.
    fn restore_parked(&mut self) {
        let frames: Vec<(WindowId, Rect, bool)> = RESCUE.with(|r| r.borrow().iter().map(|(id, rect)| (*id, *rect, true)).collect());
        win::apply_frames(&frames);
        self.animator.applied.clear();
        self.animator.shown.clear();
    }

    fn shutdown(&mut self) {
        self.stop_animation();
        if !self.paused {
            self.restore_parked();
        }
        self.unregister_hotkeys();
        if let Some(hook) = self.mouse_hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
        for hook in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        self.rail.destroy();
        self.tray.remove();
    }
}

impl Animator {
    fn forget(&mut self, id: WindowId) {
        self.shown.remove(&id);
        self.applied.remove(&id);
        self.targets.remove(&id);
    }

    /// The user moved or resized a window: the animation continues from where it is.
    fn place(&mut self, id: WindowId, frame: Rect) {
        self.shown.insert(id, AnimatedRect::at(frame));
        self.applied.insert(id, frame.rounded());
    }
}

/// Where a parked window goes when Defi stops: inside its monitor's work area, at most
/// its own size.
fn rescue_frame(frame: Rect, work: Rect) -> Rect {
    let width = frame.width.min(work.width * 0.9);
    let height = frame.height.min(work.height * 0.9);
    Rect::new(work.x + (work.width - width) / 2.0, work.y + (work.height - height) / 2.0, width, height)
}
