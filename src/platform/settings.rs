//! The settings window. `defi-settings.exe`, beside `defi.exe`, draws it with Rune; when that
//! program is missing or fails to start, this file's own native window opens instead, with a
//! control per option in [`crate::settings::FIELDS`]. Either way Save writes the changed
//! options into the config file, and the daemon's file watcher reloads it.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, DeleteObject, GetSysColorBrush, COLOR_BTNFACE, HFONT, HGDIOBJ};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::win::{self, wide};
use crate::config::{Config, EXAMPLE_CONFIG};
use crate::settings::{apply, values, Field, Kind, FIELDS};

const ID_SAVE: usize = 1;
const ID_CANCEL: usize = 2;
const ID_OPEN_FILE: usize = 3;
const ID_FIELD: usize = 100;

// Logical-pixel layout, scaled by the window's DPI.
const MARGIN: i32 = 14;
const ROW: i32 = 30;
const LABEL_WIDTH: i32 = 230;
const CONTROL_WIDTH: i32 = 180;
const COLUMN_GAP: i32 = 24;
const SHORTCUTS_HEIGHT: i32 = 140;
const BUTTON_WIDTH: i32 = 120;
const BUTTON_HEIGHT: i32 = 30;

struct Form {
    window: HWND,
    path: PathBuf,
    controls: Vec<HWND>,
    before: Vec<String>,
    fonts: Vec<HFONT>,
}

thread_local! {
    static FORM: RefCell<Option<Form>> = const { RefCell::new(None) };
}

/// The running `defi-settings.exe`, or 0. Its window is Defi's own, so it is never tiled.
static CHILD: AtomicU32 = AtomicU32::new(0);

pub fn child_pid() -> u32 {
    CHILD.load(Ordering::Relaxed)
}

/// Lets Tab, Enter and Escape work in the settings window; true when it took the message.
pub fn handle(message: &MSG) -> bool {
    let window = FORM.with(|form| form.borrow().as_ref().map(|f| f.window));
    match window {
        Some(window) => unsafe { IsDialogMessageW(window, message).as_bool() },
        None => false,
    }
}

/// Opens the settings window, or brings it forward when it is already open. `fallback` is
/// posted to `main` when `defi-settings.exe` exits with an error, to open the native window.
pub fn open(path: &Path, main: HWND, fallback: u32) {
    if FORM.with(|form| form.borrow().is_some()) {
        return open_native(path);
    }
    if child_pid() != 0 {
        unsafe {
            if let Ok(window) = FindWindowW(None, w!("Defi Settings")) {
                let _ = ShowWindow(window, SW_RESTORE);
                let _ = SetForegroundWindow(window);
            }
        }
        return;
    }
    let program = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("defi-settings.exe")));
    let child = program
        .filter(|program| program.is_file() && std::env::var_os("DEFI_NATIVE_SETTINGS").is_none())
        .and_then(|program| std::process::Command::new(program).arg("--config").arg(path).spawn().ok());
    let Some(mut child) = child else { return open_native(path) };
    CHILD.store(child.id(), Ordering::Relaxed);
    let main = main.0 as isize;
    std::thread::spawn(move || {
        let failed = !child.wait().is_ok_and(|status| status.success());
        CHILD.store(0, Ordering::Relaxed);
        if failed {
            crate::logging::line("defi-settings.exe failed; opening the native settings window");
            unsafe {
                let _ = PostMessageW(Some(HWND(main as *mut c_void)), fallback, WPARAM(0), LPARAM(0));
            }
        }
    });
}

/// Opens the native settings window, or brings it forward when it is already open.
pub fn open_native(path: &Path) {
    if let Some(window) = FORM.with(|form| form.borrow().as_ref().map(|f| f.window)) {
        unsafe {
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetForegroundWindow(window);
        }
        return;
    }
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return win::message_box(&format!("Cannot read {}:\n{error}", path.display()), "Defi settings", MB_OK | MB_ICONWARNING),
    };
    let config = match Config::parse(&source) {
        Ok(config) => config,
        Err(error) => {
            let text = format!("The config file has an error, so the settings window cannot show it:\n\n{error}\n\nFix it in the file, then open Settings again.");
            return win::message_box(&text, "Defi settings", MB_OK | MB_ICONWARNING);
        }
    };
    let before = values(&config, &source);
    if let Err(error) = create(path.to_path_buf(), before) {
        win::message_box(&format!("The settings window could not open: {error}"), "Defi settings", MB_OK | MB_ICONWARNING);
    }
}

fn create(path: PathBuf, before: Vec<String>) -> Result<(), String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("DefiSettings"),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let window = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            w!("DefiSettings"),
            w!("Defi settings"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| e.to_string())?;

        let dpi = GetDpiForWindow(window).max(96);
        let scale = |value: i32| value * dpi as i32 / 96;
        let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some(&mut metrics as *mut _ as *mut c_void),
            0,
            dpi,
        );
        let font = CreateFontIndirectW(&metrics.lfMessageFont);
        let mut bold_face = metrics.lfMessageFont;
        bold_face.lfWeight = 700;
        let bold = CreateFontIndirectW(&bold_face);

        let add = |class: PCWSTR, text: &str, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, x: i32, y: i32, width: i32, height: i32, id: usize, font: HFONT| {
            let text = wide(text);
            let control = CreateWindowExW(
                ex,
                class,
                PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | style,
                scale(x),
                scale(y),
                scale(width),
                scale(height),
                Some(window),
                Some(HMENU(id as *mut c_void)),
                Some(instance.into()),
                None,
            )
            .unwrap_or_default();
            SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            control
        };

        // Two columns of options above the shortcuts box.
        let column_width = LABEL_WIDTH + CONTROL_WIDTH;
        let columns_split = FIELDS.iter().position(|f| f.group == "Mouse").unwrap_or(FIELDS.len());
        let mut controls = Vec::new();
        let mut bottom = 0;
        let mut group = "";
        let (mut x, mut y) = (MARGIN, MARGIN);
        for (index, (field, value)) in FIELDS.iter().zip(&before).enumerate() {
            if index == columns_split {
                (x, y) = (MARGIN + column_width + COLUMN_GAP, MARGIN);
            }
            if field.kind == Kind::Shortcuts {
                (x, y) = (MARGIN, bottom + ROW / 3);
            }
            if field.group != group && field.kind != Kind::Shortcuts {
                group = field.group;
                add(w!("STATIC"), group, WINDOW_STYLE(0), WINDOW_EX_STYLE(0), x, y + 4, column_width, ROW - 6, 0, bold);
                y += ROW;
            }
            let id = ID_FIELD + index;
            let control = add_field(&add, field, value, (x, y), column_width, id, font);
            controls.push(control);
            y += if field.kind == Kind::Shortcuts { ROW + SHORTCUTS_HEIGHT } else { ROW };
            bottom = bottom.max(y);
        }

        let width = 2 * column_width + COLUMN_GAP + 2 * MARGIN;
        let buttons_y = bottom + MARGIN;
        let mut button_x = width - MARGIN - BUTTON_WIDTH;
        for (id, label, style) in [
            (ID_CANCEL, "Cancel", BS_PUSHBUTTON),
            (ID_SAVE, "Save", BS_DEFPUSHBUTTON),
        ] {
            add(w!("BUTTON"), label, WS_TABSTOP | WINDOW_STYLE(style as u32), WINDOW_EX_STYLE(0), button_x - if id == ID_SAVE { BUTTON_WIDTH + 10 } else { 0 }, buttons_y, BUTTON_WIDTH, BUTTON_HEIGHT, id, font);
        }
        button_x = MARGIN;
        add(w!("BUTTON"), "Open config file", WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32), WINDOW_EX_STYLE(0), button_x, buttons_y, BUTTON_WIDTH + 30, BUTTON_HEIGHT, ID_OPEN_FILE, font);
        let height = buttons_y + BUTTON_HEIGHT + MARGIN;

        let mut frame = RECT { left: 0, top: 0, right: scale(width), bottom: scale(height) };
        let _ = AdjustWindowRectExForDpi(&mut frame, style, false, WS_EX_CONTROLPARENT, dpi);
        let (outer_width, outer_height) = (frame.right - frame.left, frame.bottom - frame.top);
        // Centered on the monitor under the pointer.
        let (cx, cy) = win::cursor().unwrap_or((outer_width / 2, outer_height / 2));
        let work = win::monitors()
            .into_iter()
            .find(|m| m.frame.contains_point(cx as f64, cy as f64))
            .map(|m| m.work_area);
        let (left, top) = match work {
            Some(work) => (
                (work.x + (work.width - outer_width as f64) / 2.0).max(work.x) as i32,
                (work.y + (work.height - outer_height as f64) / 2.0).max(work.y) as i32,
            ),
            None => (CW_USEDEFAULT, CW_USEDEFAULT),
        };
        let _ = SetWindowPos(window, None, left, top, outer_width, outer_height, SWP_NOZORDER);
        FORM.with(|form| *form.borrow_mut() = Some(Form { window, path, controls, before, fonts: vec![font, bold] }));
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
        if let Some(first) = FORM.with(|form| form.borrow().as_ref().and_then(|f| f.controls.first().copied())) {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(first));
        }
    }
    Ok(())
}

type AddControl<'a> = dyn Fn(PCWSTR, &str, WINDOW_STYLE, WINDOW_EX_STYLE, i32, i32, i32, i32, usize, HFONT) -> HWND + 'a;

unsafe fn add_field(add: &AddControl, field: &Field, value: &str, (x, y): (i32, i32), column_width: i32, id: usize, font: HFONT) -> HWND {
    let edit_style = WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    let control_x = x + LABEL_WIDTH;
    let label = |text: &str| {
        add(w!("STATIC"), text, WINDOW_STYLE(0), WINDOW_EX_STYLE(0), x, y + 5, LABEL_WIDTH - 8, ROW - 8, 0, font);
    };
    match field.kind {
        Kind::Toggle => {
            let control = add(w!("BUTTON"), field.label, WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32), WINDOW_EX_STYLE(0), x, y + 2, column_width, ROW - 6, id, font);
            let checked = if value == "true" { 1 } else { 0 };
            SendMessageW(control, BM_SETCHECK, Some(WPARAM(checked)), None);
            control
        }
        Kind::Number | Kind::Numbers | Kind::Names | Kind::Text => {
            label(field.label);
            add(w!("EDIT"), value, edit_style, WS_EX_CLIENTEDGE, control_x, y + 2, CONTROL_WIDTH, ROW - 6, id, font)
        }
        Kind::Choice(options) | Kind::Suggest(options) => {
            label(field.label);
            let list = if matches!(field.kind, Kind::Choice(_)) { CBS_DROPDOWNLIST } else { CBS_DROPDOWN };
            let style = WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((list | CBS_AUTOHSCROLL) as u32);
            let control = add(w!("COMBOBOX"), "", style, WINDOW_EX_STYLE(0), control_x, y + 2, CONTROL_WIDTH, 200, id, font);
            let mut options: Vec<&str> = options.to_vec();
            if !options.contains(&value) && !value.is_empty() {
                options.push(value);
            }
            for option in &options {
                let text = wide(option);
                SendMessageW(control, CB_ADDSTRING, None, Some(LPARAM(text.as_ptr() as isize)));
            }
            if let Some(index) = options.iter().position(|o| *o == value) {
                SendMessageW(control, CB_SETCURSEL, Some(WPARAM(index)), None);
            }
            control
        }
        Kind::Shortcuts => {
            add(w!("STATIC"), &format!("{}: {}", field.label, field.help), WINDOW_STYLE(0), WINDOW_EX_STYLE(0), x, y + 5, 2 * column_width + COLUMN_GAP, ROW - 8, 0, font);
            let style = WS_TABSTOP | WS_BORDER | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
            add(w!("EDIT"), &value.replace('\n', "\r\n"), style, WS_EX_CLIENTEDGE, x, y + ROW, 2 * column_width + COLUMN_GAP, SHORTCUTS_HEIGHT, id, font)
        }
    }
}

fn read(control: HWND, field: &Field) -> String {
    unsafe {
        if field.kind == Kind::Toggle {
            let checked = SendMessageW(control, BM_GETCHECK, None, None).0 == 1;
            return checked.to_string();
        }
    }
    win::title(control)
}

fn save() {
    let Some((window, path, after, before)) = FORM.with(|form| {
        let form = form.borrow();
        let form = form.as_ref()?;
        let after: Vec<String> = form.controls.iter().zip(FIELDS).map(|(c, f)| read(*c, f)).collect();
        Some((form.window, form.path.clone(), after, form.before.clone()))
    }) else {
        return;
    };
    // The file as it is now, so edits made elsewhere since opening are kept.
    let source = std::fs::read_to_string(&path).unwrap_or_default();
    let result = apply(&source, &before, &after).and_then(|text| {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
    });
    match result {
        Ok(()) => unsafe {
            let _ = DestroyWindow(window);
        },
        Err(error) => win::message_box(&format!("Nothing was saved.\n\n{error}"), "Defi settings", MB_OK | MB_ICONWARNING),
    }
}

fn open_file() {
    let Some(path) = FORM.with(|form| form.borrow().as_ref().map(|f| f.path.clone())) else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if !path.exists() {
        let _ = std::fs::write(&path, EXAMPLE_CONFIG);
    }
    let (operation, file) = (wide("open"), wide(&path.display().to_string()));
    unsafe {
        ShellExecuteW(None, PCWSTR(operation.as_ptr()), PCWSTR(file.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND => match wparam.0 & 0xFFFF {
            ID_SAVE => save(),
            ID_CANCEL => {
                let _ = DestroyWindow(window);
            }
            ID_OPEN_FILE => open_file(),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        },
        WM_CLOSE => {
            let _ = DestroyWindow(window);
        }
        WM_DESTROY => {
            if let Some(form) = FORM.with(|form| form.borrow_mut().take()) {
                for font in form.fonts {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
        }
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    LRESULT(0)
}
