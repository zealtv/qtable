//! Column widths: the one place the Session View reads how wide a column draws.
//!
//! Dragging a column's title-bar edge resizes it, as Live 12's manual describes ("resize Session
//! View tracks by clicking and dragging at the edges of their title bars"). Unlike Live, which
//! takes any width in its range, qtable snaps to a few set sizes (decided 2026-12-16): a track,
//! group or output from just its launch button with 2 points each side (24) to 2.8 times the
//! default (292, the ratio a Live 12 check measured on 2026-12-16); Main from the default to
//! 9 times it. Each width other than the default is stored on its track and saved with the set.
use super::COLUMN_W;
use qtable_engine::model::{Track, TrackKind};

/// The width every column draws until it is resized, and the one a stored `None` means.
pub(crate) const DEFAULT: f32 = COLUMN_W;

/// The sizes a track, group track or output snaps to.
pub(crate) const TRACK_SIZES: &[u16] = &[24, 64, 104, 208, 292];
/// The sizes Main snaps to.
pub(crate) const MAIN_SIZES: &[u16] = &[104, 208, 416, 936];

/// The sizes a column of this kind snaps to.
pub(crate) fn sizes(kind: TrackKind) -> &'static [u16] {
    match kind {
        TrackKind::Main => MAIN_SIZES,
        _ => TRACK_SIZES,
    }
}

/// The size in `sizes` nearest `width`; the smaller of two equally near.
pub(crate) fn snap(sizes: &[u16], width: f32) -> u16 {
    sizes
        .iter()
        .copied()
        .min_by(|a, b| {
            (f32::from(*a) - width)
                .abs()
                .total_cmp(&(f32::from(*b) - width).abs())
        })
        .unwrap_or(DEFAULT as u16)
}

/// How wide `track`'s column draws: its stored width snapped to its kind's sizes, so a width
/// typed into the file by hand still lands on one of them.
pub(crate) fn of(track: &Track) -> f32 {
    track.width.map_or(DEFAULT, |stored| {
        f32::from(snap(sizes(track.kind), f32::from(stored)))
    })
}

/// What a column `width` wide stores: nothing at the default.
pub(crate) fn stored(width: u16) -> Option<u16> {
    (f32::from(width) != DEFAULT).then_some(width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::model::TrackId;

    #[test]
    fn a_width_snaps_to_the_nearest_size_of_its_kind() {
        assert_eq!(snap(TRACK_SIZES, 0.0), 24);
        assert_eq!(snap(TRACK_SIZES, 43.0), 24);
        assert_eq!(snap(TRACK_SIZES, 45.0), 64);
        assert_eq!(snap(TRACK_SIZES, 156.0), 104, "a tie takes the smaller");
        assert_eq!(snap(TRACK_SIZES, 157.0), 208);
        assert_eq!(snap(TRACK_SIZES, 2000.0), 292);
        assert_eq!(snap(MAIN_SIZES, 24.0), 104);
        assert_eq!(snap(MAIN_SIZES, 700.0), 936);
    }

    #[test]
    fn a_stored_width_draws_snapped_and_none_draws_the_default() {
        let mut track = Track::new(TrackId(1), "t", 0);
        assert_eq!(of(&track), DEFAULT);
        track.width = Some(200);
        assert_eq!(of(&track), 208.0);
        let mut main = Track::new_main(TrackId(0));
        main.width = Some(24);
        assert_eq!(of(&main), 104.0, "Main is never narrower than the default");
        assert_eq!(stored(104), None);
        assert_eq!(stored(208), Some(208));
    }
}
