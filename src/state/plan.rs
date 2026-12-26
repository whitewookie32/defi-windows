use crate::geometry::Rect;
use crate::layout::{Space, WindowId, Workspace, PARKED_SLIVER_WIDTH};

use super::types::State;

/// How much higher than predicted a window with a tall title bar may stop.
const PARKING_VERTICAL_SLACK: f64 = 60.0;
/// The shortest title bar kept above the bottom of the work area.
const PARKING_TITLE_BAR: f64 = 32.0;
/// How far outside every display a window waits when no edge of its own display is clear.
const OFFSCREEN_MARGIN: f64 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub window: WindowId,
    pub frame: Rect,
    pub parked: bool,
}

impl State {
    /// Where every managed window belongs now: tiled and floating windows of active
    /// workspaces in place, columns out of view and inactive workspaces parked. With
    /// `layout.contain_to_monitor`, no window reaches onto another monitor.
    pub fn plan(&self) -> Vec<Placement> {
        let contain = self.config.layout.contain_to_monitor;
        let mut placements = Vec::new();
        for (mi, monitor) in self.monitors.iter().enumerate() {
            let space = self.space(mi);
            let others: Vec<Rect> = self
                .monitors
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != mi)
                .map(|(_, m)| m.info.frame)
                .collect();
            for ws in &monitor.workspaces {
                let active = ws.id == monitor.active;
                let bounds = visible_strip_bounds(ws, &space);
                for (window, slot) in ws.frames(&space) {
                    let frame = self.intrinsic_frame(window, slot);
                    let parked = !active || is_parked(&slot, &bounds);
                    let frame = match (parked, contain) {
                        (true, true) => contained_parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (true, false) => parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (false, true) => clip_to_display(frame, monitor.info.frame, &others),
                        (false, false) => frame,
                    };
                    placements.push(Placement { window, frame, parked });
                }
                for &window in &ws.floating {
                    let Some(frame) = self.windows.get(&window).and_then(|w| w.floating_frame) else { continue };
                    let frame = match (active, contain) {
                        (true, _) => frame,
                        (false, true) => contained_parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                        (false, false) => parked_frame(frame, monitor.info.frame, monitor.info.work_area, &others),
                    };
                    placements.push(Placement { window, frame, parked: !active });
                }
            }
        }
        placements
    }

    fn intrinsic_frame(&self, window: WindowId, slot: Rect) -> Rect {
        match self.windows.get(&window).and_then(|w| w.intrinsic_size) {
            Some((width, height)) => {
                let (width, height) = (width.min(slot.width).max(1.0), height.min(slot.height).max(1.0));
                Rect::new(slot.x + (slot.width - width) / 2.0, slot.y + (slot.height - height) / 2.0, width, height)
            }
            None => slot,
        }
    }
}

fn edge_probe(rect: &Rect) -> Rect {
    Rect::new(rect.x, rect.y - PARKING_VERTICAL_SLACK, rect.width, rect.height + PARKING_VERTICAL_SLACK)
}

/// Where a hidden window waits: at its own size, one pixel inside the side edge of its
/// display nearest to it. Corners, then the bottom edge, are the fallback when both side
/// edges touch another display; the first spot clear of every other display wins.
fn parked_frame(frame: Rect, display: Rect, work_area: Rect, other_displays: &[Rect]) -> Rect {
    let sliver = PARKED_SLIVER_WIDTH;
    let left = display.x;
    let right = display.right();
    let top = work_area.y;
    let bottom = work_area.bottom() - PARKING_TITLE_BAR;
    let (width, height) = (frame.width, frame.height);
    let y = frame.y.max(top).min(bottom);
    let right_edge = (right - sliver, y);
    let left_edge = (left - width + sliver, y);
    let sides = if frame.x + width / 2.0 < left + display.width / 2.0 {
        [left_edge, right_edge]
    } else {
        [right_edge, left_edge]
    };
    let candidates = sides.into_iter().chain([
        (right - sliver, bottom),
        (left - width + sliver, bottom),
        (right - sliver, top),
        (left - width + sliver, top),
        (left, bottom),
    ]);
    let overlap = |candidate: &Rect| -> f64 {
        let probe = edge_probe(candidate);
        let own = candidate.horizontal_overlap(&display);
        other_displays
            .iter()
            .map(|other| {
                let shared = candidate.horizontal_overlap(other);
                if shared > own {
                    shared * height
                } else {
                    probe.intersection_area(other)
                }
            })
            .sum()
    };
    let mut best: Option<(f64, Rect)> = None;
    for (x, y) in candidates {
        let candidate = Rect::new(x, y, width, height);
        let score = overlap(&candidate);
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, rect)| rect).unwrap_or(frame)
}

/// `parked_frame`, kept off every other display. Windows allows windows outside all
/// displays, so when both side edges, the corners and the bottom edge touch a neighbour,
/// the window waits below the lowest display instead of overlapping one.
fn contained_parked_frame(frame: Rect, display: Rect, work_area: Rect, other_displays: &[Rect]) -> Rect {
    let parked = parked_frame(frame, display, work_area, other_displays);
    let probe = edge_probe(&parked);
    if other_displays.iter().all(|other| probe.intersection_area(other) == 0.0) {
        return parked;
    }
    let lowest = other_displays.iter().map(Rect::bottom).fold(display.bottom(), f64::max);
    Rect::new(display.x, lowest + OFFSCREEN_MARGIN, frame.width, frame.height)
}

/// Trims the sides of a frame that would reach onto another display, so a column partly
/// scrolled out of view stays on its own display. A side over empty desktop is kept.
fn clip_to_display(frame: Rect, display: Rect, other_displays: &[Rect]) -> Rect {
    let touches = |overhang: Rect| other_displays.iter().any(|other| overhang.intersection_area(other) > 0.0);
    let mut left = frame.x;
    let mut right = frame.right();
    if left < display.x && touches(Rect::new(left, frame.y, display.x - left, frame.height)) {
        left = display.x;
    }
    if right > display.right() && touches(Rect::new(display.right(), frame.y, right - display.right(), frame.height)) {
        right = display.right();
    }
    if right - left < 1.0 {
        return frame;
    }
    Rect::new(left, frame.y, right - left, frame.height)
}

/// Horizontal intersection of the workspace's active strip with `space.viewport`.
pub(super) fn visible_strip_bounds(ws: &Workspace, space: &Space) -> Rect {
    let strip = ws.strip(space);
    let left = strip.x.max(space.viewport.x);
    let right = strip.right().min(space.viewport.right());
    Rect::new(left, space.viewport.y, (right - left).max(1.0), space.viewport.height)
}

/// Whether a tiled frame shows no more than a sliver of the viewport.
fn is_parked(frame: &Rect, viewport: &Rect) -> bool {
    let visible = frame.right().min(viewport.right()) - frame.x.max(viewport.x);
    visible <= PARKED_SLIVER_WIDTH
}
