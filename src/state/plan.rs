use crate::geometry::Rect;
use crate::layout::{compute_layout, WindowId};
use crate::parking::{clip_to_display, contained_parked_frame, is_parked, parked_frame, Placement};

use super::types::State;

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
                for (window, slot) in compute_layout(ws, &space) {
                    let frame = self.intrinsic_frame(window, slot);
                    let parked = !active || is_parked(&slot, &space.viewport);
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
