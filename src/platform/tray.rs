//! The notification-area icon: the Windows counterpart of Defi's menu bar item, with
//! the workspace in its tooltip and a menu to pause, reload, and quit.

use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::win::wide;

pub const MENU_PAUSE: usize = 1;
pub const MENU_RELOAD: usize = 2;
pub const MENU_OPEN_CONFIG: usize = 3;
pub const MENU_SHORTCUTS: usize = 4;
pub const MENU_OPEN_LOG: usize = 5;
pub const MENU_QUIT: usize = 6;
pub const MENU_SETTINGS: usize = 7;
pub const MENU_NEXT_WINDOW: usize = 8;
pub const MENU_PREVIOUS_WINDOW: usize = 9;
pub const MENU_TOGGLE_FLOATING: usize = 10;
pub const MENU_TOGGLE_FLOAT_APP: usize = 11;
/// Entries of the window list count up from here.
pub const MENU_WINDOW: usize = 1000;

const ICON_SIZE: usize = 32;

pub struct Tray {
    window: HWND,
    callback: u32,
    icon: HICON,
    tooltip: String,
}

fn copy_into(target: &mut [u16], text: &str) {
    let encoded: Vec<u16> = text.encode_utf16().take(target.len() - 1).collect();
    target[..encoded.len()].copy_from_slice(&encoded);
    target[encoded.len()] = 0;
}

impl Tray {
    pub fn new(window: HWND, callback: u32) -> Tray {
        let icon = load_icon().unwrap_or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() });
        let tray = Tray { window, callback, icon, tooltip: "Defi".into() };
        tray.add();
        tray
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: self.callback,
            hIcon: self.icon,
            ..Default::default()
        };
        copy_into(&mut data.szTip, &self.tooltip);
        data
    }

    /// Also called when Explorer restarts and the notification area is rebuilt.
    pub fn add(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &self.data());
        }
    }

    pub fn remove(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
        }
    }

    pub fn set_tooltip(&mut self, text: &str) {
        if self.tooltip == text {
            return;
        }
        self.tooltip = text.to_string();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data());
        }
    }

    pub fn notify(&self, title: &str, text: &str, warning: bool) {
        let mut data = self.data();
        data.uFlags |= NIF_INFO;
        copy_into(&mut data.szInfo, text);
        copy_into(&mut data.szInfoTitle, title);
        data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}

/// The main menu, for a right click: status, floating actions, settings, pause and quit.
pub fn show_menu(window: HWND, status: &str, paused: bool, app_id: Option<&str>, always_float: bool) -> usize {
    let mut items = vec![
        (MF_STRING | MF_GRAYED, 0, format!("Defi - {status}")),
        (MF_SEPARATOR, 0, String::new()),
        (MF_STRING, MENU_TOGGLE_FLOATING, "Float / Tile focused window".into()),
    ];
    if let Some(app_id) = app_id.filter(|id| !id.is_empty()) {
        items.push((MF_STRING | if always_float { MF_CHECKED } else { MF_UNCHECKED }, MENU_TOGGLE_FLOAT_APP, format!("Always float {app_id}")));
    } else {
        items.push((MF_STRING | MF_GRAYED, 0, "Always float focused app".into()));
    }
    items.extend([
        (MF_STRING, MENU_SETTINGS, "Settings...".into()),
        (MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED }, MENU_PAUSE, "Pause".into()),
        (MF_STRING, MENU_RELOAD, "Reload config".into()),
        (MF_STRING, MENU_OPEN_CONFIG, "Open config file".into()),
        (MF_STRING, MENU_SHORTCUTS, "Shortcuts".into()),
        (MF_STRING, MENU_OPEN_LOG, "Open log".into()),
        (MF_SEPARATOR, 0, String::new()),
        (MF_STRING, MENU_QUIT, "Quit".into()),
    ]);
    popup(window, &items)
}

/// The window list, for a left click: every window of the focused desktop, the
/// focused one checked; choosing one brings it into view and focuses it.
pub fn show_window_menu(window: HWND, desktop: &str, entries: &[(String, bool)]) -> usize {
    let mut items = vec![(MF_STRING | MF_GRAYED, 0, format!("Windows on {desktop}")), (MF_SEPARATOR, 0, String::new())];
    if entries.is_empty() {
        items.push((MF_STRING | MF_GRAYED, 0, "No windows".into()));
    }
    for (index, (label, focused)) in entries.iter().enumerate() {
        // `&` marks a mnemonic in menus.
        let label = label.replace('&', "&&");
        items.push((MF_STRING | if *focused { MF_CHECKED } else { MF_UNCHECKED }, MENU_WINDOW + index, label));
    }
    let more = if entries.len() > 1 { MF_STRING } else { MF_STRING | MF_GRAYED };
    items.push((MF_SEPARATOR, 0, String::new()));
    items.push((more, MENU_NEXT_WINDOW, "Next window".into()));
    items.push((more, MENU_PREVIOUS_WINDOW, "Previous window".into()));
    popup(window, &items)
}

/// Shows a menu at the pointer and returns the chosen item.
fn popup(window: HWND, items: &[(MENU_ITEM_FLAGS, usize, String)]) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let labels: Vec<Vec<u16>> = items.iter().map(|(_, _, label)| wide(label)).collect();
        for ((flags, item, _), label) in items.iter().zip(&labels) {
            let _ = AppendMenuW(menu, *flags, *item, PCWSTR(label.as_ptr()));
        }
        let mut point = Default::default();
        let _ = GetCursorPos(&mut point);
        // The menu closes on an outside click only while its owner is foreground.
        let _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            None,
            window,
            None,
        );
        let _ = PostMessageW(Some(window), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    }
}

/// The drawn Defi icon at 32 pixels.
fn load_icon() -> Option<HICON> {
    let rgba = crate::preview::icon_pixels(ICON_SIZE);
    // Icons store blue, green, red, alpha.
    let bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let mask = vec![0u8; ICON_SIZE * ICON_SIZE / 8];
    unsafe { CreateIcon(None, ICON_SIZE as i32, ICON_SIZE as i32, 1, 32, mask.as_ptr(), bgra.as_ptr()).ok() }
}
