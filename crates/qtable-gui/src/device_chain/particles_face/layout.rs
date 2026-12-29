//! Where everything on the face stands (designed 2026-12-23), in px from the body's top left: the
//! picture, then three open columns, SPACE, POINTS and MOTION, each a heading over its rule with 12 px of
//! bare body between them, and the foot line under all four.
//!
//! SPACE and POINTS share three rows, 42 px apart: a 14 px label, 2 px and a 20 px field. Every column
//! ends at the picture's lower edge. One table says which parameter stands where; the view draws it and
//! the tests check what it promises. A mode changes SPACE's words and, between its tabs and its last row,
//! MOTION; nothing else moves, and a value moves nothing.
use crate::style::detail;
use iced::alignment::Horizontal;
use iced::{Rectangle, Size};
use qtable_engine::model::{ParticleMotion as Mode, ParticleParameter as P};

const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

/// Body edge to the picture and the foot line.
const INSET: f32 = detail::DEVICE_BODY_INSET;
/// Between two columns.
#[cfg(test)]
pub(super) const GUTTER: f32 = 12.0;
/// The foot of every column.
#[cfg(test)]
pub(super) const COLUMN_FOOT: f32 = PICTURE.y + PICTURE.height;

/// The face's width.
pub(in crate::device_chain) const WIDTH: f32 = 676.0;

/// The picture and the three columns.
pub(in crate::device_chain) const COLUMNS: usize = 4;

pub(super) const PICTURE: Rectangle = at(
    INSET,
    INSET,
    detail::PARTICLES_DISPLAY_WIDTH,
    detail::PARTICLES_DISPLAY_HEIGHT,
);

/// The headings, as wide as their columns.
pub(super) const HEADINGS: [(&str, Rectangle); 3] = [
    ("SPACE", heading(196.0, 110.0)),
    ("POINTS", heading(318.0, 110.0)),
    ("MOTION", heading(440.0, 232.0)),
];

const fn heading(x: f32, width: f32) -> Rectangle {
    let height = crate::control::device_layout::HEADING_HEIGHT;
    at(x, INSET, width, height)
}

/// The line that says what the ring and the cross do.
pub(super) const SAY: Rectangle = at(196.0, 19.0, 110.0, LABEL);
/// Between where points are and how they come and go.
pub(super) const SPACE_RULE: Rectangle = at(196.0, 101.0, 110.0, 1.0);
/// The keys that take Count down and up by one.
pub(super) const STEPS: [Rectangle; 2] =
    [at(375.0, 35.0, 26.0, FIELD), at(402.0, 35.0, 26.0, FIELD)];

pub(super) const FOOT: Rectangle = at(
    INSET,
    detail::DEVICE_BODY_HEIGHT - INSET - crate::control::device_layout::FOOT_HEIGHT,
    WIDTH - 2.0 * INSET,
    crate::control::device_layout::FOOT_HEIGHT,
);

const LABEL: f32 = detail::DEVICE_LABEL_ROW;
const FIELD: f32 = detail::CONTROL_HEIGHT;
/// The two halves of a column's pair.
const HALF: f32 = detail::DEVICE_NUMBER_WIDTH;

/// How the face draws a parameter, whatever control a mapping or a list of parameters goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Draw {
    /// Its name inside, at the left.
    Slider,
    Number,
    /// A knob over its value.
    Dial,
    /// A small knob beside its value.
    SmallDial,
    Tabs,
    Dropdown,
    /// A named key that stays down.
    Key,
}

pub(super) fn draw(parameter: P) -> Draw {
    match parameter {
        P::Spread | P::OrbitRadius | P::FlockHeading => Draw::Slider,
        P::Size => Draw::SmallDial,
        P::Motion => Draw::Tabs,
        P::Edges => Draw::Dropdown,
        P::Clear => Draw::Key,
        P::DriftSpeed
        | P::DriftWander
        | P::BounceSpeed
        | P::BounceHeadingSpread
        | P::OrbitPhaseSpread
        | P::FlockSpeedLimit
        | P::FlockSeparation
        | P::FlockAlignment
        | P::FlockCohesion => Draw::Dial,
        P::Count
        | P::SizeSpread
        | P::ExpandIn
        | P::ShrinkOut
        | P::OrbitCentreX
        | P::OrbitCentreY
        | P::OrbitPeriod
        | P::CentreX
        | P::CentreY
        | P::Rate
        | P::KeepAlive => Draw::Number,
    }
}

/// A parameter on the face.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    pub parameter: P,
    pub name: &'static str,
    /// Where its name stands, and to which side; none for a control that holds its own.
    pub label: Option<(Rectangle, Horizontal)>,
    pub place: Rectangle,
}

const fn inside(parameter: P, name: &'static str, place: Rectangle) -> Part {
    Part {
        parameter,
        name,
        label: None,
        place,
    }
}

/// A field under its label, `y` the label's top.
const fn field(parameter: P, name: &'static str, x: f32, y: f32) -> Part {
    Part {
        parameter,
        name,
        label: Some((at(x, y, HALF, LABEL), Horizontal::Left)),
        place: at(x, y + LABEL + detail::LABEL_GAP, HALF, FIELD),
    }
}

/// The top of the dials' names, and of their knobs, which touch them.
const DIALS: f32 = 47.0;

/// How wide a dial is: its knob, with room at the sides for a long value.
const DIAL: f32 = 50.0;

/// A dial under its name, which has `width` round the knob's middle.
const fn dial(parameter: P, name: &'static str, middle: f32, width: f32) -> Part {
    let height = crate::control::dial::UNDER_HEIGHT;
    Part {
        parameter,
        name,
        label: Some((
            at(middle - width / 2.0, DIALS, width, LABEL),
            Horizontal::Center,
        )),
        place: at(middle - DIAL / 2.0, DIALS + LABEL, DIAL, height),
    }
}

/// The middles of a mode's two dials: the thirds of MOTION.
const THIRDS: [f32; 2] = [517.0, 595.0];

/// The line over Spread, which reads into it: what the ring means in `mode`.
pub(super) fn say(mode: Mode) -> &'static str {
    match mode {
        Mode::Drift => "Start and stay within",
        Mode::Bounce | Mode::Flock => "Points start within",
        Mode::Orbit => "Points circle at",
    }
}

/// Everything the face draws while `mode` is chosen, in the order Tab takes it. Orbit's own ring and
/// centre stand where Spread's and Centre's do in the others.
pub(super) fn parts(mode: Mode) -> Vec<Part> {
    let ring = at(196.0, 35.0, 110.0, FIELD);
    let mut parts = match mode {
        Mode::Orbit => vec![
            inside(P::OrbitRadius, "Radius", ring),
            field(P::OrbitCentreX, "Orbit X", 196.0, 61.0),
            field(P::OrbitCentreY, "Orbit Y", 253.0, 61.0),
        ],
        Mode::Drift | Mode::Bounce | Mode::Flock => vec![
            inside(P::Spread, "Spread", ring),
            field(P::CentreX, "Centre X", 196.0, 61.0),
            field(P::CentreY, "Centre Y", 253.0, 61.0),
        ],
    };
    parts.extend([
        field(P::ExpandIn, "Expand In", 196.0, 106.0),
        field(P::ShrinkOut, "Shrink Out", 253.0, 106.0),
        field(P::Count, "Count", 318.0, 19.0),
        Part {
            parameter: P::Size,
            name: "Size",
            label: Some((at(318.0, 61.0, 30.0, LABEL), Horizontal::Left)),
            place: at(318.0, 74.0, HALF, 26.0),
        },
        // Wider than its box, so it ends where the box does.
        Part {
            parameter: P::SizeSpread,
            name: "Size Spread",
            label: Some((at(358.0, 61.0, 70.0, LABEL), Horizontal::Right)),
            place: at(375.0, 77.0, HALF, FIELD),
        },
        inside(P::Clear, "Clear points", at(318.0, 103.0, 110.0, 39.0)),
        inside(P::Motion, "Motion", at(440.0, 20.0, 232.0, FIELD)),
    ]);
    let [left, right] = THIRDS;
    match mode {
        Mode::Drift => parts.extend([
            dial(P::DriftSpeed, "Speed", left, 78.0),
            dial(P::DriftWander, "Wander", right, 78.0),
        ]),
        Mode::Bounce => parts.extend([
            dial(P::BounceSpeed, "Speed", left, 78.0),
            dial(P::BounceHeadingSpread, "Heading Spread", right, 78.0),
        ]),
        Mode::Orbit => parts.extend([
            Part {
                parameter: P::OrbitPeriod,
                name: "Period",
                label: Some((at(left - 39.0, DIALS, 78.0, LABEL), Horizontal::Center)),
                place: at(487.0, 69.0, 60.0, FIELD),
            },
            dial(P::OrbitPhaseSpread, "Phase Spread", right, 78.0),
        ]),
        Mode::Flock => parts.extend([
            dial(P::FlockSpeedLimit, "Speed Limit", 471.0, 62.0),
            dial(P::FlockSeparation, "Separation", 534.0, 58.0),
            dial(P::FlockAlignment, "Alignment", 592.0, 54.0),
            dial(P::FlockCohesion, "Cohesion", 647.0, 50.0),
        ]),
    }
    parts.push(Part {
        parameter: P::Edges,
        name: "Edges",
        label: Some((at(440.0, 122.0, 34.0, FIELD), Horizontal::Left)),
        place: at(478.0, 122.0, 72.0, FIELD),
    });
    if mode == Mode::Flock {
        let heading = at(558.0, 122.0, 114.0, FIELD);
        parts.push(inside(P::FlockHeading, "Heading", heading));
    }
    parts
}

/// What stands round a number while it isn't typed at.
pub(super) fn around(parameter: P) -> [&'static str; 2] {
    match parameter {
        P::ExpandIn | P::ShrinkOut | P::OrbitPeriod => ["", " s"],
        P::Rate | P::KeepAlive => ["", " Hz"],
        P::SizeSpread => ["± ", ""],
        _ => [""; 2],
    }
}

/// Whether the parameter is read only when a point starts, which its dial's dashed arc says.
pub(super) fn only_starts(parameter: P) -> bool {
    parameter == P::BounceHeadingSpread
}

pub(super) const BODY: Size = Size::new(WIDTH, detail::DEVICE_BODY_HEIGHT);

/// In the open editor's first row, beside Form: how often the stream sends, and how often it repeats while
/// still. They are parameters, drawn as the face draws its own.
pub(super) const OUTPUT: [Part; 2] = [
    in_first_row(P::Rate, "Rate", 224.0),
    in_first_row(P::KeepAlive, "Keep-alive", 288.0),
];

const fn in_first_row(parameter: P, name: &'static str, x: f32) -> Part {
    Part {
        parameter,
        name,
        label: Some((at(x, 6.0, 60.0, LABEL), Horizontal::Left)),
        place: at(x, 22.0, 60.0, FIELD),
    }
}
