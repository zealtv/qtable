//! The strip's meter: a box that shows the strip's OSC activity. It carries no value. The box is
//! one recessed well, the same size on every strip; whatever the meter draws, it draws inside that
//! well. As of 2026-12-02 it draws Peak and flow (the kind chosen by default 2026-12-01): in the
//! column the old 13 px well gave it (a read-only capture of Live 12, 2026-10-13), a bright bar
//! for the average rate, a dim column behind it for single hits and a peak line, on a log scale
//! of 0.5 to 500 messages a second; Outputs and Main add a tick at their budget.
//!
//! The states belong to the box, not to what a kind draws in it (decided 2026-12-01), so every
//! kind reuses them: `Ink` colours the marks (or darkens the whole well), and the fault cell sits
//! in the box's top right corner. A press takes no focus; it clears a latched dropped mark.
use super::meter_bands::{self, BandMark};
use super::meter_score::{self, Inks, Score};
use super::theme::{faded, shade, tint};
use super::{ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::{Frame, Pixels};
use iced::{Color, Point, Rectangle, Size, Vector};

/// What colour the meter's marks take, and whether the well is lit at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ink {
    /// Sending, or quiet and ready to: the activity colour.
    #[default]
    Sending,
    /// The strip's route ends at no host: grey, so a strip that looks idle reads as unplugged.
    Nowhere,
    /// Activator off or soloed out: a dark well with no marks and no fault cell.
    Off,
}

/// The fault cell's two marks, which can show together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Faults {
    /// An Output this strip sends to is deferring sends it has no room for.
    pub deferring: bool,
    /// A send was dropped and nobody has clicked the meter since.
    pub dropped: bool,
}

/// Everything a kind needs to draw a strip's state; the kinds' own marks come on top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MeterState {
    pub ink: Ink,
    pub faults: Faults,
}

impl MeterState {
    /// Whether the fault cell shows: an Off strip hides it, as nothing is sending.
    pub(crate) fn fault_cell(self) -> Faults {
        match self.ink {
            Ink::Off => Faults::default(),
            _ => self.faults,
        }
    }
}

/// The scale's ends, in messages per second. Below the floor reads empty, above the ceiling full.
pub(crate) const RATE_FLOOR: f32 = 0.5;
pub(crate) const RATE_CEIL: f32 = 500.0;

/// Where a rate stands on the meter's log scale, 0 (the floor, or nothing) to 1 (the ceiling).
pub(crate) fn position(rate: f32) -> f32 {
    if rate.is_nan() || rate <= RATE_FLOOR {
        return 0.0;
    }
    ((rate / RATE_FLOOR).log10() / (RATE_CEIL / RATE_FLOOR).log10()).clamp(0.0, 1.0)
}

/// The rate that stands at `position`: the scale's inverse.
#[cfg(test)]
pub(crate) fn rate_at(position: f32) -> f32 {
    if position <= 0.0 {
        return 0.0;
    }
    RATE_FLOOR * (RATE_CEIL / RATE_FLOOR).powf(position.clamp(0.0, 1.0))
}

/// What Peak and flow draws, as positions on the scale (0 to 1), and the budget tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Marks {
    /// The bright bar: the average rate over about a second.
    pub flow: f32,
    /// The dim column: jumps on each message, falls back slowly.
    pub column: f32,
    /// The peak line, held 1.5 s.
    pub hold: f32,
    /// An Output's or Main's budget, in messages per second; None where there is none or it is off.
    pub budget: Option<f32>,
}

#[derive(Clone, Debug)]
pub(crate) struct Meter {
    pub marks: Marks,
    /// The strip's address bands, when the meter draws that kind (`control::meter_bands`);
    /// then `marks` goes undrawn.
    pub bands: Option<(Vec<BandMark>, Inks)>,
    /// The strip's last 2 s of sends, when the meter draws that kind (`control::meter_score`), with
    /// the theme's inks for them; then neither `marks` nor `bands` is drawn.
    pub score: Option<(Score, Inks)>,
    pub state: MeterState,
    /// The fault cell's colours, resolved when the strip builds the meter: dropped on the
    /// left half, deferring on the right (the mockups' order).
    cell: [Color; 2],
    pixels: Pixels,
}

impl Meter {
    pub(crate) fn new(theme: &Theme, marks: Marks, state: MeterState) -> Self {
        Self {
            marks,
            bands: None,
            score: None,
            state,
            cell: [theme.dropped(), theme.deferring()],
            pixels: theme.pixels,
        }
    }

    /// A meter that draws address bands, left to right, in the box.
    pub(crate) fn bands(theme: &Theme, bands: Vec<BandMark>, state: MeterState) -> Self {
        Self {
            bands: Some((bands, Inks::of(theme))),
            ..Self::new(theme, Marks::default(), state)
        }
    }

    /// A meter that draws Score, the last 2 s, in the box.
    pub(crate) fn score(theme: &Theme, score: Score, state: MeterState) -> Self {
        Self {
            score: Some((score, Inks::of(theme))),
            ..Self::new(theme, Marks::default(), state)
        }
    }

    /// Peak and flow's marks: the dim column, the bright bar, the peak line, and the budget tick.
    fn paint_level(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        // Centred, the column begins between two points, which on a plain screen are pixels.
        let left = column(bounds).x;
        let bounds = bounds + Vector::new(frame.pixels().place(left) - left, 0.0);
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let marks = Marks {
            flow: finite(self.marks.flow),
            column: finite(self.marks.column),
            hold: finite(self.marks.hold),
            budget: self.marks.budget.filter(|rate| rate.is_finite()),
        };
        let [column_rect, flow_rect, hold_rect] = mark_rects(bounds, marks);
        if let Some(rect) = column_rect {
            frame.fill_rectangle(
                rect.position(),
                rect.size(),
                faded(look.accent, COLUMN_ALPHA),
            );
        }
        if let Some(rect) = flow_rect {
            frame.fill_rectangle(rect.position(), rect.size(), look.accent);
        }
        if let Some(rect) = hold_rect {
            frame.fill_rectangle(
                rect.position(),
                rect.size(),
                tint(look.accent, HOLD_LIGHTEN),
            );
        }
        if [column_rect, flow_rect, hold_rect]
            .iter()
            .all(Option::is_none)
            && self.state.ink == Ink::Nowhere
        {
            self.floor(frame, bounds, look);
        }
        if let Some(budget) = marks.budget {
            let tick = budget_tick(bounds, budget);
            frame.fill_rectangle(tick.position(), tick.size(), self.cell[1]);
        }
    }

    /// Nothing is drawn for a strip that sends nowhere, so say it with the ink: a 1 px floor
    /// under the column's width, which a sending strip's empty well doesn't have.
    fn floor(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let column = column(bounds);
        frame.fill_rectangle(
            Point::new(column.x, column.y + column.height - 1.0),
            Size::new(column.width, 1.0),
            look.accent,
        );
    }
}

/// The box's width on a strip: a 104 px Session column less the 4 px band inset on each side, so
/// its edges line up with the strip's fields above and below it.
pub(crate) const BOX_WIDTH: f32 = 96.0;
/// The box's height: what the Mixer row keeps above its row of switches. The Mixer row's layout
/// (`mixer_band`) checks at compile time that both sizes fit it.
pub(crate) const BOX_HEIGHT: f32 = 72.0;

/// The level column's width: the old 13 px well less its 1 px edges.
const COLUMN_WIDTH: f32 = 11.0;
/// The fault cell: a bar in the top right corner of the well, inside its edge, that holds one
/// colour or two halves (the mockups' fault cell, 2026-12-01).
const FAULT_WIDTH: f32 = 12.0;
const FAULT_HEIGHT: f32 = 4.0;
/// The well's edge, which every mark stays inside.
const EDGE: f32 = 1.0;

/// The recessed well: the whole box.
pub(crate) fn well(bounds: Rectangle) -> Rectangle {
    bounds
}

/// The drawing area inside the well's edge.
pub(crate) fn interior(bounds: Rectangle) -> Rectangle {
    let well = well(bounds);
    Rectangle::new(
        Point::new(well.x + EDGE, well.y + EDGE),
        Size::new(
            (well.width - 2.0 * EDGE).max(0.0),
            (well.height - 2.0 * EDGE).max(0.0),
        ),
    )
}

/// The fault cell, in the top right corner of the drawing area.
pub(crate) fn fault_cell(bounds: Rectangle) -> Rectangle {
    let inside = interior(bounds);
    let width = FAULT_WIDTH.min(inside.width);
    let height = FAULT_HEIGHT.min(inside.height);
    Rectangle::new(
        Point::new(inside.x + inside.width - width, inside.y),
        Size::new(width, height),
    )
}

/// The level column's full travel: centred in the well, from its floor to its ceiling.
pub(crate) fn column(bounds: Rectangle) -> Rectangle {
    let inside = interior(bounds);
    let width = COLUMN_WIDTH.min(inside.width);
    Rectangle::new(
        Point::new(inside.center_x() - width / 2.0, inside.y),
        Size::new(width, inside.height),
    )
}

/// The dim column's opacity over the well: it reads as the bar's own colour, faint.
const COLUMN_ALPHA: f32 = 0.36;
/// How much of the way to white the peak line goes.
const HOLD_LIGHTEN: f32 = 0.58;
/// What a dark well keeps of its light, and its edge.
const OFF_WELL: f32 = 0.4;
const OFF_EDGE: f32 = 0.5;
/// The peak line shows above this position, and stands at least this many pixels off the floor.
const HOLD_SHOWS: f32 = 0.015;
const HOLD_MIN_RISE: f32 = 2.0;
/// The budget tick: this long, ending this far left of the column.
const TICK_WIDTH: f32 = 4.0;
const TICK_GAP: f32 = 1.0;

/// Whole pixels a position stands above the column's floor.
fn rise(column: Rectangle, position: f32) -> f32 {
    (column.height * position.clamp(0.0, 1.0)).round()
}

/// The budget tick's rectangle: a 1 px line just left of the column, level with the budget on
/// the same scale as the bar. A budget above the scale's ceiling stands at the ceiling.
pub(crate) fn budget_tick(bounds: Rectangle, budget: f32) -> Rectangle {
    let column = column(bounds);
    Rectangle::new(
        Point::new(
            column.x - TICK_GAP - TICK_WIDTH,
            column.y + column.height - rise(column, position(budget)).max(1.0),
        ),
        Size::new(TICK_WIDTH, 1.0),
    )
}

/// The three marks' rectangles inside the column, in painting order: the dim column, the
/// bright bar, the peak line (None while it hides). Whole pixels, standing on the floor.
pub(crate) fn mark_rects(bounds: Rectangle, marks: Marks) -> [Option<Rectangle>; 3] {
    let column = column(bounds);
    let floor = column.y + column.height;
    let bar = |position: f32| {
        let height = rise(column, position);
        (height > 0.0).then(|| {
            Rectangle::new(
                Point::new(column.x, floor - height),
                Size::new(column.width, height),
            )
        })
    };
    let line = (marks.hold > HOLD_SHOWS).then(|| {
        let height = rise(column, marks.hold).max(HOLD_MIN_RISE);
        Rectangle::new(
            Point::new(column.x, floor - height),
            Size::new(column.width, 1.0),
        )
    });
    [bar(marks.column), bar(marks.flow), line]
}

impl ControlKind for Meter {
    fn look(&self, theme: &Theme, _: State, _: Interaction) -> Look {
        let off = self.state.ink == Ink::Off;
        Look {
            // A dark well loses its lift: the fill sinks and the edge fades into it.
            fill: if off {
                shade(theme.meter_background, OFF_WELL)
            } else {
                theme.meter_background
            },
            ink: theme.text_disabled,
            frame: if off {
                shade(theme.fader_edge, OFF_EDGE)
            } else {
                theme.fader_edge
            },
            accent: match self.state.ink {
                Ink::Sending => theme.orange_vu_meter,
                Ink::Nowhere | Ink::Off => theme.text_disabled,
            },
        }
    }
    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: BOX_WIDTH,
            height: BOX_HEIGHT,
        }
    }
    /// The address band under the pointer, when the meter draws bands.
    fn part_at(&self, bounds: Rectangle, point: Point) -> Option<usize> {
        let (bands, _) = self.bands.as_ref().filter(|_| self.score.is_none())?;
        // The bands stand in cells, and so must the point.
        let (size, cell) = self.pixels.cells(bounds.size());
        let point = Point::ORIGIN + (point - bounds.position()) * (1.0 / cell);
        meter_bands::band_at(Rectangle::with_size(size), bands.len(), point)
    }
    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let well = well(bounds);
        // The 1 px edge sits wholly inside the box, so the box keeps its size on screen.
        let edge = Rectangle::new(
            Point::new(well.x + EDGE / 2.0, well.y + EDGE / 2.0),
            Size::new((well.width - EDGE).max(0.0), (well.height - EDGE).max(0.0)),
        );
        let corner = crate::style::detail::CORNER_CELL;
        frame.fill_rounded(edge, corner, look.fill);
        frame.outline_rounded(edge, corner, look.frame, EDGE);
        if self.state.ink == Ink::Off {
            return;
        }
        if self.in_cells() {
            // Segments and rows repeat every few pixels, so they all have to be alike.
            frame.in_cells(bounds, |frame, room| self.paint_marks(frame, room, look));
        } else {
            self.paint_marks(frame, bounds, look);
        }
    }
}

impl Meter {
    /// Whether the marks are a picture of cells (`Pixels::cells`): the bands' and Score's are.
    fn in_cells(&self) -> bool {
        self.score.is_some() || self.bands.is_some()
    }

    /// Everything inside the well.
    fn paint_marks(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let nowhere = self.state.ink == Ink::Nowhere;
        if let Some((score, inks)) = &self.score {
            meter_score::paint(frame, bounds, score, inks, look.accent, nowhere);
        } else if let Some((bands, inks)) = &self.bands {
            if bands.is_empty() && nowhere {
                self.floor(frame, bounds, look);
            }
            meter_bands::paint(frame, bounds, bands, inks, look.accent, nowhere);
        } else {
            self.paint_level(frame, bounds, look);
        }
        let faults = self.state.fault_cell();
        let cell = fault_cell(bounds);
        let [dropped, deferring] = self.cell;
        match (faults.dropped, faults.deferring) {
            (false, false) => {}
            (true, false) => frame.fill_rectangle(cell.position(), cell.size(), dropped),
            (false, true) => frame.fill_rectangle(cell.position(), cell.size(), deferring),
            (true, true) => {
                let half = (cell.width / 2.0).floor();
                frame.fill_rectangle(cell.position(), Size::new(half, cell.height), dropped);
                frame.fill_rectangle(
                    Point::new(cell.x + half, cell.y),
                    Size::new(cell.width - half, cell.height),
                    deferring,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Color;

    /// Marks standing at one position, with a budget, for paint tests.
    fn marks(position: f32) -> Marks {
        Marks {
            flow: position,
            column: position,
            hold: position,
            budget: Some(60.0),
        }
    }

    #[test]
    fn the_well_is_the_whole_box_and_the_level_column_is_centred_inside_its_edge() {
        for bounds in [
            Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT)),
            Rectangle::new(Point::new(50., 20.), Size::new(70., 96.)),
        ] {
            assert_eq!(well(bounds), bounds);
            let inside = interior(bounds);
            assert_eq!(inside.x - bounds.x, EDGE);
            assert_eq!(inside.y - bounds.y, EDGE);
            assert_eq!(inside.width, bounds.width - 2.0 * EDGE);
            assert_eq!(inside.height, bounds.height - 2.0 * EDGE);
            let column = column(bounds);
            assert_eq!(column.width, COLUMN_WIDTH);
            assert_eq!(
                column.x - bounds.x,
                bounds.x + bounds.width - (column.x + column.width),
                "centred"
            );
            // The column stands on the well's floor and can reach its ceiling.
            assert_eq!((column.y, column.height), (inside.y, inside.height));
        }
    }

    #[test]
    fn a_box_too_small_for_its_edge_or_column_draws_nothing_outside_itself() {
        for size in [Size::new(0., 0.), Size::new(1., 1.), Size::new(6., 40.)] {
            let bounds = Rectangle::with_size(size);
            let column = column(bounds);
            assert!(column.width >= 0.0 && column.height >= 0.0);
            assert!(
                column.x >= bounds.x
                    && column.x + column.width <= bounds.x + bounds.width.max(EDGE)
            );
        }
    }

    #[test]
    fn the_kind_sizes_itself_to_the_strip_s_box() {
        assert_eq!(
            Meter::new(
                &super::super::LIVE_DARK,
                Marks::default(),
                MeterState::default()
            )
            .role(),
            SizeRole::Fixed {
                width: BOX_WIDTH,
                height: BOX_HEIGHT
            }
        );
    }

    #[test]
    fn painting_uses_the_measured_well_edge_and_activity_colours() {
        let meter = Meter::new(&super::super::LIVE_DARK, marks(0.4), MeterState::default());
        let look = meter.look(
            &super::super::LIVE_DARK,
            State::default(),
            Interaction::Idle,
        );
        assert_eq!(look.fill, Color::from_rgb8(15, 15, 15));
        assert_eq!(look.frame, Color::from_rgb8(34, 34, 34));
        assert_eq!(look.accent, super::super::LIVE_DARK.orange_vu_meter);
        let renderer = crate::grid::test_renderer();
        for size in [Size::new(BOX_WIDTH, BOX_HEIGHT), Size::new(27., 96.)] {
            let mut frame = Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
            meter.paint(&mut frame, Rectangle::with_size(size), &look);
            let _ = frame.into_geometry();
        }
    }

    fn look_of(state: MeterState) -> Look {
        Meter::new(&super::super::LIVE_DARK, marks(0.5), state).look(
            &super::super::LIVE_DARK,
            State::default(),
            Interaction::Idle,
        )
    }

    #[test]
    fn ink_takes_the_activity_colour_grey_or_goes_dark() {
        let theme = &super::super::LIVE_DARK;
        let sending = look_of(MeterState::default());
        assert_eq!(sending.accent, theme.orange_vu_meter);
        assert_eq!(
            (sending.fill, sending.frame),
            (theme.meter_background, theme.fader_edge)
        );
        let nowhere = look_of(MeterState {
            ink: Ink::Nowhere,
            ..MeterState::default()
        });
        assert_eq!(nowhere.accent, theme.text_disabled, "grey ink");
        assert_eq!(nowhere.fill, theme.fader_well, "the well keeps its lift");
        let off = look_of(MeterState {
            ink: Ink::Off,
            ..MeterState::default()
        });
        let luminance = |c: Color| c.r + c.g + c.b;
        assert!(
            luminance(off.fill) < luminance(theme.meter_background),
            "darker well"
        );
        assert!(
            luminance(off.frame) < luminance(theme.fader_edge),
            "its edge sinks too"
        );
        assert_ne!(sending.accent, nowhere.accent);
    }

    #[test]
    fn the_fault_cell_takes_the_deferring_and_dropped_colours_of_the_theme() {
        let theme = &super::super::LIVE_DARK;
        let meter = Meter::new(theme, Marks::default(), MeterState::default());
        assert_eq!(meter.cell, [theme.alert, theme.search_indication]);
        // Three marks that must not be mistaken for one another.
        let distinct =
            |a: Color, b: Color| (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() > 0.25;
        assert!(distinct(theme.deferring(), theme.orange_vu_meter));
        assert!(distinct(theme.deferring(), theme.dropped()));
        assert!(distinct(theme.dropped(), theme.orange_vu_meter));
    }

    #[test]
    fn the_fault_cell_sits_in_the_top_right_corner_clear_of_the_level_column() {
        for bounds in [
            Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT)),
            Rectangle::new(Point::new(30., 12.), Size::new(BOX_WIDTH, BOX_HEIGHT)),
        ] {
            let cell = fault_cell(bounds);
            let inside = interior(bounds);
            assert_eq!(cell.size(), Size::new(FAULT_WIDTH, FAULT_HEIGHT));
            assert_eq!(cell.x + cell.width, inside.x + inside.width, "right edge");
            assert_eq!(cell.y, inside.y, "top edge");
            let column = column(bounds);
            assert!(
                cell.x >= column.x + column.width,
                "right of the column's width: {cell:?} {column:?}"
            );
        }
        // A box too small for it still keeps the cell inside.
        let tiny = Rectangle::with_size(Size::new(8., 3.));
        let cell = fault_cell(tiny);
        assert!(cell.x >= 0.0 && cell.x + cell.width <= tiny.width);
        assert!(cell.y + cell.height <= tiny.height);
    }

    #[test]
    fn off_hides_the_fault_cell_and_the_others_show_what_they_carry() {
        let faults = Faults {
            deferring: true,
            dropped: true,
        };
        for ink in [Ink::Sending, Ink::Nowhere] {
            assert_eq!(MeterState { ink, faults }.fault_cell(), faults);
        }
        let off = MeterState {
            ink: Ink::Off,
            faults,
        };
        assert_eq!(off.fault_cell(), Faults::default());
    }

    #[test]
    fn every_state_paints_inside_the_box() {
        let renderer = crate::grid::test_renderer();
        for ink in [Ink::Sending, Ink::Nowhere, Ink::Off] {
            for (deferring, dropped) in [(false, false), (true, false), (false, true), (true, true)]
            {
                for level in [0.0, 0.5, 1.0] {
                    let state = MeterState {
                        ink,
                        faults: Faults { deferring, dropped },
                    };
                    let meter = Meter::new(&super::super::LIVE_DARK, marks(level), state);
                    let look = look_of(state);
                    let mut frame = Frame::new(
                        &renderer,
                        crate::control::pixels::Pixels::UNFITTED,
                        Size::new(BOX_WIDTH, BOX_HEIGHT),
                    );
                    meter.paint(
                        &mut frame,
                        Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT)),
                        &look,
                    );
                    let _ = frame.into_geometry();
                }
            }
        }
    }

    #[test]
    fn every_state_paints_address_bands_inside_the_box_and_a_bands_meter_has_no_level_marks() {
        use super::super::meter_bands::{BandKind, BandMark};
        let renderer = crate::grid::test_renderer();
        let bands: Vec<_> = (0..17)
            .map(|n| BandMark {
                kind: [BandKind::Event, BandKind::Parameter, BandKind::Other][n % 3],
                flow: n as f32 / 17.0,
                column: 1.0,
                foot: 0.5,
                sent: None,
            })
            .collect();
        for ink in [Ink::Sending, Ink::Nowhere, Ink::Off] {
            for (deferring, dropped) in [(false, false), (true, true)] {
                for bands in [bands.clone(), Vec::new()] {
                    let state = MeterState {
                        ink,
                        faults: Faults { deferring, dropped },
                    };
                    let meter = Meter::bands(&super::super::LIVE_DARK, bands, state);
                    assert!(meter.bands.is_some());
                    assert_eq!(meter.marks, Marks::default(), "no level marks come with it");
                    let size = Size::new(BOX_WIDTH, BOX_HEIGHT);
                    let mut frame =
                        Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
                    meter.paint(&mut frame, Rectangle::with_size(size), &look_of(state));
                    let _ = frame.into_geometry();
                }
            }
        }
        // The same box, the same states and colours as Peak and flow.
        let state = MeterState::default();
        let level = Meter::new(&super::super::LIVE_DARK, Marks::default(), state);
        let banded = Meter::bands(&super::super::LIVE_DARK, Vec::new(), state);
        assert_eq!(level.role(), banded.role());
        assert_eq!(level.cell, banded.cell);
    }

    #[test]
    fn every_state_paints_score_inside_the_box_and_a_score_has_no_level_marks_or_bands() {
        use super::super::meter_score::{Form, Lane, Look as Sent, Send};
        let renderer = crate::grid::test_renderer();
        let lane = |form, look| Lane {
            form,
            sends: (0..40)
                .map(|n| Send {
                    at: f64::from(n) / 20.0,
                    look,
                })
                .collect(),
            before: None,
        };
        let busy = Score {
            now: 2.0,
            lanes: vec![
                lane(Form::Colour, Sent::Colour([1.0, 0.5, 0.0])),
                lane(Form::Number, Sent::Stray { digits: 3 }),
                lane(Form::Switch, Sent::Switch(true)),
            ]
            .into(),
            word: None,
        };
        for ink in [Ink::Sending, Ink::Nowhere, Ink::Off] {
            for (deferring, dropped) in [(false, false), (true, true)] {
                for score in [busy.clone(), Score::default()] {
                    let state = MeterState {
                        ink,
                        faults: Faults { deferring, dropped },
                    };
                    let meter = Meter::score(&super::super::LIVE_DARK, score, state);
                    assert!(meter.score.is_some() && meter.bands.is_none());
                    assert_eq!(meter.marks, Marks::default(), "no level marks come with it");
                    let size = Size::new(BOX_WIDTH, BOX_HEIGHT);
                    let mut frame =
                        Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
                    meter.paint(&mut frame, Rectangle::with_size(size), &look_of(state));
                    let _ = frame.into_geometry();
                }
            }
        }
        // The same box, the same states and colours as the other kinds.
        let state = MeterState::default();
        let level = Meter::new(&super::super::LIVE_DARK, Marks::default(), state);
        let score = Meter::score(&super::super::LIVE_DARK, Score::default(), state);
        assert_eq!(level.role(), score.role());
        assert_eq!(level.cell, score.cell);
    }

    #[test]
    fn the_scale_runs_from_half_a_message_to_five_hundred_a_second_in_three_decades() {
        assert_eq!(position(0.0), 0.0);
        assert_eq!(position(RATE_FLOOR), 0.0, "the floor");
        assert_eq!(position(0.1), 0.0, "below the floor reads empty");
        assert_eq!(position(RATE_CEIL), 1.0, "the ceiling");
        assert_eq!(position(5000.0), 1.0, "above it reads full");
        assert!((position(5.0) - 1.0 / 3.0).abs() < 1e-6, "a decade a third");
        assert!((position(50.0) - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(position(f32::NAN), 0.0);
        assert!(position(f32::INFINITY) == 1.0);
        for step in 1..=20 {
            let at = step as f32 / 20.0;
            assert!((position(rate_at(at)) - at).abs() < 1e-5, "{at}");
        }
    }

    #[test]
    fn the_marks_stand_on_the_floor_in_whole_pixels_and_never_leave_the_column() {
        let bounds = Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT));
        let column = column(bounds);
        let floor = column.y + column.height;
        let full = Marks {
            flow: 1.0,
            column: 1.0,
            hold: 1.0,
            budget: None,
        };
        let [dim, bar, line] = mark_rects(bounds, full);
        for rect in [dim, bar].into_iter().flatten() {
            assert_eq!((rect.x, rect.width), (column.x, column.width));
            assert_eq!(rect.y + rect.height, floor, "standing on the floor");
            assert_eq!(rect.y, column.y, "full reaches the ceiling");
            assert_eq!(rect.height.fract(), 0.0, "whole pixels");
        }
        let line = line.expect("a held peak shows");
        assert_eq!((line.y, line.height), (column.y, 1.0));
        // Between the ends, a mark's height follows the scale: a third of the travel at 5/s.
        let third = Marks {
            flow: position(5.0),
            column: position(5.0),
            hold: 0.0,
            budget: None,
        };
        let [_, bar, line] = mark_rects(bounds, third);
        assert_eq!(bar.expect("a bar").height, (column.height / 3.0).round());
        assert_eq!(line, None, "no hold, no line");
    }

    #[test]
    fn nothing_shows_at_rest_and_the_peak_line_keeps_two_pixels_off_the_floor() {
        let bounds = Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT));
        assert_eq!(mark_rects(bounds, Marks::default()), [None, None, None]);
        let barely = Marks {
            hold: 0.016,
            ..Marks::default()
        };
        let column = column(bounds);
        let [dim, bar, line] = mark_rects(bounds, barely);
        assert_eq!((dim, bar), (None, None));
        assert_eq!(
            line.expect("just over the threshold").y,
            column.y + column.height - 2.0
        );
        let under = Marks {
            hold: 0.015,
            ..Marks::default()
        };
        assert_eq!(mark_rects(bounds, under)[2], None);
    }

    #[test]
    fn a_stream_fills_the_column_solid_and_separate_hits_leave_a_tall_column_over_a_short_bar() {
        let bounds = Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT));
        // A stream: the dim column and the bar reach the same height, so the dim shows nowhere.
        let stream = Marks {
            flow: position(100.0),
            column: position(100.0),
            hold: position(100.0),
            budget: None,
        };
        let [dim, bar, _] = mark_rects(bounds, stream);
        assert_eq!(dim, bar);
        // Hits: the column stands at a hit's rate, the bar at the average of a few a second.
        let hits = Marks {
            flow: position(2.0),
            column: position(30.0),
            hold: position(30.0),
            budget: None,
        };
        let [dim, bar, line] = mark_rects(bounds, hits);
        let (dim, bar, line) = (dim.unwrap(), bar.unwrap(), line.unwrap());
        assert!(dim.height > 2.0 * bar.height, "{dim:?} over {bar:?}");
        assert_eq!(dim.y, line.y, "the peak line rides the column's top");
    }

    #[test]
    fn the_budget_tick_stands_level_with_the_budget_on_the_bars_own_scale() {
        let bounds = Rectangle::new(Point::new(30., 12.), Size::new(BOX_WIDTH, BOX_HEIGHT));
        let column = column(bounds);
        let floor = column.y + column.height;
        for budget in [1.0, 10.0, 60.0, 100.0, 500.0] {
            let tick = budget_tick(bounds, budget);
            let bar = mark_rects(
                bounds,
                Marks {
                    flow: position(budget),
                    ..Marks::default()
                },
            )[1]
            .expect("a bar at the budget");
            assert_eq!(tick.y, bar.y, "{budget}/s: the tick is the bar's top");
            assert_eq!(tick.height, 1.0);
            assert!(tick.y >= column.y && tick.y < floor);
            assert!(
                tick.x + tick.width < column.x,
                "left of the column, clear of it"
            );
            assert!(tick.x >= interior(bounds).x, "inside the well's edge");
        }
        // Higher budgets stand higher; one above the scale stands at its ceiling.
        assert!(budget_tick(bounds, 100.0).y < budget_tick(bounds, 10.0).y);
        assert_eq!(budget_tick(bounds, 10_000.0).y, column.y);
        // Under the floor it still shows, on the floor row.
        assert_eq!(budget_tick(bounds, 0.1).y, floor - 1.0);
    }

    #[test]
    fn the_tick_and_the_fault_cell_never_meet() {
        let bounds = Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT));
        let cell = fault_cell(bounds);
        for budget in [1.0, 500.0, 10_000.0] {
            let tick = budget_tick(bounds, budget);
            assert!(!tick.intersects(&cell), "{budget}: {tick:?} {cell:?}");
        }
    }

    #[test]
    fn every_mark_paints_inside_the_box_for_any_reading() {
        let renderer = crate::grid::test_renderer();
        let odd = [f32::NAN, f32::INFINITY, -1.0, 2.0, 0.0, 0.5];
        for size in [Size::new(BOX_WIDTH, BOX_HEIGHT), Size::new(9., 5.)] {
            for value in odd {
                let marks = Marks {
                    flow: value,
                    column: value,
                    hold: value,
                    budget: Some(value),
                };
                let meter = Meter::new(&super::super::LIVE_DARK, marks, MeterState::default());
                let look = look_of(MeterState::default());
                let mut frame =
                    Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
                meter.paint(&mut frame, Rectangle::with_size(size), &look);
                let _ = frame.into_geometry();
            }
        }
    }
}
