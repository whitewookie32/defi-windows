//! Thin wrappers over the Win32 calls Defi needs: reading windows, moving them, focus,
//! and monitors. Frames are the visible frames DWM draws, without the invisible resize
//! borders Windows 10/11 add around most windows.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::classify::{is_dialog, is_system_prompt, WindowTraits};
use crate::geometry::Rect;
use crate::layout::WindowId;
use crate::state::MonitorInfo;

pub fn hwnd(id: WindowId) -> HWND {
    HWND(id as usize as *mut c_void)
}

pub fn id(hwnd: HWND) -> WindowId {
    hwnd.0 as usize as WindowId
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rect(r: RECT) -> Rect {
    Rect::new(
        r.left as f64,
        r.top as f64,
        (r.right - r.left) as f64,
        (r.bottom - r.top) as f64,
    )
}

pub fn is_window(window: WindowId) -> bool {
    unsafe { IsWindow(Some(hwnd(window))).as_bool() }
}

pub fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

pub fn title(window: HWND) -> String {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetWindowTextW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

pub fn process_id(window: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// Whether the process owning a window has an elevated token. `None` means Windows
/// would not let Defi inspect the process token, so callers should treat it as unknown.
pub fn is_elevated(window: HWND) -> Option<bool> {
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id(window)).ok()? };
    let result = unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            None
        } else {
            let mut elevation = TOKEN_ELEVATION::default();
            let mut returned = 0u32;
            let read = GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            )
            .is_ok();
            let _ = CloseHandle(token);
            read.then_some(elevation.TokenIsElevated != 0)
        }
    };
    let _ = unsafe { CloseHandle(process) };
    result
}

/// The executable's file name, such as `Code.exe`: the Windows counterpart of a bundle ID.
pub fn app_id(window: HWND) -> String {
    let pid = process_id(window);
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        if result.is_err() {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        path.rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

pub fn is_cloaked(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

pub fn outer_frame(window: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r).ok().map(|_| rect(r)) }
}

/// The frame DWM draws, falling back to the window rectangle.
pub fn visible_frame(window: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_ok()
    };
    if ok && r.right > r.left {
        Some(rect(r))
    } else {
        outer_frame(window)
    }
}

pub fn traits(window: HWND) -> WindowTraits {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let frame = visible_frame(window).unwrap_or_default();
        WindowTraits {
            class: class_name(window),
            title: title(window),
            style,
            ex_style,
            visible: IsWindowVisible(window).as_bool(),
            cloaked: is_cloaked(window),
            minimized: IsIconic(window).as_bool(),
            has_owner: owner(window).is_some(),
            width: frame.width,
            height: frame.height,
            own: {
                let pid = process_id(window);
                pid == GetCurrentProcessId() || (pid != 0 && pid == super::settings::child_pid())
            },
        }
    }
}

pub fn owner(window: HWND) -> Option<HWND> {
    unsafe {
        GetWindow(window, GW_OWNER)
            .ok()
            .filter(|owner| !owner.is_invalid())
    }
}

pub fn is_maximized(window: HWND) -> bool {
    unsafe { IsZoomed(window).as_bool() }
}

pub fn restore(window: HWND) {
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    }
}

/// Raise a prompt in its normal stacking band without moving, resizing or activating it.
pub fn raise_prompt(window: HWND) {
    unsafe {
        let _ = SetWindowPos(
            window,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
        );
    }
}

pub fn foreground() -> Option<WindowId> {
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then(|| id(window))
}

/// Raises an active floating window in the normal Z-order band without moving,
/// resizing, or activating it. Never lift it over a foreground dialog or security
/// prompt that may have appeared while the daemon was processing an earlier event.
pub fn raise_floating(window: WindowId) -> bool {
    if foreground().is_some_and(is_prompt) {
        return false;
    }
    let target = hwnd(window);
    unsafe {
        SetWindowPos(
            target,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
        )
        .is_ok()
    }
}

fn is_prompt(window: WindowId) -> bool {
    let window = hwnd(window);
    let ex_style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    is_dialog(&class_name(window), ex_style)
        || owner(window).is_some_and(|owner| unsafe { !IsWindowEnabled(owner).as_bool() })
        || is_system_prompt(&app_id(window))
}

/// Gives a window keyboard focus. Windows only lets the process that received the last
/// input do so, so a no-op mouse input is sent first when the plain call is refused.
pub fn focus(window: WindowId) -> bool {
    let current = foreground();
    if current == Some(window) {
        return true;
    }
    if current.is_some_and(is_prompt) {
        return false;
    }
    let target = hwnd(window);
    unsafe {
        if IsIconic(target).as_bool() {
            restore(target);
        }
        if SetForegroundWindow(target).as_bool() {
            return true;
        }
        if foreground().is_some_and(is_prompt) {
            return false;
        }
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: MOUSE_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(&[input], size_of::<INPUT>() as i32);
        SetForegroundWindow(target).as_bool()
    }
}

/// The outer rectangle that makes a window's visible frame land on `visible`.
fn outer_for(window: HWND, visible: Rect) -> Rect {
    match (outer_frame(window), visible_frame(window)) {
        (Some(outer), Some(shown)) => {
            let left = shown.x - outer.x;
            let top = shown.y - outer.y;
            let right = outer.right() - shown.right();
            let bottom = outer.bottom() - shown.bottom();
            if [left, top, right, bottom]
                .iter()
                .all(|m| (0.0..=32.0).contains(m))
            {
                return Rect::new(
                    visible.x - left,
                    visible.y - top,
                    visible.width + left + right,
                    visible.height + top + bottom,
                );
            }
            visible
        }
        _ => visible,
    }
}

/// Moves a batch of windows in one `DeferWindowPos` transaction; windows of hung
/// applications are moved asynchronously so they never block the rest.
pub fn apply_frames(frames: &[(WindowId, Rect, bool)]) {
    if frames.is_empty() {
        return;
    }
    let base = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    let mut deferred = Vec::new();
    for &(window, visible, resize) in frames {
        let target = hwnd(window);
        let outer = outer_for(target, visible).rounded();
        if outer_frame(target).is_some_and(|current| frame_unchanged(current, outer, resize)) {
            continue;
        }
        let flags = if resize { base } else { base | SWP_NOSIZE };
        if unsafe { IsHungAppWindow(target).as_bool() } {
            set_frame_async(target, outer, flags);
        } else {
            deferred.push((target, outer, flags));
        }
    }
    unsafe {
        if let Ok(mut batch) = BeginDeferWindowPos(deferred.len() as i32) {
            let mut ok = true;
            for &(target, outer, flags) in &deferred {
                match DeferWindowPos(
                    batch,
                    target,
                    None,
                    outer.x as i32,
                    outer.y as i32,
                    outer.width as i32,
                    outer.height as i32,
                    flags,
                ) {
                    Ok(next) => batch = next,
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && EndDeferWindowPos(batch).is_ok() {
                return;
            }
        }
        // A window refused the batch, such as one of an elevated process: one by one.
        for &(target, outer, flags) in &deferred {
            set_frame_async(target, outer, flags);
        }
    }
}

fn frame_unchanged(current: Rect, target: Rect, resize: bool) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= 1.0;
    close(current.x, target.x)
        && close(current.y, target.y)
        && (!resize || (close(current.width, target.width) && close(current.height, target.height)))
}

fn set_frame_async(target: HWND, outer: Rect, flags: SET_WINDOW_POS_FLAGS) {
    unsafe {
        let _ = SetWindowPos(
            target,
            None,
            outer.x as i32,
            outer.y as i32,
            outer.width as i32,
            outer.height as i32,
            flags | SWP_ASYNCWINDOWPOS,
        );
    }
}

pub fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok().map(|_| (point.x, point.y)) }
}

pub fn set_cursor(x: f64, y: f64) {
    unsafe {
        let _ = SetCursorPos(x as i32, y as i32);
    }
}

/// The top-level window under the pointer.
pub fn window_under_cursor() -> Option<WindowId> {
    let (x, y) = cursor()?;
    unsafe {
        let window = WindowFromPoint(POINT { x, y });
        if window.is_invalid() {
            return None;
        }
        let root = GetAncestor(window, GA_ROOT);
        (!root.is_invalid()).then(|| id(root))
    }
}

/// Top-level windows in Z order, front to back.
pub fn top_level_windows() -> Vec<WindowId> {
    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
        let windows = &mut *(data.0 as *mut Vec<WindowId>);
        windows.push(id(window));
        BOOL(1)
    }
    let mut windows: Vec<WindowId> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM(&mut windows as *mut Vec<WindowId> as isize),
        );
    }
    windows
}

pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let monitors = &mut *(data.0 as *mut Vec<HMONITOR>);
        monitors.push(monitor);
        BOOL(1)
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut handles as *mut Vec<HMONITOR> as isize),
        );
    }
    handles
        .into_iter()
        .filter_map(|monitor| unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(
                monitor,
                &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
            )
            .as_bool()
            {
                return None;
            }
            let device = String::from_utf16_lossy(&info.szDevice)
                .trim_end_matches('\0')
                .to_string();
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            Some(MonitorInfo {
                id: device.clone(),
                name: device.trim_start_matches(r"\\.\").to_string(),
                frame: rect(info.monitorInfo.rcMonitor),
                work_area: rect(info.monitorInfo.rcWork),
                scale: dpi_x.max(96) as f64 / 96.0,
                primary: info.monitorInfo.dwFlags & 1 != 0,
            })
        })
        .collect()
}

/// The primary display's refresh rate in hertz, 60 when unknown.
pub fn refresh_rate() -> f64 {
    use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, VREFRESH};
    unsafe {
        let dc = GetDC(None);
        let rate = GetDeviceCaps(Some(dc), VREFRESH);
        ReleaseDC(None, dc);
        if rate > 1 {
            rate as f64
        } else {
            60.0
        }
    }
}

pub fn message_box(text: &str, title: &str, style: MESSAGEBOX_STYLE) {
    let (text, title) = (wide(text), wide(title));
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style);
    }
}
