//! Where the parts of the one lane sit. A slider's lane is one plot beside its value scale. A lane
//! whose points hold several numbers has its control at the left, then a row for each number, one
//! above the other; where there is no height for that the numbers share one row, and where there is
//! no width for it the control leaves. A colour's lane has its strip on top, and its rows leave from
//! the first one on instead, since the strip shows the hue best. A span's two numbers share one row and
//! its scale at any height.
use super::{GUTTER, PAD_BOTTOM, PAD_TOP};
use crate::inspector::event_timeline_math::RULER_HEIGHT;
use crate::inspector::point_gesture::Plot;
use crate::style::detail;
use iced::{Point, Rectangle, Size};

/// The least height of a row; under it the numbers share one.
const ROW_LEAST: f32 = 32.0;
/// The least side of the control at the left, and how much narrower than high it may be drawn.
const PICTURE_LEAST: f32 = 61.0;
const PICTURE_NARROWEST: f32 = 0.75;
/// The control at the left of a span's lane, which has no use for more height.
const SMALL: Size = Size::new(78.0, 26.0);
/// The height of a strip of colour, and between it and the rows.
const STRIP: f32 = 16.0;
const STRIP_GAP: f32 = 2.0;
/// The least width of the time area while the control stands beside it.
const TIME_LEAST: f32 = 2.0 * detail::TIME_BAND_WIDTH;
/// How far a row's ends stand inside it, so that one row's least and the next one's most have room
/// for their labels.
const ROW_INSET: f32 = 6.0;

pub(super) struct Layout {
    /// The control, as high as the rows.
    pub(super) picture: Option<Rectangle>,
    /// From the first row's top to the last one's foot, across the time area.
    pub(super) plot: Plot,
    /// The strip of a colour's lane.
    pub(super) strip: Option<Plot>,
    /// Each row's own plot: one a number, or a single one they share.
    pub(super) rows: Vec<Plot>,
    /// The number of the first row: those before it have left.
    first: usize,
    /// How many numbers the lane has rows for.
    numbers: usize,
}

/// The control at the left of a lane that fills `size`, as high as the rows and near square; None where
/// it has no room.
pub(super) fn beside(size: Size) -> Option<Rectangle> {
    let (top, height) = upright(size);
    let room = size.width - detail::VALUE_SCALE_WIDTH - GUTTER - TIME_LEAST;
    let side = height.min(room).floor();
    (side >= PICTURE_LEAST.max(height * PICTURE_NARROWEST))
        .then(|| Rectangle::new(Point::new(0.0, top), Size::new(side, height)))
}

/// Where the rows of a lane of this size start, and how high they are together.
fn upright(size: Size) -> (f32, f32) {
    let top = RULER_HEIGHT + PAD_TOP;
    (top, (size.height - top - PAD_BOTTOM).max(24.0))
}

impl Layout {
    pub(super) fn new(size: Size, numbers: usize) -> Self {
        let (top, height) = upright(size);
        let across = |left: f32| Plot {
            left,
            width: (size.width - left - GUTTER).max(1.0),
            top,
            height,
        };
        if numbers == 1 {
            let plot = across(detail::VALUE_SCALE_WIDTH);
            return Self {
                picture: None,
                plot,
                strip: None,
                rows: vec![plot],
                first: 0,
                numbers,
            };
        }
        let picture = beside(size);
        let plot = across(detail::VALUE_SCALE_WIDTH + picture.map_or(0.0, |p| p.width));
        let rows = if height >= ROW_LEAST * numbers as f32 {
            numbers
        } else {
            1
        };
        Self {
            picture,
            plot,
            strip: None,
            rows: parted(plot, rows),
            first: 0,
            numbers,
        }
    }

    /// A span's lane: one row with one scale for both its numbers, and its control small beside the middle
    /// of it.
    pub(super) fn banded(size: Size, numbers: usize) -> Self {
        let (top, height) = upright(size);
        let least = SMALL.width + detail::VALUE_SCALE_WIDTH + GUTTER + TIME_LEAST;
        let picture = (size.width >= least).then(|| {
            let y = (top + (height - SMALL.height) / 2.0).round();
            Rectangle::new(Point::new(0.0, y), SMALL)
        });
        let left = detail::VALUE_SCALE_WIDTH + picture.map_or(0.0, |p| p.width);
        let plot = Plot {
            left,
            width: (size.width - left - GUTTER).max(1.0),
            top,
            height,
        };
        Self {
            picture,
            plot,
            strip: None,
            rows: parted(plot, 1),
            first: 0,
            numbers,
        }
    }

    /// A colour's lane: the strip, which always stays, and under it as many of its rows as have their
    /// least height, the last ones. Its control stands beside the lane and not in it.
    pub(super) fn painted(size: Size, numbers: usize) -> Self {
        let (top, height) = upright(size);
        let plot = Plot {
            left: detail::VALUE_SCALE_WIDTH,
            width: (size.width - detail::VALUE_SCALE_WIDTH - GUTTER).max(1.0),
            top,
            height,
        };
        let under = height - STRIP - STRIP_GAP;
        let rows = ((under / ROW_LEAST).max(0.0) as usize).min(numbers);
        let strip = Plot {
            height: STRIP,
            ..plot
        };
        let below = Plot {
            top: top + STRIP + STRIP_GAP,
            height: under,
            ..plot
        };
        // With no row left the stems end with the strip.
        let plot = if rows == 0 { strip } else { plot };
        Self {
            picture: None,
            plot,
            strip: Some(strip),
            rows: parted(below, rows),
            first: numbers - rows,
            numbers,
        }
    }

    /// The numbers share one row.
    pub(super) fn shared(&self) -> bool {
        self.strip.is_none() && self.rows.len() < self.numbers
    }

    /// The numbers whose lines are drawn.
    pub(super) fn shown(&self) -> std::ops::Range<usize> {
        self.first..self.numbers
    }

    /// The plot of `number`'s row, or of the one nearest to it where it has left.
    pub(super) fn row(&self, number: usize) -> Plot {
        let last = self.rows.len().checked_sub(1);
        let row = number.saturating_sub(self.first);
        last.map_or(self.plot, |last| self.rows[row.min(last)])
    }

    /// The number of the row `y` is in; above the first and below the last, of those. None on the strip.
    pub(super) fn row_at(&self, y: f32) -> Option<usize> {
        let foot = self.strip.map(|strip| strip.top + strip.height);
        if self.rows.is_empty() || foot.is_some_and(|foot| y < foot) {
            return None;
        }
        let row = self.rows.iter().rposition(|row| y >= row.top - ROW_INSET);
        Some(self.first + row.unwrap_or(0))
    }
}

/// `count` rows, one above the other in `plot`.
fn parted(plot: Plot, count: usize) -> Vec<Plot> {
    let each = plot.height / count.max(1) as f32;
    let row = |row: usize| Plot {
        top: plot.top + each * row as f32 + ROW_INSET,
        height: each - 2.0 * ROW_INSET,
        ..plot
    };
    (0..count).map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(width: f32, height: f32) -> Layout {
        Layout::new(
            Size::new(width, height + RULER_HEIGHT + PAD_TOP + PAD_BOTTOM),
            2,
        )
    }

    #[test]
    fn the_control_stands_as_high_as_the_rows_and_near_square() {
        let layout = at(800.0, 200.0);
        let picture = layout.picture.unwrap();
        assert_eq!((picture.width, picture.height), (200.0, 200.0));
        assert_eq!(picture.y, layout.plot.top);
        assert_eq!(layout.plot.left, 200.0 + detail::VALUE_SCALE_WIDTH);
        assert_eq!(layout.rows.len(), 2);
        assert_eq!(layout.rows[1].top - layout.rows[0].top, 100.0);
    }

    #[test]
    fn the_control_narrows_a_little_and_then_leaves_whole() {
        let beside = detail::VALUE_SCALE_WIDTH + GUTTER + TIME_LEAST;
        assert_eq!(at(beside + 150.0, 200.0).picture.unwrap().width, 150.0);
        let without = at(beside + 149.0, 200.0);
        assert!(without.picture.is_none());
        assert_eq!(without.plot.left, detail::VALUE_SCALE_WIDTH);
        assert!(at(800.0, 61.0).picture.is_some());
        assert!(at(800.0, 60.0).picture.is_none());
    }

    #[test]
    fn two_rows_stand_while_each_has_its_least_height() {
        assert_eq!(at(800.0, 64.0).rows.len(), 2);
        let low = at(800.0, 63.0);
        assert_eq!(low.rows.len(), 1);
        assert!(low.shared());
        assert_eq!(low.row(1), low.rows[0]);
    }

    #[test]
    fn a_colours_strip_stays_and_its_rows_leave_from_the_hue_on() {
        let painted = |height: f32| {
            let height = height + RULER_HEIGHT + PAD_TOP + PAD_BOTTOM;
            Layout::painted(Size::new(800.0, height), 3)
        };
        for (height, shown) in [(114.0, 0..3), (113.0, 1..3), (81.0, 2..3), (49.0, 3..3)] {
            let layout = painted(height);
            assert_eq!(layout.shown(), shown, "{height}");
            assert_eq!(layout.strip.unwrap().height, STRIP);
            assert_eq!(layout.rows.len(), shown.len());
            assert!(!layout.shared() && layout.picture.is_none());
            let least = layout.rows.iter().map(|row| row.height + 2.0 * ROW_INSET);
            assert!(least.fold(f32::INFINITY, f32::min) >= ROW_LEAST, "{height}");
        }
        let two = painted(100.0);
        let on = |row: Plot| two.row_at(row.top + 1.0);
        assert_eq!(on(two.strip.unwrap()), None);
        assert_eq!((on(two.rows[0]), on(two.rows[1])), (Some(1), Some(2)));
        assert_eq!((two.row(1), two.row(2)), (two.rows[0], two.rows[1]));
        let none = painted(40.0);
        assert_eq!((none.plot, none.row_at(500.0)), (none.strip.unwrap(), None));
    }

    #[test]
    fn a_spans_lane_is_one_row_at_any_height_with_a_small_control() {
        let banded = |width: f32, height: f32| Layout::banded(Size::new(width, height), 2);
        for height in [90.0, 400.0] {
            let layout = banded(800.0, height);
            assert!(layout.shared() && layout.rows.len() == 1);
            let picture = layout.picture.unwrap();
            assert_eq!(picture.size(), SMALL);
            let middle = layout.plot.top + layout.plot.height / 2.0;
            assert!((picture.center_y() - middle).abs() <= 0.5);
            assert_eq!(layout.plot.left, SMALL.width + detail::VALUE_SCALE_WIDTH);
        }
        let beside = SMALL.width + detail::VALUE_SCALE_WIDTH + GUTTER + TIME_LEAST;
        assert!(banded(beside, 400.0).picture.is_some());
        let narrow = banded(beside - 1.0, 400.0);
        assert!(narrow.picture.is_none());
        assert_eq!(narrow.plot.left, detail::VALUE_SCALE_WIDTH);
    }

    #[test]
    fn a_sliders_lane_keeps_its_one_plot() {
        let layout = Layout::new(Size::new(600.0, 400.0), 1);
        assert_eq!(layout.rows, [layout.plot]);
        assert_eq!(layout.plot.left, detail::VALUE_SCALE_WIDTH);
        assert!(layout.picture.is_none() && !layout.shared());
    }
}
