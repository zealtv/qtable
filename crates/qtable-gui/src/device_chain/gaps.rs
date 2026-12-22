//! Where a pointer over a chain lands. One answer for every drag that drops into a chain, a
//! device moved within it and one dragged from the Browser, so each lands in the same gap and
//! shows its bar there. Any gap takes any device (decided 2026-12-21). All x values are in the
//! chain's own coordinates, 0 at the left edge of its first device.
use qtable_engine::model::{ChainGap, Definitions, Track};

/// The left edge of the device at `index`; past the last device, where a device appended
/// would start.
pub(crate) fn offset(track: &Track, definitions: &Definitions, index: usize) -> f32 {
    track.devices[..index.min(track.devices.len())]
        .iter()
        .map(|d| super::width(d, definitions) + crate::style::detail::CHAIN_GAP)
        .sum()
}

/// The middle of each device, left to right: the boundaries between gaps.
fn middles(track: &Track, definitions: &Definitions) -> Vec<f32> {
    (0..track.devices.len())
        .map(|i| offset(track, definitions, i) + super::width(&track.devices[i], definitions) / 2.0)
        .collect()
}

/// The gap a pointer at `x` is over. Over a device, its left half means before it and its
/// right half after it; the empty area right of the last device is the end.
pub(crate) fn gap_at(track: &Track, definitions: &Definitions, x: f32) -> ChainGap {
    middles(track, definitions)
        .into_iter()
        .zip(&track.devices)
        .find(|(middle, _)| x < *middle)
        .map_or(ChainGap::End, |(_, device)| ChainGap::Before(device.id))
}

/// Each gap's stretch of x, left to right, as `(start, end, gap)`: from the middle of the
/// device before it to the middle of the device after it. The first starts at 0 and the end gap
/// runs on to `end`. A stretch with no width (a device with none) is left out. Over these,
/// `gap_at` gives the same gap.
pub(crate) fn spans(
    track: &Track,
    definitions: &Definitions,
    end: f32,
) -> Vec<(f32, f32, ChainGap)> {
    let mut bounds = vec![0.0];
    bounds.extend(middles(track, definitions));
    bounds.push(end);
    (0..=track.devices.len())
        .filter(|&i| bounds[i + 1] > bounds[i])
        .map(|i| {
            let gap = ChainGap::before(track.devices.get(i).map(|d| d.id));
            (bounds[i], bounds[i + 1], gap)
        })
        .collect()
}

/// The x of the 2 px insertion bar for `gap` in a chain `width` wide: just left of the device
/// after the gap (or where an appended device would start), kept inside the chain.
pub(crate) fn bar_x(track: &Track, definitions: &Definitions, gap: ChainGap, width: f32) -> f32 {
    let index = track.gap_index(gap);
    (offset(track, definitions, index) - 2.0).clamp(0.0, (width - 2.0).max(0.0))
}
