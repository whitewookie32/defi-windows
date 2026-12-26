//! Lightweight native Win32 borderless overlay for the Window Rail.
//! Geometry, item ordering, and hit-testing live in [`crate::rail`].

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE,
    DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, HDC, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, LoadCursorW, PostMessageW, RegisterClassW, SetWindowPos,
    ShowWindow, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// `winuser.h`: lives in `Win32_UI_Controls` in `windows` 0.62, which is not enabled.
const WM_MOUSELEAVE: u32 = 0x02A3;

use super::win::wide;
use super::{MAIN_WINDOW, WM_APP_RAIL};
use crate::geometry::Rect;
use crate::layout::WindowId;
use crate::rail::{build_rail, hit_test, RailEdge, RailItemKind, RailView};
use crate::state::State;

const RAIL_CLASS: PCWSTR = w!("DefiWindowRail");

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const COLOR_BG: COLORREF = rgb(16, 20, 32);
const COLOR_BORDER: COLORREF = rgb(56, 68, 102);
const COLOR_ACCENT: COLORREF = rgb(64, 132, 255);
const COLOR_FOCUSED_BG: COLORREF = rgb(36, 60, 128);
const COLOR_HOVER_BG: COLORREF = rgb(30, 42, 68);
const COLOR_MINIMIZED_BG: COLORREF = rgb(20, 24, 36);
const COLOR_VISIBLE_BADGE: COLORREF = rgb(42, 107, 255);
const COLOR_PARKED_BADGE: COLORREF = rgb(160, 112, 42);
const COLOR_FLOATING_BADGE: COLORREF = rgb(90, 120, 230);
const COLOR_MINIMIZED_BADGE: COLORREF = rgb(54, 62, 86);
const COLOR_TEXT: COLORREF = rgb(226, 232, 255);
const COLOR_MUTED: COLORREF = rgb(150, 160, 190);
const COLOR_MINIMIZED_TEXT: COLORREF = rgb(125, 135, 160);
const COLOR_SEPARATOR: COLORREF = rgb(60, 72, 100);
const COLOR_PARKED_MARKER: COLORREF = rgb(218, 165, 68);

pub enum RailAction {
    Hover { rail_id: u64, expanded: bool },
    Click { rail_id: u64, window: Option<WindowId> },
}

#[derive(Clone)]
struct CachedRail {
    rail_id: u64,
    view: RailView,
    scale: f64,
    hovered_item: Option<usize>,
    tracking_leave: bool,
    expand_requested: bool,
}

struct MonitorRail {
    id: u64,
    hwnd: HWND,
    expanded: bool,
    visible: bool,
    last_frame: Option<Rect>,
    last_view: Option<RailView>,
}

/// Manages one native Win32 Window Rail overlay HWND per connected monitor.
pub struct RailOverlays {
    overlays: HashMap<String, MonitorRail>,
}

thread_local! {
    static CLASS_REGISTERED: Cell<bool> = const { Cell::new(false) };
    static NEXT_RAIL_ID: Cell<u64> = const { Cell::new(1) };
    static RAIL_NOTIFY_PENDING: Cell<bool> = const { Cell::new(false) };
    static RAIL_CACHE: RefCell<HashMap<isize, CachedRail>> = RefCell::new(HashMap::new());
    static RAIL_ACTIONS: RefCell<VecDeque<RailAction>> = const { RefCell::new(VecDeque::new()) };
}

pub fn drain_actions() -> Vec<RailAction> {
    RAIL_NOTIFY_PENDING.with(|pending| pending.set(false));
    RAIL_ACTIONS.with(|actions| actions.borrow_mut().drain(..).collect())
}

fn queue_action(action: RailAction) {
    RAIL_ACTIONS.with(|actions| {
        actions.borrow_mut().push_back(action);
    });
    if !RAIL_NOTIFY_PENDING.with(Cell::get) {
        let main = HWND(MAIN_WINDOW.with(Cell::get) as *mut std::ffi::c_void);
        if !main.is_invalid() {
            unsafe {
                if PostMessageW(Some(main), WM_APP_RAIL, WPARAM(0), LPARAM(0)).is_ok() {
                    RAIL_NOTIFY_PENDING.with(|pending| pending.set(true));
                }
            }
        }
    }
}

impl RailOverlays {
    pub fn new() -> Self {
        Self { overlays: HashMap::new() }
    }

    pub fn set_expanded(&mut self, rail_id: u64, expanded: bool) -> bool {
        let Some(entry) = self.overlays.values_mut().find(|r| r.id == rail_id) else {
            return false;
        };
        if entry.expanded == expanded {
            return false;
        }
        entry.expanded = expanded;
        true
    }

    pub fn sync(&mut self, state: &State, paused: bool) {
        if paused || !state.config.rail.enabled || state.monitors.is_empty() {
            self.hide_all();
            return;
        }

        let live_ids: Vec<String> = state.monitors.iter().map(|m| m.info.id.clone()).collect();
        let stale: Vec<String> = self.overlays.keys().filter(|id| !live_ids.contains(id)).cloned().collect();
        for id in stale {
            if let Some(entry) = self.overlays.remove(&id) {
                destroy_overlay(entry.hwnd);
            }
        }

        for (index, monitor) in state.monitors.iter().enumerate() {
            let id = monitor.info.id.clone();
            if !self.overlays.contains_key(&id) {
                let Some(hwnd) = create_overlay() else { continue };
                let rail_id = NEXT_RAIL_ID.with(|next| {
                    let id = next.get();
                    next.set(id + 1);
                    id
                });
                self.overlays.insert(
                    id.clone(),
                    MonitorRail { id: rail_id, hwnd, expanded: false, visible: false, last_frame: None, last_view: None },
                );
            }
            let Some(entry) = self.overlays.get_mut(&id) else { continue };
            let Some(view) = build_rail(state, index, entry.expanded) else {
                hide_overlay(entry);
                continue;
            };
            let frame = view.frame.rounded();
            let frame_changed = entry.last_frame != Some(frame);
            let view_changed = entry.last_view.as_ref() != Some(&view);
            let was_hidden = !entry.visible;
            let key = entry.hwnd.0 as isize;
            let scale = monitor.info.scale.max(0.5);

            RAIL_CACHE.with(|cache| {
                let mut map = cache.borrow_mut();
                let prev = map.get(&key);
                let keep_tracking = prev.is_some_and(|p| p.tracking_leave && view.expanded);
                let hovered_item = if view.expanded {
                    prev.and_then(|p| p.hovered_item).filter(|&i| i < view.items.len())
                } else {
                    None
                };
                map.insert(
                    key,
                    CachedRail {
                        rail_id: entry.id,
                        view: view.clone(),
                        scale,
                        hovered_item,
                        tracking_leave: keep_tracking,
                        expand_requested: view.expanded,
                    },
                );
            });

            if frame_changed || was_hidden {
                unsafe {
                    let _ = SetWindowPos(
                        entry.hwnd,
                        Some(HWND_TOPMOST),
                        frame.x as i32,
                        frame.y as i32,
                        frame.width.max(1.0) as i32,
                        frame.height.max(1.0) as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                entry.last_frame = Some(frame);
                entry.visible = true;
            }
            if view_changed || frame_changed || was_hidden {
                entry.last_view = Some(view);
                unsafe {
                    let _ = InvalidateRect(Some(entry.hwnd), None, false);
                }
            }
        }
    }

    fn hide_all(&mut self) {
        for entry in self.overlays.values_mut() {
            hide_overlay(entry);
        }
    }

    pub fn destroy(&mut self) {
        for (_, entry) in self.overlays.drain() {
            destroy_overlay(entry.hwnd);
        }
        RAIL_ACTIONS.with(|actions| actions.borrow_mut().clear());
        RAIL_NOTIFY_PENDING.with(|pending| pending.set(false));
    }
}

impl Drop for RailOverlays {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn hide_overlay(entry: &mut MonitorRail) {
    entry.expanded = false;
    entry.last_view = None;
    entry.last_frame = None;
    let key = entry.hwnd.0 as isize;
    RAIL_CACHE.with(|cache| {
        if let Some(cached) = cache.borrow_mut().get_mut(&key) {
            cached.view.expanded = false;
            cached.view.items.clear();
            cached.hovered_item = None;
            cached.tracking_leave = false;
            cached.expand_requested = false;
        }
    });
    if entry.visible {
        unsafe {
            let _ = ShowWindow(entry.hwnd, SW_HIDE);
        }
        entry.visible = false;
    }
}

fn destroy_overlay(hwnd: HWND) {
    let key = hwnd.0 as isize;
    RAIL_CACHE.with(|cache| {
        cache.borrow_mut().remove(&key);
    });
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn create_overlay() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let registered_ok = CLASS_REGISTERED.with(|registered| {
            if registered.get() {
                return true;
            }
            let class = WNDCLASSW {
                lpfnWndProc: Some(rail_wnd_proc),
                hInstance: instance.into(),
                lpszClassName: RAIL_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS {
                registered.set(true);
                true
            } else {
                crate::logging::line(&format!("window rail class registration failed: {:?}", GetLastError()));
                false
            }
        });
        if !registered_ok {
            return None;
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            RAIL_CLASS,
            w!("Defi Window Rail"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

fn cursor_screen_pos(lparam: LPARAM, view_frame: Rect) -> (f64, f64) {
    let origin = view_frame.rounded();
    let x = (lparam.0 & 0xFFFF) as i16 as f64;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f64;
    (origin.x + x + 0.5, origin.y + y + 0.5)
}

fn utf16_text(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

unsafe extern "system" fn rail_wnd_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let key = hwnd.0 as isize;
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let mut need_track = false;
            let mut request_expand = false;
            let mut hover_changed = false;
            let mut rail_id = 0;
            RAIL_CACHE.with(|cache| {
                let mut map = cache.borrow_mut();
                let Some(cached) = map.get_mut(&key) else { return };
                rail_id = cached.rail_id;
                if !cached.tracking_leave {
                    cached.tracking_leave = true;
                    need_track = true;
                }
                if !cached.view.expanded {
                    if !cached.expand_requested {
                        cached.expand_requested = true;
                        request_expand = true;
                    }
                    return;
                }
                let (sx, sy) = cursor_screen_pos(lparam, cached.view.frame);
                let next = cached.view.items.iter().position(|item| item.rect.contains_point(sx, sy));
                if next != cached.hovered_item {
                    cached.hovered_item = next;
                    hover_changed = true;
                }
            });
            if need_track {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut event).is_err() {
                    RAIL_CACHE.with(|cache| {
                        if let Some(cached) = cache.borrow_mut().get_mut(&key) {
                            cached.tracking_leave = false;
                            cached.expand_requested = false;
                        }
                    });
                    request_expand = false;
                    crate::logging::line("window rail TrackMouseEvent failed");
                }
            }
            if request_expand && rail_id != 0 {
                queue_action(RailAction::Hover { rail_id, expanded: true });
            } else if hover_changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut request_collapse = false;
            let mut hover_changed = false;
            let mut rail_id = 0;
            RAIL_CACHE.with(|cache| {
                let mut map = cache.borrow_mut();
                let Some(cached) = map.get_mut(&key) else { return };
                rail_id = cached.rail_id;
                cached.tracking_leave = false;
                cached.expand_requested = false;
                if cached.hovered_item.take().is_some() {
                    hover_changed = true;
                }
                if cached.view.expanded {
                    request_collapse = true;
                }
            });
            if request_collapse && rail_id != 0 {
                queue_action(RailAction::Hover { rail_id, expanded: false });
            } else if hover_changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let hit = RAIL_CACHE.with(|cache| {
                let mut map = cache.borrow_mut();
                let cached = map.get_mut(&key)?;
                cached.tracking_leave = false;
                cached.expand_requested = false;
                cached.hovered_item = None;
                let (sx, sy) = cursor_screen_pos(lparam, cached.view.frame);
                Some((cached.rail_id, hit_test(&cached.view, sx, sy)))
            });
            if let Some((rail_id, window)) = hit {
                queue_action(RailAction::Click { rail_id, window });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let snapshot = RAIL_CACHE.with(|cache| cache.borrow().get(&key).cloned());
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                if let Some(cached) = snapshot {
                    paint(hdc, &cached);
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            RAIL_CACHE.with(|cache| {
                cache.borrow_mut().remove(&key);
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn paint(hdc: HDC, cached: &CachedRail) {
    let view = &cached.view;
    let scale = cached.scale;
    let origin = view.frame.rounded();
    let width = origin.width.max(1.0) as i32;
    let height = origin.height.max(1.0) as i32;

    let bg_brush = CreateSolidBrush(COLOR_BG);
    let full = RECT { left: 0, top: 0, right: width, bottom: height };
    FillRect(hdc, &full, bg_brush);
    let _ = DeleteObject(HGDIOBJ(bg_brush.0));

    if !view.expanded {
        let pad_y = (8.0 * scale).round() as i32;
        let pill_w = ((3.0 * scale).round() as i32).max(2);
        let left = match view.edge {
            RailEdge::Left => 1,
            RailEdge::Right => (width - pill_w - 1).max(0),
        };
        let pill_brush = CreateSolidBrush(COLOR_ACCENT);
        let pill_pen = CreatePen(PS_SOLID, 1, COLOR_ACCENT);
        let old_brush = SelectObject(hdc, HGDIOBJ(pill_brush.0));
        let old_pen = SelectObject(hdc, HGDIOBJ(pill_pen.0));
        let _ = RoundRect(hdc, left, pad_y, left + pill_w, (height - pad_y).max(pad_y + 2), pill_w, pill_w);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(pill_pen.0));
        let _ = DeleteObject(HGDIOBJ(pill_brush.0));
        return;
    }

    let font_h = -((12.0 * scale).round() as i32).max(10);
    let badge_h = -((10.0 * scale).round() as i32).max(9);
    let face = wide("Segoe UI");
    let text_font = CreateFontW(
        font_h,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(face.as_ptr()),
    );
    let badge_font = CreateFontW(
        badge_h,
        0,
        0,
        0,
        FW_BOLD.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(face.as_ptr()),
    );
    SetBkMode(hdc, TRANSPARENT);
    let old_font = SelectObject(hdc, HGDIOBJ(text_font.0));

    if view.items.is_empty() {
        SetTextColor(hdc, COLOR_MUTED);
        let mut rect = full;
        let mut text = utf16_text("No windows");
        DrawTextW(hdc, &mut text, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    } else {
        let pad_x = (8.0 * scale).round() as i32;
        let badge_w = (24.0 * scale).round() as i32;
        let badge_box_h = (20.0 * scale).round() as i32;
        let bar_w = ((3.0 * scale).round() as i32).max(2);
        let gap = (8.0 * scale).round() as i32;

        for (index, item) in view.items.iter().enumerate() {
            let local = Rect::new(item.rect.x - origin.x, item.rect.y - origin.y, item.rect.width, item.rect.height).rounded();
            let row = RECT {
                left: local.x as i32,
                top: local.y as i32,
                right: local.right() as i32,
                bottom: local.bottom() as i32,
            };
            let hovered = cached.hovered_item == Some(index);
            let row_bg = match item.kind {
                RailItemKind::Focused => COLOR_FOCUSED_BG,
                _ if hovered => COLOR_HOVER_BG,
                RailItemKind::Minimized => COLOR_MINIMIZED_BG,
                _ => COLOR_BG,
            };
            if row_bg != COLOR_BG {
                let brush = CreateSolidBrush(row_bg);
                FillRect(hdc, &row, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
            }

            if item.kind == RailItemKind::Focused {
                let bar = RECT { left: row.left, top: row.top + 4, right: row.left + bar_w, bottom: row.bottom - 4 };
                let brush = CreateSolidBrush(COLOR_ACCENT);
                FillRect(hdc, &bar, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
            } else if item.kind == RailItemKind::Parked {
                let bar = RECT { left: row.right - bar_w, top: row.top + 6, right: row.right, bottom: row.bottom - 6 };
                let brush = CreateSolidBrush(COLOR_PARKED_MARKER);
                FillRect(hdc, &bar, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
            }

            let badge_color = match item.kind {
                RailItemKind::Focused => COLOR_ACCENT,
                RailItemKind::Visible => COLOR_VISIBLE_BADGE,
                RailItemKind::Parked => COLOR_PARKED_BADGE,
                RailItemKind::Floating => COLOR_FLOATING_BADGE,
                RailItemKind::Minimized => COLOR_MINIMIZED_BADGE,
            };
            let badge_top = row.top + ((row.bottom - row.top) - badge_box_h) / 2;
            let mut badge_rect =
                RECT { left: row.left + pad_x, top: badge_top, right: row.left + pad_x + badge_w, bottom: badge_top + badge_box_h };
            let badge_brush = CreateSolidBrush(badge_color);
            let badge_pen = CreatePen(PS_SOLID, 1, badge_color);
            let old_brush = SelectObject(hdc, HGDIOBJ(badge_brush.0));
            let old_pen = SelectObject(hdc, HGDIOBJ(badge_pen.0));
            let radius = (5.0 * scale).round() as i32;
            let _ = RoundRect(hdc, badge_rect.left, badge_rect.top, badge_rect.right, badge_rect.bottom, radius, radius);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            let _ = DeleteObject(HGDIOBJ(badge_pen.0));
            let _ = DeleteObject(HGDIOBJ(badge_brush.0));

            SelectObject(hdc, HGDIOBJ(badge_font.0));
            SetTextColor(hdc, if item.kind == RailItemKind::Minimized { COLOR_MUTED } else { COLOR_TEXT });
            let mut badge_text = utf16_text(&item.badge);
            DrawTextW(hdc, &mut badge_text, &mut badge_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            SelectObject(hdc, HGDIOBJ(text_font.0));
            SetTextColor(
                hdc,
                match item.kind {
                    RailItemKind::Focused => COLOR_TEXT,
                    RailItemKind::Minimized => COLOR_MINIMIZED_TEXT,
                    RailItemKind::Parked => COLOR_MUTED,
                    _ => COLOR_TEXT,
                },
            );
            let mut label_rect = RECT {
                left: badge_rect.right + gap,
                top: row.top,
                right: row.right - pad_x,
                bottom: row.bottom,
            };
            let mut label = utf16_text(&item.label);
            DrawTextW(hdc, &mut label, &mut label_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }

        if let Some(sep_y) = view.minimized_separator_y {
            let y = (sep_y - origin.y).round() as i32;
            let pen = CreatePen(PS_SOLID, 1, COLOR_SEPARATOR);
            let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
            let _ = MoveToEx(hdc, pad_x, y, None);
            let _ = LineTo(hdc, width - pad_x, y);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(HGDIOBJ(pen.0));
        }
    }

    SelectObject(hdc, old_font);
    let _ = DeleteObject(HGDIOBJ(badge_font.0));
    let _ = DeleteObject(HGDIOBJ(text_font.0));

    let border_pen = CreatePen(PS_SOLID, 1, COLOR_BORDER);
    let old_pen = SelectObject(hdc, HGDIOBJ(border_pen.0));
    let null_brush = windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::NULL_BRUSH);
    let old_brush = SelectObject(hdc, null_brush);
    let _ = RoundRect(hdc, 0, 0, width, height, 0, 0);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(HGDIOBJ(border_pen.0));
}
