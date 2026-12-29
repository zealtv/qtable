//! Score drawn in the meter's box (accepted 2026-12-29): the last 2 s of what a strip sent, newest
//! at the right, each address in a place of its own by what it carries.
//!
//! One line runs across the box, at the same height on every strip. Above it stand the things that
//! have a size: a lane for each number, span or group of numbers. On it are the hits, and standing on
//! it the numbers each hit carried, as dots on an upright scale. Below it lie the things that have a
//! place or a state: pads, then switches along the floor. Colours run along the top as stripes of
//! themselves, and the newest word is written, still, in the row beside the fault cell.
//!
//! - **`plan`** decides where everything stands from which addresses the strip has, never from the
//!   moment, so nothing moves up or down while a track plays.
//! - **Time** is cut into the plot's columns, `WINDOW` seconds across. A message lands in its column
//!   and the columns move left together, so marks never shift against each other as they travel.
//! - **Ink** says what a mark means: orange a message went, cyan a value in its declared range, grey a
//!   number nothing declares. A colour that was sent is never ink: it is a filled stripe, and only in
//!   the rows at the top.
//!
//! The sizes are for the box at 100 %, in cells (`Frame::in_cells`). A box that holds more or fewer
//! cells, at another zoom or beside narrow switches, gives its lanes more or less in proportion, but
//! never less than the least each can be read at while there is room for it.
use super::meter::{fault_cell, interior};
use super::meter_bands::CELL_GAP;
use super::theme::{Theme, blend, faded, picked};
use crate::control::pixels::Frame;
use iced::{Color, Point, Rectangle, Size};
use std::sync::Arc;

/// How far back Score looks, in seconds: the engine's `RASTER_WINDOW`.
pub(crate) const WINDOW: f64 = 2.0;
/// A number or a switch holds on to the next message while they come at least this often.
const NUMBER_GAP: f64 = 0.27;
/// The same for a colour, which is sent less often.
pub(crate) const COLOUR_GAP: f64 = 0.3;
/// The same for a group of numbers.
const GROUP_GAP: f64 = 0.3;
/// The newest message holds on to the box's edge for this long: the next hasn't come yet.
const FRESH: f64 = 0.15;

/// How much of a pad's path its face shows, in seconds.
const PATH: f64 = 0.6;
/// A pad's lane has a face from this height, and the face is no larger than this.
const FACE_LEAST: i32 = 10;
const FACE_MOST: i32 = 19;
/// How long the newest word stays written, in seconds.
const WORD_SHOWS: f64 = 8.0;
const LETTER_WIDTH: i32 = 3;

/// The plot's height at 100 %, under the fault cell, and how far down it the line stands.
const PLOT_HEIGHT: f32 = 65.0;
const LINE_DROP: f32 = 37.0;

/// What an address draws, and so where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// A stripe of the colour itself, at the top.
    Colour,
    /// Faint grain: more messages than can be told apart.
    Flood,
    /// A dot for each number, on one scale.
    Group,
    /// A window between two edges.
    Span,
    /// A ribbon as thick as the number is large.
    Number,
    /// Ticks on the line, and dots above it if its hits carry numbers.
    Hit { dotted: bool },
    /// A flag on the line, and the word in the top row.
    Word,
    /// Two lines below the line, and the pad's own face at their end.
    Pad,
    /// Fainter grain: the addresses past those with a place of their own.
    Other,
    /// A box on the floor for as long as it is on.
    Switch,
}

impl Form {
    /// Where it stands among the others, top to bottom.
    pub(crate) fn order(self) -> u8 {
        match self {
            Self::Colour => 0,
            Self::Flood => 1,
            Self::Group => 2,
            Self::Span => 3,
            Self::Number => 4,
            Self::Hit { .. } => 5,
            Self::Word => 6,
            Self::Pad => 7,
            Self::Other => 8,
            Self::Switch => 9,
        }
    }
}

/// Whose number it is, which says its ink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tone {
    /// It has a declared range.
    #[default]
    Declared,
    /// Nothing declares one: it stands on the fixed scale.
    Bare,
    /// The same, below zero: placed by its size, and darker.
    Negative,
}

/// Up to four numbers of one message: how far along its scale each stands, from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Points {
    pub at: [(f32, Tone); 4],
    pub count: u8,
}

impl Points {
    pub(crate) fn as_slice(&self) -> &[(f32, Tone)] {
        &self.at[..usize::from(self.count).min(self.at.len())]
    }
}

/// What one message draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Look {
    /// Red, green and blue, each from 0 to 1.
    Colour([f32; 3]),
    /// How far along its scale a number stands, from 0 to 1.
    Number { at: f32, tone: Tone },
    /// A number outside its declared range, and how many digits it has before its point.
    Stray { digits: u8 },
    /// A low and a high, each from 0 to 1.
    Span([f32; 2]),
    /// An X and a Y, each from 0 to 1.
    Pad([f32; 2]),
    /// The numbers of a hit, a group or a flood.
    Points(Points),
    /// A switch turned on or off.
    Switch(bool),
    /// A word was said.
    Said,
}

/// One message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Send {
    /// When it went, in seconds on the clock `Score::now` reads.
    pub at: f64,
    pub look: Look,
}

/// One address: what it draws, and what it sent, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lane {
    pub form: Form,
    pub sends: Vec<Send>,
    /// What it sent before the first of `sends`: a switch's state, and where a pad was left.
    pub before: Option<Look>,
}

/// The newest word a strip said, and when (`Send::at`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Word {
    pub at: f64,
    pub text: qtable_engine::meter::ArgText,
}

/// What a strip's Score draws: its addresses, sorted by address, as of `now`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Score {
    pub now: f64,
    pub lanes: Arc<[Lane]>,
    pub word: Option<Word>,
}

/// Where the lanes stand: under the fault cell, down to the floor.
pub(crate) fn plot(bounds: Rectangle) -> Rectangle {
    let inside = interior(bounds);
    let cell = fault_cell(bounds);
    let floor = inside.y + inside.height;
    let top = (cell.y + cell.height + CELL_GAP).min(floor);
    Rectangle::new(
        Point::new(inside.x, top),
        Size::new(inside.width, floor - top),
    )
}

// ---- the plan ----

/// A lane's place: which address, and its top and height, in cells from the plot's top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub lane: usize,
    pub y: i32,
    pub height: i32,
}

/// Where everything stands, in cells from the plot's top.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The line.
    pub line: i32,
    pub colours: Vec<Place>,
    pub above: Vec<Place>,
    /// Pads and "other", under the line and its rails.
    pub below: Vec<Place>,
    /// The scale the hits' numbers stand on: its top and height. None where no hit carries one, or
    /// where there is no room for it.
    pub scale: Option<(i32, i32)>,
    pub switches: Vec<Place>,
    /// The hits: the first on the line, each other on a rail under it.
    pub hits: Vec<usize>,
}

/// How tall a lane may be.
#[derive(Clone, Copy, Debug)]
struct Room {
    least: i32,
    comfortable: i32,
    most: i32,
    height: i32,
}

impl Room {
    fn new([least, comfortable, most]: [i32; 3], scale: f32) -> Self {
        let grown = |height: i32| ((height as f32 * scale).round() as i32).max(least);
        Self {
            least,
            comfortable: grown(comfortable),
            most: grown(most),
            height: least,
        }
    }
}

/// The least, the comfortable and the most height of a lane.
const NUMBER: [i32; 3] = [4, 8, 16];
const GROUP: [i32; 3] = [5, 9, 16];
const FLOOD: [i32; 3] = [4, 6, 9];
const PAD: [i32; 3] = [5, 11, 19];
const OTHER: [i32; 3] = [4, 5, 6];
/// The hits' scale beside other lanes, and with the whole of the space above the line to itself.
const SCALE: [i32; 3] = [6, 9, 14];
const SCALE_ALONE: [i32; 3] = [6, 9, 40];
/// A rail under the line, for another event address.
const RAIL: i32 = 3;
/// What a lane or a switch's box keeps in a strip too full to give each its least.
const THINNEST: i32 = 2;

/// Share `room` among `lanes`: each takes its least, then they grow in turn to what is comfortable,
/// then to the most. Where even the least don't fit, the tallest give way in turn, down to `THINNEST`.
fn share(lanes: &mut [Room], room: i32) {
    let mut left = room - lanes.iter().map(|lane| lane.least).sum::<i32>();
    while left < 0 {
        let mut tallest: Option<&mut Room> = None;
        for lane in lanes.iter_mut().filter(|lane| lane.height > THINNEST) {
            if tallest.as_ref().is_none_or(|t| lane.height > t.height) {
                tallest = Some(lane);
            }
        }
        let Some(lane) = tallest else { return };
        lane.height -= 1;
        left += 1;
    }
    for cap in [|lane: &Room| lane.comfortable, |lane: &Room| lane.most] {
        loop {
            let mut grew = false;
            for lane in lanes.iter_mut() {
                if left > 0 && lane.height < cap(lane) {
                    lane.height += 1;
                    left -= 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
    }
}

/// Where the line stands between what `above` and `below` need: at `home`, or as far from it as one
/// side needs and the other can spare. None where they don't both fit.
fn line_between(home: i32, above: i32, below: i32, height: i32) -> Option<i32> {
    let lowest = height - 1 - below;
    (above <= lowest).then(|| home.clamp(above, lowest))
}

/// Where everything stands in a plot `height` cells high, from the forms of the strip's addresses.
pub(crate) fn plan(height: f32, forms: &[Form]) -> Plan {
    let scale = height / PLOT_HEIGHT;
    let height = height as i32;
    let home = (LINE_DROP * scale).round() as i32;
    let mut order: Vec<usize> = (0..forms.len()).collect();
    order.sort_by_key(|lane| forms[*lane].order());
    let of = |wanted: fn(Form) -> bool| -> Vec<usize> {
        let lanes = order.iter().copied();
        lanes.filter(|lane| wanted(forms[*lane])).collect()
    };
    let colours = of(|form| form == Form::Colour);
    let sized = of(|form| matches!(form, Form::Flood | Form::Group | Form::Span | Form::Number));
    let placed = of(|form| matches!(form, Form::Pad | Form::Other));
    let hits = of(|form| matches!(form, Form::Hit { .. }));
    let switches = of(|form| form == Form::Switch);

    // Colours: stripes along the top, each over a grey rule.
    let stripe = match colours.len() {
        0 | 1 => 4,
        2 => 3,
        _ => 2,
    };
    let place = |(n, lane): (usize, &usize), y: i32, height: i32, step: i32| Place {
        lane: *lane,
        y: y + n as i32 * step,
        height,
    };
    let colours: Vec<Place> = colours
        .iter()
        .enumerate()
        .map(|at| place(at, 0, stripe, stripe + 1))
        .collect();
    let top = colours.len() as i32 * (stripe + 1) + i32::from(!colours.is_empty());

    // Above the line: a lane each, then the hits' scale.
    let room = |lane: &usize| {
        let heights = match forms[*lane] {
            Form::Flood => FLOOD,
            Form::Group => GROUP,
            Form::Pad => PAD,
            Form::Other => OTHER,
            _ => NUMBER,
        };
        Room::new(heights, scale)
    };
    let mut above: Vec<Room> = sized.iter().map(room).collect();
    let mut dotted = hits
        .iter()
        .any(|lane| forms[*lane] == Form::Hit { dotted: true });
    if dotted {
        let alone = above.is_empty();
        above.push(Room::new(if alone { SCALE_ALONE } else { SCALE }, scale));
    }

    // Under it: the other hits' rails, pads and "other", and the switches along the floor.
    let mut below: Vec<Room> = placed.iter().map(room).collect();
    let rails = match hits.len() as i32 {
        0 => 0,
        hits => (hits - 1) * RAIL + 2,
    };
    let mut box_height = if switches.len() <= 2 { 5 } else { 4 };
    let floor = |box_height: i32| switches.len() as i32 * box_height;

    let sum = |lanes: &[Room], of: fn(&Room) -> i32| lanes.iter().map(of).sum::<i32>();
    let line_at = |above: &[Room], box_height, of: fn(&Room) -> i32| {
        let below = rails + sum(&below, of) + floor(box_height);
        line_between(home, top + sum(above, of), below, height)
    };
    let least: fn(&Room) -> i32 = |lane| lane.least;
    let mut line = line_at(&above, box_height, |lane| lane.comfortable)
        .or_else(|| line_at(&above, box_height, least));
    if line.is_none() && dotted {
        // Too full even so: the hits' dots go first, and their ticks stay.
        above.pop();
        dotted = false;
        line = line_at(&above, box_height, least);
    }
    // Then the switches' boxes.
    while line.is_none() && box_height > THINNEST {
        box_height -= 1;
        line = line_at(&above, box_height, least);
    }
    // And last the lanes, thinner than they are read at (`share`), each side in proportion.
    let line = line.unwrap_or_else(|| {
        let room = height - 1 - top - rails - floor(box_height);
        let (above, below) = (above.len() as i32, below.len() as i32);
        let thinnest = |lanes: i32| lanes * THINNEST;
        let part = above as f32 / (above + below).max(1) as f32;
        let given = (room as f32 * part).round() as i32;
        top + given
            .min(room - thinnest(below))
            .max(thinnest(above))
            .max(0)
    });
    share(&mut above, line - top);
    share(&mut below, height - (line + 1) - rails - floor(box_height));

    // Lanes sit as near the line as they can.
    let mut y = line - above.iter().map(|lane| lane.height).sum::<i32>();
    let mut stacked = above.iter().map(|lane| {
        let at = (y, lane.height);
        y += lane.height;
        at
    });
    let above = sized
        .iter()
        .zip(stacked.by_ref())
        .map(|(lane, (y, height))| Place {
            lane: *lane,
            y,
            height,
        })
        .collect();
    let scale = dotted.then(|| stacked.next()).flatten();
    let mut y = line + 1 + rails;
    let below = placed
        .iter()
        .zip(&below)
        .map(|(lane, room)| {
            let at = Place {
                lane: *lane,
                y,
                height: room.height,
            };
            y += room.height;
            at
        })
        .collect();
    let switches = switches
        .iter()
        .enumerate()
        .map(|at| place(at, height - floor(box_height), box_height, box_height))
        .collect();
    Plan {
        line,
        colours,
        above,
        below,
        scale,
        switches,
        hits,
    }
}

/// How many steps a value has in its lane at 100 %, where one step moves what is drawn by a cell.
pub(crate) fn steps_at_100(plan: &Plan, forms: &[Form], lane: usize) -> Option<i32> {
    let mut places = plan.above.iter().chain(&plan.below);
    let height = places.find(|place| place.lane == lane)?.height;
    match forms[lane] {
        Form::Number => Some(height - 1),
        Form::Span => Some(height - 2),
        Form::Pad => Some(height - 3),
        _ => None,
    }
}

/// `plan` at 100 %.
pub(crate) fn plan_at_100(forms: &[Form]) -> Plan {
    plan(PLOT_HEIGHT, forms)
}

// ---- time ----

/// The plot's columns at one moment.
#[derive(Clone, Copy, Debug)]
struct Columns {
    now: f64,
    count: i32,
}

impl Columns {
    fn of(self, at: f64) -> i64 {
        // A hair over, so that a time that falls on a column's edge lands on one side of it.
        (at * f64::from(self.count) / WINDOW + 1e-6).floor() as i64
    }

    /// The column a moment stands in: now is the last, and older ones may stand left of the first.
    fn x(self, at: f64) -> i32 {
        let back = self.of(self.now) - self.of(at);
        self.count - 1 - i32::try_from(back.max(0)).unwrap_or(i32::MAX / 2)
    }
}

/// The columns from `from` to before `to`, which look alike.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run<T> {
    from: i32,
    to: i32,
    look: T,
}

/// `sends` as runs of columns: each holds from its own to the next one's, or for one column where the
/// next comes more than `gap` later. Of several in a column the last wins. Neighbours that look alike
/// are one run.
fn runs<T: Copy + PartialEq>(
    columns: Columns,
    gap: f64,
    sends: impl Iterator<Item = (f64, T)>,
) -> Vec<Run<T>> {
    let mut runs: Vec<Run<T>> = Vec::new();
    let mut push = |from: i32, to: i32, look: T| match runs.last_mut() {
        Some(last) if last.to == from && last.look == look => last.to = to,
        _ => runs.push(Run { from, to, look }),
    };
    let mut held: Option<(f64, T)> = None;
    for (at, look) in sends {
        if let Some((before, held)) = held {
            let (from, next) = (columns.x(before), columns.x(at));
            if next > from {
                let joined = at - before <= gap;
                push(from, if joined { next } else { from + 1 }, held);
            }
        }
        held = Some((at, look));
    }
    if let Some((at, look)) = held {
        let from = columns.x(at);
        let fresh = columns.now - at <= gap.min(FRESH);
        push(from, if fresh { columns.count } else { from + 1 }, look);
    }
    runs
}

// ---- the picture ----

/// What a rectangle is filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fill {
    /// A message went.
    Ink,
    /// A value in its declared range.
    Value,
    /// A switch's frame, and a number nothing declares.
    Mid,
    /// The rule under a colour, and a number below zero.
    Dim,
    /// A stray, and what is on.
    Pale,
    /// A span's edges and a pad's Y.
    Edge,
    /// A pad's own ground.
    Face,
    /// A colour that was sent.
    Sent([f32; 3]),
}

/// One rectangle to fill, in cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub rect: Rectangle,
    pub fill: Fill,
    pub alpha: f32,
}

impl Tone {
    fn fill(self) -> Fill {
        match self {
            Self::Declared => Fill::Value,
            Self::Bare => Fill::Mid,
            Self::Negative => Fill::Dim,
        }
    }
}

/// The rectangles of a picture, cut to the plot.
struct Pieces {
    plot: Rectangle,
    /// How many cells above the plot may be drawn in: the word's row, while it is written.
    over: i32,
    /// The first column past those that may be drawn in, or the plot's own.
    columns: i32,
    pieces: Vec<Piece>,
}

impl Pieces {
    /// Fill `width` by `height` cells from column `x` and `y` down the plot.
    fn fill(&mut self, [x, y, width, height]: [i32; 4], fill: Fill, alpha: f32) {
        let rows = self.plot.height as i32;
        let (left, right) = (x.max(0), x.saturating_add(width).min(self.columns));
        let (top, bottom) = (y.max(-self.over), y.saturating_add(height).min(rows));
        if right <= left || bottom <= top {
            return;
        }
        self.pieces.push(Piece {
            rect: Rectangle::new(
                Point::new(self.plot.x + left as f32, self.plot.y + top as f32),
                Size::new((right - left) as f32, (bottom - top) as f32),
            ),
            fill,
            alpha,
        });
    }

    /// The outline, one cell thick, of `width` by `height`.
    fn frame(&mut self, [x, y, width, height]: [i32; 4], fill: Fill) {
        self.fill([x, y, width, 1], fill, 1.0);
        self.fill([x, y + height - 1, width, 1], fill, 1.0);
        self.fill([x, y + 1, 1, height - 2], fill, 1.0);
        self.fill([x + width - 1, y + 1, 1, height - 2], fill, 1.0);
    }

    fn colour(&mut self, columns: Columns, place: Place, lane: &Lane) {
        let sent = lane.sends.iter().filter_map(|send| match send.look {
            Look::Colour(colour) => Some((send.at, colour)),
            _ => None,
        });
        for run in runs(columns, COLOUR_GAP, sent) {
            let across = [run.from, place.y, run.to - run.from, place.height];
            self.fill(across, Fill::Sent(run.look), 1.0);
        }
        let rule = [0, place.y + place.height, columns.count, 1];
        self.fill(rule, Fill::Dim, 0.8);
    }

    /// A ribbon about the lane's middle, as thick as the number is large.
    fn number(&mut self, columns: Columns, place: Place, lane: &Lane) {
        let room = (place.height - 1).max(1);
        let numbers = lane.sends.iter().filter_map(|send| match send.look {
            Look::Number { at, tone } => {
                let thick = ((at.clamp(0.0, 1.0) * room as f32).round() as i32).max(1);
                Some((send.at, (thick, tone)))
            }
            _ => None,
        });
        for run in runs(columns, NUMBER_GAP, numbers) {
            let (thick, tone) = run.look;
            let (x, width) = (run.from, run.to - run.from);
            let y = place.y + (room - thick) / 2;
            let fill = tone.fill();
            let inside = if tone == Tone::Declared { 0.5 } else { 0.22 };
            if room <= 5 || thick < 3 {
                self.fill([x, y, width, thick], fill, 0.92);
            } else {
                self.fill([x, y + 1, width, thick - 2], fill, inside);
                self.fill([x, y, width, 1], fill, 1.0);
                self.fill([x, y + thick - 1, width, 1], fill, 1.0);
            }
        }
        for send in &lane.sends {
            if let Look::Stray { digits } = send.look {
                let x = columns.x(send.at);
                self.fill([x, place.y, 1, room.max(7)], Fill::Pale, 1.0);
                for digit in 0..i32::from(digits) {
                    self.fill([x + 2, place.y + digit * 2, 2, 1], Fill::Pale, 1.0);
                }
            }
        }
    }

    /// Two pale edges, at the low and the high, with a wash between them.
    fn span(&mut self, columns: Columns, place: Place, lane: &Lane) {
        let travel = (place.height - 2).max(0) as f32;
        let spans = lane.sends.iter().filter_map(|send| match send.look {
            Look::Span(ends) => {
                let y = |end: f32| place.y + ((1.0 - end.clamp(0.0, 1.0)) * travel).round() as i32;
                Some((send.at, ends.map(y)))
            }
            _ => None,
        });
        for run in runs(columns, NUMBER_GAP, spans) {
            let [low, high] = run.look;
            let (x, width) = (run.from, run.to - run.from);
            // One sent the wrong way round is drawn between the same two.
            let (top, foot) = (low.min(high), low.max(high));
            self.fill([x, top + 1, width, foot - top - 1], Fill::Value, 0.4);
            self.fill([x, top, width, 1], Fill::Edge, 1.0);
            if foot > top {
                self.fill([x, foot, width, 1], Fill::Edge, 1.0);
            }
        }
    }

    /// A dot for each number at its height on the lane's one scale, held to the next message by a dim
    /// line: far apart they read as chords, and close together they join into lines.
    fn group(&mut self, columns: Columns, place: Place, lane: &Lane) {
        let dot = if place.height >= 7 { 2 } else { 1 };
        let travel = (place.height - 1 - dot).max(0) as f32;
        // Each with its time, so that two alike stay two.
        let sent = lane.sends.iter().filter_map(|send| match send.look {
            Look::Points(points) => Some((send.at, (send.at, points))),
            _ => None,
        });
        for run in runs(columns, GROUP_GAP, sent) {
            for (at, tone) in run.look.1.as_slice() {
                let y = place.y + ((1.0 - at.clamp(0.0, 1.0)) * travel).round() as i32;
                let fill = tone.fill();
                self.fill([run.from + 2, y, run.to - run.from - 2, 1], fill, 0.3);
                self.fill([run.from - 1, y, 2, dot], fill, 1.0);
            }
        }
    }

    /// A faint dot for each number of each message; one with no number stands on the floor.
    fn grain(&mut self, columns: Columns, place: Place, lane: &Lane, alpha: f32) {
        let travel = (place.height - 2).max(0) as f32;
        // The rows a column has a dot in, so that no dot is drawn twice.
        let mut drawn = (None, 0_u64);
        for send in &lane.sends {
            let x = columns.x(send.at);
            if drawn.0 != Some(x) {
                drawn = (Some(x), 0);
            }
            let points = match &send.look {
                Look::Points(points) => points.as_slice(),
                _ => &[],
            };
            let floor = [(0.0, Tone::Bare)];
            for (at, _) in if points.is_empty() { &floor } else { points } {
                let row = ((1.0 - at.clamp(0.0, 1.0)) * travel).round() as i32;
                let bit = 1 << row.clamp(0, 63);
                if drawn.1 & bit == 0 {
                    drawn.1 |= bit;
                    self.fill([x, place.y + row, 1, 1], Fill::Ink, alpha);
                }
            }
        }
    }

    /// X as a thick line and Y as a thin one, and at their end the pad itself, now: its handle, which
    /// stays where it was left, and the last of its path. A thin lane has no face.
    fn pad(&mut self, columns: Columns, place: Place, lane: &Lane) {
        let head = if place.height >= FACE_LEAST {
            (place.height - 1).min(FACE_MOST)
        } else {
            0
        };
        let face = columns.count - head;
        let travel = (place.height - 3).max(0) as f32;
        let places = || {
            lane.sends.iter().filter_map(|send| match send.look {
                Look::Pad(at) => Some((send.at, at)),
                _ => None,
            })
        };
        let whole = std::mem::replace(&mut self.columns, face - if head > 0 { 2 } else { 0 });
        for (axis, thick, fill, alpha) in [(1, 1, Fill::Edge, 0.6), (0, 2, Fill::Value, 1.0)] {
            let rows = places().map(|(at, xy)| {
                let up = 1.0 - xy[axis].clamp(0.0, 1.0);
                (at, place.y + (up * travel).round() as i32)
            });
            let mut before: Option<Run<i32>> = None;
            for run in runs(columns, NUMBER_GAP, rows) {
                let joined = before.filter(|before| before.to == run.from);
                // From the row before to this one, in the column where it changes.
                let from = joined.map_or(run.look, |before| before.look);
                let rise = [run.from, from.min(run.look), 1, (from - run.look).abs()];
                self.fill(rise, fill, alpha);
                let level = [run.from, run.look, run.to - run.from, thick];
                self.fill(level, fill, alpha);
                before = Some(run);
            }
        }
        self.columns = whole;
        if head == 0 {
            return;
        }
        let top = place.y + (place.height - 1 - head) / 2;
        self.fill([face, top, head, head], Fill::Face, 0.3);
        self.frame([face, top, head, head], Fill::Dim);
        let reach = (head - 3) as f32;
        let on_face = |[x, y]: [f32; 2]| {
            let along = |at: f32| (at.clamp(0.0, 1.0) * reach).round() as i32;
            (face + 1 + along(x), top + 1 + along(1.0 - y))
        };
        for (at, xy) in places() {
            let age = columns.now - at;
            if age <= PATH {
                let (x, y) = on_face(xy);
                let alpha = 0.2 + 0.7 * (1.0 - age.max(0.0) / PATH) as f32;
                self.fill([x, y, 1, 1], Fill::Value, alpha);
            }
        }
        let left = match lane.before {
            Some(Look::Pad(at)) => Some((f64::MIN, at)),
            _ => None,
        };
        if let Some((at, xy)) = places().next_back().or(left) {
            let (x, y) = on_face(xy);
            let held = columns.now - at < COLOUR_GAP;
            let (fill, alpha) = if held {
                (Fill::Pale, 1.0)
            } else {
                (Fill::Mid, 0.6)
            };
            // Whole inside the face, whichever corner it is in.
            let x = (x - 1).clamp(face + 1, face + head - 4);
            let y = (y - 1).clamp(top + 1, top + head - 4);
            self.fill([x, y, 3, 3], fill, alpha);
        }
    }

    /// A small flag on the line at the moment a word was said.
    fn flags(&mut self, columns: Columns, line: i32, lane: &Lane) {
        for send in &lane.sends {
            let x = columns.x(send.at) - 1;
            self.fill([x, line - 8, 1, 7], Fill::Pale, 0.9);
            self.fill([x + 1, line - 8, 3, 3], Fill::Pale, 0.9);
        }
    }

    /// The newest word, in the row above the plot and clear of the fault cell: white at first, then
    /// grey and fading, and gone after a while.
    fn word(&mut self, now: f64, word: &Word, cell: i32) {
        let age = now - word.at;
        if age >= WORD_SHOWS {
            return;
        }
        let (fill, alpha) = if age < 1.0 {
            (Fill::Pale, 1.0)
        } else {
            (Fill::Mid, (0.9 - (age as f32 - 1.0) * 0.08).max(0.45))
        };
        let row = self.over;
        let whole = std::mem::replace(&mut self.columns, cell);
        for (n, letter) in word.text.as_str().chars().enumerate() {
            let x = 1 + n as i32 * (LETTER_WIDTH + 1);
            if x + LETTER_WIDTH > cell {
                break;
            }
            for (y, bits) in super::meter_letters::letter(letter).into_iter().enumerate() {
                for column in 0..LETTER_WIDTH {
                    if bits & (4 >> column) != 0 {
                        self.fill([x + column, y as i32 - row, 1, 1], fill, alpha);
                    }
                }
            }
        }
        self.columns = whole;
    }

    /// A box as long as the switch was on, and a pip for each time it was turned off.
    fn switch(&mut self, columns: Columns, place: Place, lane: &Lane) {
        // Its ends stand outside the plot while it began or goes on out of sight.
        let mut on = (lane.before == Some(Look::Switch(true))).then_some(-2);
        let mut boxes = Vec::new();
        for send in &lane.sends {
            let x = columns.x(send.at);
            match (send.look, on) {
                (Look::Switch(true), None) => on = Some(x.max(-2)),
                (Look::Switch(false), from) => {
                    boxes.extend(from.map(|from| (from, x)));
                    on = None;
                    self.fill([x, place.y + place.height - 2, 1, 1], Fill::Mid, 1.0);
                }
                _ => {}
            }
        }
        boxes.extend(on.map(|from| (from, columns.count + 2)));
        for (from, to) in boxes.into_iter().filter(|(from, to)| to > from) {
            let area = [from, place.y, to - from, place.height - 1];
            self.fill(area, Fill::Pale, 0.22);
            self.frame(area, Fill::Mid);
        }
    }

    /// Ticks on the line for the first event address, or on its rail under it for another, and a dot
    /// for each number a hit carried, on the scale that stands on the line.
    fn hits(&mut self, columns: Columns, plan: &Plan, rail: i32, lane: &Lane) {
        let mut last = None;
        for send in &lane.sends {
            // Two columns wide, and the newest whole inside the plot.
            let x = columns.x(send.at) - 1;
            if let (Some((top, _)), Look::Points(points)) = (plan.scale, send.look) {
                let travel = (plan.line - 1 - top - 3).max(0) as f32;
                for (at, _) in points.as_slice() {
                    let y = plan.line - 3 - (at.clamp(0.0, 1.0) * travel).round() as i32;
                    self.fill([x, y, 2, 2], Fill::Ink, if rail == 0 { 1.0 } else { 0.8 });
                }
            }
            if last.replace(x) == Some(x) {
                continue;
            }
            if rail == 0 {
                self.fill([x, plan.line - 1, 2, 3], Fill::Ink, 1.0);
            } else {
                let y = plan.line + 2 + (rail - 1) * RAIL;
                self.fill([x, y, 2, 2], Fill::Ink, 0.9);
            }
        }
    }
}

/// Every rectangle Score draws in `bounds`, in painting order, all inside the plot.
pub(crate) fn pieces(bounds: Rectangle, score: &Score) -> Vec<Piece> {
    let plot = plot(bounds);
    if plot.width < 1.0 || plot.height < 1.0 {
        return Vec::new();
    }
    let forms: Vec<Form> = score.lanes.iter().map(|lane| lane.form).collect();
    let plan = plan(plot.height, &forms);
    let columns = Columns {
        now: score.now,
        count: plot.width as i32,
    };
    let mut picture = Pieces {
        plot,
        over: 0,
        columns: columns.count,
        pieces: Vec::with_capacity(256),
    };
    for place in &plan.colours {
        picture.colour(columns, *place, &score.lanes[place.lane]);
    }
    for place in &plan.above {
        let lane = &score.lanes[place.lane];
        match lane.form {
            Form::Flood => picture.grain(columns, *place, lane, 0.5),
            Form::Group => picture.group(columns, *place, lane),
            Form::Span => picture.span(columns, *place, lane),
            _ => picture.number(columns, *place, lane),
        }
    }
    for place in &plan.below {
        let lane = &score.lanes[place.lane];
        match lane.form {
            Form::Other => picture.grain(columns, *place, lane, 0.4),
            _ => picture.pad(columns, *place, lane),
        }
    }
    for place in &plan.switches {
        picture.switch(columns, *place, &score.lanes[place.lane]);
    }
    // The line is there when nothing else is.
    picture.fill([0, plan.line, columns.count, 1], Fill::Ink, 0.42);
    for (rail, lane) in plan.hits.iter().enumerate() {
        picture.hits(columns, &plan, rail as i32, &score.lanes[*lane]);
    }
    for lane in score.lanes.iter().filter(|lane| lane.form == Form::Word) {
        picture.flags(columns, plan.line, lane);
    }
    if let Some(word) = &score.word {
        picture.over = (plot.y - interior(bounds).y) as i32;
        picture.word(score.now, word, (fault_cell(bounds).x - plot.x) as i32);
    }
    picture.pieces
}

/// The theme's inks for what is drawn on the well, but for the activity ink, which the strip's state
/// chooses.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inks {
    value: Color,
    mid: Color,
    dim: Color,
    pale: Color,
    face: Color,
    ground: Color,
}

/// How far a sent colour goes toward the ground on a strip that sends nowhere, as a colour control's
/// does while its device is off.
const VEIL: f32 = 0.7;

impl Inks {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            value: theme.value_arc,
            mid: theme.display_guide,
            dim: theme.text_disabled,
            pale: theme.display_held,
            face: theme.display_outline,
            ground: theme.meter_background,
        }
    }

    /// The grey of the rule beside a colour that was sent.
    pub(crate) fn rule(&self) -> Color {
        self.dim
    }

    /// A colour that was sent, veiled where the strip's sends go nowhere.
    pub(crate) fn sent(&self, colour: [f32; 3], nowhere: bool) -> Color {
        let sent = picked(colour.map(f64::from));
        if nowhere {
            blend(sent, self.ground, VEIL)
        } else {
            sent
        }
    }

    /// The colour of `fill`, with `ink` for activity; `nowhere` where the strip's sends go nowhere.
    fn colour(&self, fill: Fill, ink: Color, nowhere: bool) -> Color {
        match fill {
            Fill::Ink => ink,
            Fill::Value | Fill::Edge if nowhere => self.mid,
            Fill::Value => self.value,
            Fill::Mid => self.mid,
            Fill::Dim => self.dim,
            Fill::Pale | Fill::Edge => self.pale,
            Fill::Face => self.face,
            Fill::Sent(colour) => self.sent(colour, nowhere),
        }
    }
}

/// Paint `score`, its activity in `ink`.
pub(crate) fn paint(
    frame: &mut Frame,
    bounds: Rectangle,
    score: &Score,
    inks: &Inks,
    ink: Color,
    nowhere: bool,
) {
    for piece in pieces(bounds, score) {
        let colour = faded(inks.colour(piece.fill, ink, nowhere), piece.alpha);
        frame.fill_rectangle(piece.rect.position(), piece.rect.size(), colour);
    }
}

#[cfg(test)]
mod tests;
