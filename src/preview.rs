//! A software picture of the layout: the monitor, its windows as the strip places them,
//! the strip map, and the status the tray shows. Used by `--screenshot` on every OS, so
//! the layout can be checked without a Windows desktop.

use std::path::Path;

use crate::geometry::Rect;
use crate::layout::{FocusLayer, WindowId};
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color(r, g, b, 255)
    }

    /// `#AARRGGBB`, as in `[decorations.borders]`.
    pub fn from_argb(value: u32) -> Color {
        Color((value >> 16) as u8, (value >> 8) as u8, value as u8, (value >> 24) as u8)
    }
}

const BACKGROUND_TOP: Color = Color::rgb(11, 15, 30);
const BACKGROUND_BOTTOM: Color = Color::rgb(20, 34, 78);
const TASKBAR: Color = Color::rgb(24, 26, 36);
const WINDOW_BODY: Color = Color::rgb(30, 34, 48);
const WINDOW_TEXT: Color = Color::rgb(70, 78, 102);
const LABEL: Color = Color::rgb(226, 232, 255);
const MUTED: Color = Color::rgb(140, 150, 180);
/// Title bar tints, from the original icon's blues.
const ACCENTS: [Color; 6] = [
    Color::rgb(42, 107, 255),
    Color::rgb(27, 79, 216),
    Color::rgb(64, 132, 255),
    Color::rgb(36, 60, 160),
    Color::rgb(90, 120, 230),
    Color::rgb(50, 96, 200),
];

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        Canvas { width, height, pixels: vec![0; width * height * 4] }
    }

    fn blend(&mut self, x: i64, y: i64, color: Color) {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        let index = (y as usize * self.width + x as usize) * 4;
        let alpha = color.3 as u32;
        let mix = |old: u8, new: u8| ((old as u32 * (255 - alpha) + new as u32 * alpha) / 255) as u8;
        self.pixels[index] = mix(self.pixels[index], color.0);
        self.pixels[index + 1] = mix(self.pixels[index + 1], color.1);
        self.pixels[index + 2] = mix(self.pixels[index + 2], color.2);
        self.pixels[index + 3] = 255;
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        let x0 = rect.x.round().max(0.0) as i64;
        let y0 = rect.y.round().max(0.0) as i64;
        let x1 = rect.right().round().min(self.width as f64) as i64;
        let y1 = rect.bottom().round().min(self.height as f64) as i64;
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, color);
            }
        }
    }

    pub fn stroke(&mut self, rect: Rect, thickness: f64, color: Color) {
        let t = thickness;
        self.fill(Rect::new(rect.x, rect.y, rect.width, t), color);
        self.fill(Rect::new(rect.x, rect.bottom() - t, rect.width, t), color);
        self.fill(Rect::new(rect.x, rect.y + t, t, rect.height - 2.0 * t), color);
        self.fill(Rect::new(rect.right() - t, rect.y + t, t, rect.height - 2.0 * t), color);
    }

    pub fn fill_rounded(&mut self, rect: Rect, radius: f64, color: Color) {
        let rows = rect.height.round().max(0.0) as usize;
        for row in 0..rows {
            let center = row as f64 + 0.5;
            let from_edge = center.min(rect.height - center);
            let inset = if from_edge < radius {
                let dy = radius - from_edge;
                radius - (radius * radius - dy * dy).max(0.0).sqrt()
            } else {
                0.0
            };
            self.fill(Rect::new(rect.x + inset, rect.y + row as f64, rect.width - 2.0 * inset, 1.0), color);
        }
    }

    /// Draws RGBA pixels of a `size` × `size` image at (x, y), blending by alpha.
    pub fn blit(&mut self, x: f64, y: f64, size: usize, pixels: &[u8]) {
        for row in 0..size {
            for column in 0..size {
                let i = (row * size + column) * 4;
                let color = Color(pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]);
                if color.3 > 0 {
                    self.blend(x as i64 + column as i64, y as i64 + row as i64, color);
                }
            }
        }
    }

    pub fn vertical_gradient(&mut self, top: Color, bottom: Color) {
        for y in 0..self.height {
            let t = y as f64 / self.height.max(1) as f64;
            let lerp = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t) as u8;
            let color = Color::rgb(lerp(top.0, bottom.0), lerp(top.1, bottom.1), lerp(top.2, bottom.2));
            self.fill(Rect::new(0.0, y as f64, self.width as f64, 1.0), color);
        }
    }

    /// Text in a 5x7 pixel font, `scale` pixels per font pixel. Returns the width drawn.
    pub fn text(&mut self, x: f64, y: f64, scale: f64, text: &str, color: Color) -> f64 {
        let mut cursor = x;
        for c in text.chars() {
            if let Some(rows) = glyph(c.to_ascii_uppercase()) {
                for (row, bits) in rows.iter().enumerate() {
                    for column in 0..5 {
                        if bits & (0x10 >> column) != 0 {
                            self.fill(Rect::new(cursor + column as f64 * scale, y + row as f64 * scale, scale, scale), color);
                        }
                    }
                }
            }
            cursor += 6.0 * scale;
        }
        cursor - x
    }

    pub fn text_width(text: &str, scale: f64) -> f64 {
        text.chars().count() as f64 * 6.0 * scale
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let file = std::fs::File::create(path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.pixels).map_err(|e| e.to_string())
    }

    /// How many pixels differ from the colour at the top left of `rect`, for checks.
    pub fn distinct_pixels(&self, rect: Rect) -> usize {
        let at = |x: usize, y: usize| {
            let i = (y * self.width + x) * 4;
            (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2])
        };
        let (x0, y0) = (rect.x.max(0.0) as usize, rect.y.max(0.0) as usize);
        let x1 = (rect.right() as usize).min(self.width);
        let y1 = (rect.bottom() as usize).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return 0;
        }
        let base = at(x0, y0);
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| at(x, y) != base).count()
    }
}

/// The tray icon, drawn rather than copied: three overlapping columns on a dark
/// rounded tile, a scrolling strip as in the original's icon. RGBA, `size` × `size`.
pub fn icon_pixels(size: usize) -> Vec<u8> {
    let mut canvas = Canvas::new(size, size);
    let s = size as f64 / 32.0;
    canvas.fill_rounded(Rect::new(0.0, 0.0, 32.0 * s, 32.0 * s), 7.0 * s, BACKGROUND_TOP);
    let cards = [Color::rgb(30, 62, 150), Color::rgb(42, 100, 230), Color::rgb(70, 140, 255)];
    for (i, color) in cards.iter().enumerate() {
        let card = Rect::new((4.0 + 7.5 * i as f64) * s, (7.0 + i as f64) * s, 9.0 * s, (18.0 - i as f64) * s);
        canvas.fill_rounded(Rect::new(card.x - s, card.y - s, card.width + 2.0 * s, card.height + 2.0 * s), 3.0 * s, BACKGROUND_TOP);
        canvas.fill_rounded(card, 2.5 * s, *color);
    }
    canvas.pixels
}

/// Width of the workspace chips and strip map at the left of the taskbar.
pub const HUD_WIDTH: f64 = 900.0;

/// Draws the focused monitor with every window at `frames` (window, frame) and the
/// state's selection, strip map and status.
pub fn render(state: &State, frames: &[(WindowId, Rect)]) -> Canvas {
    let mi = state.focused_monitor;
    let monitor = &state.monitors[mi];
    let origin = monitor.info.frame;
    let mut canvas = Canvas::new(origin.width as usize, origin.height as usize);
    canvas.vertical_gradient(BACKGROUND_TOP, BACKGROUND_BOTTOM);
    let local = |r: Rect| Rect::new(r.x - origin.x, r.y - origin.y, r.width, r.height);

    let ws = state.active_workspace(mi);
    let selected = ws.selected_window();
    let borders = &state.config.decorations.borders;
    let active_border = crate::config::parse_border_color(&borders.color).map(Color::from_argb).unwrap_or(Color::rgb(192, 153, 255));
    let inactive_border =
        crate::config::parse_border_color(&borders.inactive_color).map(Color::from_argb).unwrap_or(Color(192, 153, 255, 102));
    let scale = monitor.info.scale;

    let mut order: Vec<(WindowId, Rect)> = frames.iter().copied().filter(|(id, _)| ws.contains(*id)).collect();
    // Floating windows draw above tiled ones, the selection last.
    order.sort_by_key(|(id, _)| (ws.floating.contains(id), Some(*id) == selected));
    for (window, frame) in order {
        let rect = local(frame);
        let index = state.windows.get(&window).map(|w| w.id as usize).unwrap_or(0);
        let accent = ACCENTS[index % ACCENTS.len()];
        let is_selected = Some(window) == selected;
        if borders.enabled && (is_selected || borders.inactive_enabled) {
            let width = borders.width * scale;
            let color = if is_selected { active_border } else { inactive_border };
            let outer = if borders.placement == "outside" {
                Rect::new(rect.x - width, rect.y - width, rect.width + 2.0 * width, rect.height + 2.0 * width)
            } else {
                rect
            };
            canvas.stroke(outer, width, color);
        }
        canvas.fill(rect, WINDOW_BODY);
        let title_height = (30.0 * scale).min(rect.height);
        canvas.fill(Rect::new(rect.x, rect.y, rect.width, title_height), accent);
        let title = state.windows.get(&window).map(|w| w.title.clone()).unwrap_or_default();
        canvas.text(rect.x + 10.0, rect.y + (title_height - 14.0) / 2.0, 2.0, &title, LABEL);
        // Placeholder content lines.
        let mut y = rect.y + title_height + 18.0;
        let mut line = 0;
        while y + 10.0 < rect.bottom() - 10.0 {
            let fraction = [0.82, 0.64, 0.74, 0.4, 0.9, 0.56][line % 6];
            canvas.fill(Rect::new(rect.x + 16.0, y, (rect.width - 32.0).max(0.0) * fraction, 8.0), WINDOW_TEXT);
            y += 22.0;
            line += 1;
        }
    }

    if let Some(rail) = crate::rail::build_rail(state, mi, false) {
        let rect = local(rail.frame);
        canvas.fill(rect, Color(16, 20, 32, 220));
        let strip_w = (3.0 * scale).max(2.0);
        let strip_x = match rail.edge {
            crate::rail::RailEdge::Left => rect.x,
            crate::rail::RailEdge::Right => rect.right() - strip_w,
        };
        let strip_y = rect.y + 8.0 * scale;
        let strip_h = (rect.height - 16.0 * scale).max(1.0);
        canvas.fill(Rect::new(strip_x, strip_y, strip_w, strip_h), ACCENTS[2]);
    }

    // Taskbar with the tray icon and its tooltip text.
    let work = local(monitor.info.work_area);
    let taskbar = Rect::new(0.0, work.bottom(), canvas.width as f64, canvas.height as f64 - work.bottom());
    if taskbar.height > 0.0 {
        canvas.fill(taskbar, TASKBAR);
        let icon = Rect::new(canvas.width as f64 - 60.0, taskbar.y + (taskbar.height - 32.0) / 2.0, 32.0, 32.0);
        canvas.blit(icon.x, icon.y, 32, &icon_pixels(32));
        let tooltip = format!("DEFI  {}", state.status_line());
        let width = Canvas::text_width(&tooltip, 2.0);
        canvas.text(icon.x - width - 16.0, taskbar.y + (taskbar.height - 14.0) / 2.0, 2.0, &tooltip, MUTED);
        draw_hud(&mut canvas, state, taskbar);
    }
    canvas
}

/// The workspace stack and the strip map, at the left of the taskbar.
fn draw_hud(canvas: &mut Canvas, state: &State, taskbar: Rect) {
    let mi = state.focused_monitor;
    let monitor = &state.monitors[mi];
    let top = taskbar.y + (taskbar.height - 26.0) / 2.0;
    let mut x = 16.0;
    for (wi, ws) in monitor.workspaces.iter().enumerate() {
        let label = state.workspace_label(mi, wi);
        let active = ws.id == monitor.active;
        let width = Canvas::text_width(&label, 2.0) + 16.0;
        let chip = Rect::new(x, top, width, 26.0);
        canvas.fill(chip, if active { ACCENTS[0] } else { Color(255, 255, 255, 24) });
        canvas.text(x + 8.0, top + 6.0, 2.0, &label, if active { LABEL } else { MUTED });
        x += width + 8.0;
    }
    // Strip map: every column of the active workspace, and the viewport over it.
    let ws = state.active_workspace(mi);
    let space = state.space(mi);
    let widths = ws.column_strip_widths(&space);
    let total: f64 = widths.iter().sum::<f64>().max(1.0);
    let map = Rect::new(x + 16.0, top, (HUD_WIDTH - 16.0 - x).max(120.0), 26.0);
    let unit = map.width / (total.max(ws.scroll_offset + 1.0) - ws.scroll_offset.min(0.0));
    let shift = -ws.scroll_offset.min(0.0);
    let mut left = 0.0;
    for (index, (column, width)) in ws.columns.iter().zip(&widths).enumerate() {
        let rect = Rect::new(map.x + (left + shift) * unit + 1.0, map.y + 3.0, width * unit - 2.0, map.height - 6.0);
        let rows = column.windows.len().max(1);
        for row in 0..rows {
            let h = rect.height / rows as f64;
            let focused = index == ws.focused_column && row == column.focused_window && ws.focused_layer == FocusLayer::Tiled;
            canvas.fill(
                Rect::new(rect.x, rect.y + row as f64 * h, rect.width, h - 1.0),
                if focused { ACCENTS[2] } else { ACCENTS[3] },
            );
        }
        left += width;
    }
    canvas.stroke(Rect::new(map.x + (ws.scroll_offset + shift) * unit, map.y, unit, map.height), 2.0, LABEL);
}

#[rustfmt::skip]
fn glyph(c: char) -> Option<[u8; 7]> {
    Some(match c {
        'A' => [0x0E,0x11,0x11,0x1F,0x11,0x11,0x11], 'B' => [0x1E,0x11,0x11,0x1E,0x11,0x11,0x1E],
        'C' => [0x0E,0x11,0x10,0x10,0x10,0x11,0x0E], 'D' => [0x1E,0x11,0x11,0x11,0x11,0x11,0x1E],
        'E' => [0x1F,0x10,0x10,0x1E,0x10,0x10,0x1F], 'F' => [0x1F,0x10,0x10,0x1E,0x10,0x10,0x10],
        'G' => [0x0E,0x11,0x10,0x17,0x11,0x11,0x0F], 'H' => [0x11,0x11,0x11,0x1F,0x11,0x11,0x11],
        'I' => [0x0E,0x04,0x04,0x04,0x04,0x04,0x0E], 'J' => [0x07,0x02,0x02,0x02,0x02,0x12,0x0C],
        'K' => [0x11,0x12,0x14,0x18,0x14,0x12,0x11], 'L' => [0x10,0x10,0x10,0x10,0x10,0x10,0x1F],
        'M' => [0x11,0x1B,0x15,0x15,0x11,0x11,0x11], 'N' => [0x11,0x11,0x19,0x15,0x13,0x11,0x11],
        'O' => [0x0E,0x11,0x11,0x11,0x11,0x11,0x0E], 'P' => [0x1E,0x11,0x11,0x1E,0x10,0x10,0x10],
        'Q' => [0x0E,0x11,0x11,0x11,0x15,0x12,0x0D], 'R' => [0x1E,0x11,0x11,0x1E,0x14,0x12,0x11],
        'S' => [0x0F,0x10,0x10,0x0E,0x01,0x01,0x1E], 'T' => [0x1F,0x04,0x04,0x04,0x04,0x04,0x04],
        'U' => [0x11,0x11,0x11,0x11,0x11,0x11,0x0E], 'V' => [0x11,0x11,0x11,0x11,0x11,0x0A,0x04],
        'W' => [0x11,0x11,0x11,0x15,0x15,0x15,0x0A], 'X' => [0x11,0x11,0x0A,0x04,0x0A,0x11,0x11],
        'Y' => [0x11,0x11,0x0A,0x04,0x04,0x04,0x04], 'Z' => [0x1F,0x01,0x02,0x04,0x08,0x10,0x1F],
        '0' => [0x0E,0x11,0x13,0x15,0x19,0x11,0x0E], '1' => [0x04,0x0C,0x04,0x04,0x04,0x04,0x0E],
        '2' => [0x0E,0x11,0x01,0x02,0x04,0x08,0x1F], '3' => [0x1F,0x02,0x04,0x02,0x01,0x11,0x0E],
        '4' => [0x02,0x06,0x0A,0x12,0x1F,0x02,0x02], '5' => [0x1F,0x10,0x1E,0x01,0x01,0x11,0x0E],
        '6' => [0x06,0x08,0x10,0x1E,0x11,0x11,0x0E], '7' => [0x1F,0x01,0x02,0x04,0x08,0x08,0x08],
        '8' => [0x0E,0x11,0x11,0x0E,0x11,0x11,0x0E], '9' => [0x0E,0x11,0x11,0x0F,0x01,0x02,0x0C],
        '-' => [0x00,0x00,0x00,0x1F,0x00,0x00,0x00], '.' => [0x00,0x00,0x00,0x00,0x00,0x0C,0x0C],
        ':' => [0x00,0x0C,0x0C,0x00,0x0C,0x0C,0x00], '/' => [0x01,0x02,0x02,0x04,0x08,0x08,0x10],
        '%' => [0x18,0x19,0x02,0x04,0x08,0x13,0x03], '+' => [0x00,0x04,0x04,0x1F,0x04,0x04,0x00],
        '[' => [0x0E,0x08,0x08,0x08,0x08,0x08,0x0E], ']' => [0x0E,0x02,0x02,0x02,0x02,0x02,0x0E],
        '(' => [0x02,0x04,0x08,0x08,0x08,0x04,0x02], ')' => [0x08,0x04,0x02,0x02,0x02,0x04,0x08],
        '=' => [0x00,0x00,0x1F,0x00,0x1F,0x00,0x00], ',' => [0x00,0x00,0x00,0x00,0x0C,0x04,0x08],
        '\'' => [0x04,0x04,0x08,0x00,0x00,0x00,0x00], '_' => [0x00,0x00,0x00,0x00,0x00,0x00,0x1F],
        '>' => [0x08,0x04,0x02,0x01,0x02,0x04,0x08], '<' => [0x02,0x04,0x08,0x10,0x08,0x04,0x02],
        '?' => [0x0E,0x11,0x01,0x02,0x04,0x00,0x04], '*' => [0x00,0x15,0x0E,0x1F,0x0E,0x15,0x00],
        ' ' => [0; 7],
        _ => return None,
    })
}
