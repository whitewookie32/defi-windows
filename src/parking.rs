//! Parking: where windows of inactive workspaces and columns scrolled out of view wait,
//! without hiding or minimizing them. Ported from Defi's `Parking.swift` and
//! `ContinuousStrip.swift`.

use crate::geometry::Rect;
use crate::layout::{WindowId, PARKED_SLIVER_WIDTH};

/// How much higher than predicted a window with a tall title bar may stop.
pub const PARKING_VERTICAL_SLACK: f64 = 60.0;
/// The shortest title bar kept above the bottom of the work area.
pub const PARKING_TITLE_BAR: f64 = 32.0;

/// Where a hidden window waits: at its own size, one pixel inside the side edge of its
/// display nearest to it. Corners, then the bottom edge, are the fallback when both side
/// edges touch another display; the first spot clear of every other display wins.
pub fn parked_frame(frame: Rect, display: Rect, work_area: Rect, other_displays: &[Rect]) -> Rect {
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
        let probe = Rect::new(
            candidate.x,
            candidate.y - PARKING_VERTICAL_SLACK,
            width,
            height + PARKING_VERTICAL_SLACK,
        );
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

/// How far outside every display a window waits when no edge of its own display is clear.
pub const OFFSCREEN_MARGIN: f64 = 100.0;

/// `parked_frame`, kept off every other display. Windows allows windows outside all
/// displays, so when both side edges, the corners and the bottom edge touch a neighbour,
/// the window waits below the lowest display instead of overlapping one.
pub fn contained_parked_frame(frame: Rect, display: Rect, work_area: Rect, other_displays: &[Rect]) -> Rect {
    let parked = parked_frame(frame, display, work_area, other_displays);
    let probe = Rect::new(parked.x, parked.y - PARKING_VERTICAL_SLACK, parked.width, parked.height + PARKING_VERTICAL_SLACK);
    if other_displays.iter().all(|other| probe.intersection_area(other) == 0.0) {
        return parked;
    }
    let lowest = other_displays.iter().map(Rect::bottom).fold(display.bottom(), f64::max);
    Rect::new(display.x, lowest + OFFSCREEN_MARGIN, frame.width, frame.height)
}

/// Trims the sides of a frame that would reach onto another display, so a column partly
/// scrolled out of view stays on its own display. A side over empty desktop is kept.
pub fn clip_to_display(frame: Rect, display: Rect, other_displays: &[Rect]) -> Rect {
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

/// Whether a tiled frame shows no more than a sliver of the viewport.
pub fn is_parked(frame: &Rect, viewport: &Rect) -> bool {
    let visible = frame.right().min(viewport.right()) - frame.x.max(viewport.x);
    visible <= PARKED_SLIVER_WIDTH
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub window: WindowId,
    pub frame: Rect,
    pub parked: bool,
}
