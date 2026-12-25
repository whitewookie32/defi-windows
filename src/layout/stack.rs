use super::types::{Column, LayoutSettings, WindowHeightChange, MINIMUM_STACK_WINDOW_SHARE};

/// Presets match within this share (CommandReducer.swift, `switchPresetWindowHeight`).
pub const PRESET_HEIGHT_TOLERANCE: f64 = 0.005;

/// Positive weights, top to bottom; a window without a valid proportion takes the mean
/// of the others, so a window joining a resized stack gets an average slot.
pub fn stack_weights(column: &Column) -> Vec<f64> {
    let known: Vec<Option<f64>> = column
        .windows
        .iter()
        .map(|id| {
            column
                .window_heights
                .as_ref()
                .and_then(|heights| heights.get(id).copied())
                .filter(|value| *value > 0.0 && value.is_finite())
        })
        .collect();
    let values: Vec<f64> = known.iter().flatten().copied().collect();
    let mean = if values.is_empty() { 1.0 } else { values.iter().sum::<f64>() / values.len() as f64 };
    known.into_iter().map(|value| value.unwrap_or(mean)).collect()
}

/// Shares of the column height, top to bottom.
pub fn stack_shares(column: &Column) -> Vec<f64> {
    let weights = stack_weights(column);
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

pub fn stack_slot_heights(column: &Column, height: f64) -> Vec<f64> {
    if column.windows.len() <= 1 {
        return vec![height];
    }
    stack_shares(column).into_iter().map(|share| share * height).collect()
}

/// The share a window of a `count`-window stack can take while every other window keeps
/// the minimum share (`clampedStackWindowShare`, StackConstraints.swift).
pub fn clamped_stack_window_share(share: f64, count: usize) -> f64 {
    share.max(MINIMUM_STACK_WINDOW_SHARE).min(1.0 - MINIMUM_STACK_WINDOW_SHARE * (count as f64 - 1.0))
}

/// Shares after giving the window at `index` `share` of the column (`stackShares`,
/// StackConstraints.swift). With `absorber` (a dragged edge) only that neighbour gives
/// or takes the difference; otherwise every other window keeps the minimum and splits
/// the rest by how far it stood above the minimum.
pub fn stack_shares_setting(current: &[f64], index: usize, share: f64, absorber: Option<usize>) -> Vec<f64> {
    let total: f64 = current.iter().sum();
    if current.len() < 2 || index >= current.len() || total <= 0.0 || !share.is_finite() {
        return current.to_vec();
    }
    let mut shares: Vec<f64> = current.iter().map(|s| s / total).collect();
    if let Some(absorber) = absorber.filter(|a| *a != index && *a < shares.len()) {
        let pair = shares[index] + shares[absorber];
        if pair < 2.0 * MINIMUM_STACK_WINDOW_SHARE {
            return shares;
        }
        shares[index] = share.max(MINIMUM_STACK_WINDOW_SHARE).min(pair - MINIMUM_STACK_WINDOW_SHARE);
        shares[absorber] = pair - shares[index];
        return shares;
    }
    let target = clamped_stack_window_share(share, shares.len());
    let spare = 1.0 - target - MINIMUM_STACK_WINDOW_SHARE * (shares.len() as f64 - 1.0);
    let excess: Vec<f64> =
        (0..shares.len()).map(|i| if i == index { 0.0 } else { (shares[i] - MINIMUM_STACK_WINDOW_SHARE).max(0.0) }).collect();
    let total_excess: f64 = excess.iter().sum();
    (0..shares.len())
        .map(|i| {
            if i == index {
                target
            } else if total_excess <= 0.0 {
                (1.0 - target) / (shares.len() as f64 - 1.0)
            } else {
                MINIMUM_STACK_WINDOW_SHARE + spare * excess[i] / total_excess
            }
        })
        .collect()
}

/// Top plus bottom gap of a stacked window: outer at the stack's ends, inner between
/// windows (`stackVerticalGaps`, StackConstraints.swift).
pub fn stack_vertical_gaps(index: usize, count: usize, settings: &LayoutSettings) -> f64 {
    let inner = settings.inner_vertical_gap.max(0.0);
    let top = if index == 0 { settings.outer_top_gap.max(0.0) } else { inner };
    let bottom = if index + 1 == count { settings.outer_bottom_gap.max(0.0) } else { inner };
    top + bottom
}

fn store_shares(column: &mut Column, shares: Vec<f64>) {
    column.window_heights = Some(column.windows.iter().copied().zip(shares).collect());
}

/// `set-window-height` (`setFocusedWindowHeight`, CommandReducer.swift). A single
/// window always fills its column. Pixel heights count the window's own gaps.
pub fn set_window_height(column: &mut Column, change: WindowHeightChange, column_height: f64, settings: &LayoutSettings) {
    let count = column.windows.len();
    if count < 2 {
        return;
    }
    let current = stack_shares(column);
    let index = column.focused_window.min(count - 1);
    let share = match change {
        WindowHeightChange::Share(share) => share,
        WindowHeightChange::Adjust(delta) => current[index] + delta,
        WindowHeightChange::Pixels(pixels) => {
            if column_height <= 0.0 {
                return;
            }
            (pixels + stack_vertical_gaps(index, count, settings)) / column_height
        }
    };
    store_shares(column, stack_shares_setting(&current, index, share, None));
}

/// A native drag of one edge of a stacked window: only the neighbour across that edge
/// gives or takes the difference.
pub fn resize_stacked_window(column: &mut Column, index: usize, share: f64, top_edge: bool) {
    let count = column.windows.len();
    if count < 2 || index >= count {
        return;
    }
    let absorber = if top_edge { index.checked_sub(1) } else { (index + 1 < count).then_some(index + 1) };
    let current = stack_shares(column);
    store_shares(column, stack_shares_setting(&current, index, share, absorber));
}

pub fn reset_window_height(column: &mut Column) {
    column.window_heights = None;
}

/// `switch-preset-window-height`: the next preset as the stack can hold it, wrapping
/// after the last, matched against the share that was asked for.
pub fn switch_preset_window_height(column: &mut Column, presets: &[f64]) {
    let count = column.windows.len();
    if count < 2 || presets.is_empty() {
        return;
    }
    let index = column.focused_window.min(count - 1);
    let current = stack_shares(column);
    let requested = current[index];
    let reachable: Vec<f64> = presets.iter().map(|p| clamped_stack_window_share(*p, count)).collect();
    let share = match reachable.iter().position(|r| (r - requested).abs() < PRESET_HEIGHT_TOLERANCE) {
        Some(found) => reachable[(found + 1) % reachable.len()],
        None => reachable
            .iter()
            .copied()
            .filter(|r| *r > requested + PRESET_HEIGHT_TOLERANCE)
            .fold(None, |min: Option<f64>, r| Some(min.map_or(r, |m| m.min(r))))
            .unwrap_or(reachable[0]),
    };
    store_shares(column, stack_shares_setting(&current, index, share, None));
}
