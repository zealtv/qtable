//! The face's cells and their heights, on the device design grid
//! (as of 2026-12-04): 118 px cells with an 18 px title strip, a labelled row 14 + 2 + 20 px, a
//! slider or toggle row 20 px, rows 2 px apart, numeric pairs as two 53 px halves.
//!
//! Four columns of one cell each: Points, Space, Motion and View. Every cell fills the body's
//! height, so the cells of a band share one height and the Motion cell keeps its outline in every
//! mode. The Motion cell shows the chosen mode's parameters as a page; its chooser sits in the
//! cell's title strip. One table says which parameter sits where; the view draws it and the tests
//! check what it promises (every parameter has one home, every cell fits the body, a mode's page
//! holds only that mode's parameters).
use crate::style::detail;
use qtable_engine::model::{Control, ParticleMotion, ParticleParameter as P};

/// One row of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::device_chain) enum Row {
    One(P),
    /// Two parameters sharing a row as halves.
    Pair(P, P),
}

#[cfg(test)]
impl Row {
    /// The row's parameters, left to right.
    pub(in crate::device_chain) fn parameters(self) -> Vec<P> {
        match self {
            Self::One(parameter) => vec![parameter],
            Self::Pair(a, b) => vec![a, b],
        }
    }
}

/// What a cell holds.
#[derive(Clone, Copy, Debug)]
pub(in crate::device_chain) enum Body {
    /// Rows of parameters.
    Rows(&'static [Row]),
    /// One page of rows for each motion mode, the chosen mode's showing. The chooser is the
    /// Motion parameter itself, drawn in the cell's title strip.
    Pages {
        chooser: P,
        pages: &'static [(ParticleMotion, &'static [Row])],
    },
    /// The display of the points and the stream's health counts.
    View,
}

/// A titled cell.
#[derive(Clone, Copy, Debug)]
pub(in crate::device_chain) struct Cell {
    pub title: &'static str,
    pub body: Body,
}

use Row::{One, Pair};

const DRIFT: &[Row] = &[One(P::DriftSpeed), One(P::DriftWander)];
const BOUNCE: &[Row] = &[One(P::BounceSpeed), One(P::BounceHeadingSpread)];
const ORBIT: &[Row] = &[
    One(P::OrbitPeriod),
    One(P::OrbitCentreX),
    One(P::OrbitCentreY),
    One(P::OrbitRadius),
    One(P::OrbitPhaseSpread),
];
const FLOCK: &[Row] = &[
    One(P::FlockSpeedLimit),
    One(P::FlockSeparation),
    One(P::FlockAlignment),
    One(P::FlockCohesion),
    One(P::FlockHeading),
];

/// The face's columns, left to right; the cells of a column stack from the top.
pub(in crate::device_chain) const COLUMNS: &[&[Cell]] = &[
    &[Cell {
        title: "Points",
        body: Body::Rows(&[
            Pair(P::Count, P::Clear),
            One(P::Size),
            One(P::SizeSpread),
            Pair(P::ExpandIn, P::ShrinkOut),
        ]),
    }],
    &[Cell {
        title: "Space",
        body: Body::Rows(&[
            One(P::Edges),
            One(P::CentreX),
            One(P::CentreY),
            One(P::Spread),
        ]),
    }],
    &[Cell {
        title: "Motion",
        body: Body::Pages {
            chooser: P::Motion,
            pages: &[
                (ParticleMotion::Drift, DRIFT),
                (ParticleMotion::Bounce, BOUNCE),
                (ParticleMotion::Orbit, ORBIT),
                (ParticleMotion::Flock, FLOCK),
            ],
        },
    }],
    &[Cell {
        title: "View",
        body: Body::View,
    }],
];

/// The expanded editor's Output cell holds these two after its Form, as one row: how often the
/// stream sends, and how often it repeats while still. They stay parameters, drawn by the face's
/// own control so their automation marks, mapping and context menu come along.
pub(in crate::device_chain) const OUTPUT_ROW: Row = Pair(P::Rate, P::KeepAlive);

impl Body {
    /// The rows showing while `motion` is chosen: the page's, or the cell's own.
    pub(in crate::device_chain) fn rows(&self, motion: ParticleMotion) -> &'static [Row] {
        match self {
            Self::Rows(rows) => rows,
            Self::Pages { pages, .. } => pages
                .iter()
                .find(|(mode, _)| *mode == motion)
                .map_or(&[], |(_, rows)| rows),
            Self::View => &[],
        }
    }

    /// Every parameter the cell can draw, the chooser first.
    #[cfg(test)]
    pub(in crate::device_chain) fn parameters(&self) -> Vec<P> {
        match self {
            Self::Rows(rows) => rows.iter().flat_map(|row| row.parameters()).collect(),
            Self::Pages { chooser, pages } => std::iter::once(*chooser)
                .chain(
                    pages
                        .iter()
                        .flat_map(|(_, rows)| rows.iter().flat_map(|row| row.parameters())),
                )
                .collect(),
            Self::View => Vec::new(),
        }
    }
}

/// Every parameter the collapsed face draws, in column order.
#[cfg(test)]
pub(in crate::device_chain) fn face_parameters() -> Vec<P> {
    COLUMNS
        .iter()
        .flat_map(|column| column.iter())
        .flat_map(|cell| cell.body.parameters())
        .collect()
}

/// The title the parameters of a cell's rows are named under: "Orbit Radius" on the Orbit page
/// reads "Radius". A shared cell names them under its own title.
pub(in crate::device_chain) fn page_title(cell: &Cell, motion: ParticleMotion) -> &'static str {
    match cell.body {
        Body::Pages { .. } => motion.label(),
        _ => cell.title,
    }
}

/// Number boxes and enums carry their label in a 14 px row above; sliders and toggles name
/// themselves.
pub(in crate::device_chain) fn has_label_row(parameter: P) -> bool {
    matches!(parameter.control(), Control::NumberBox | Control::Enum)
}

/// The sizes the tests hold the view to: the grid in numbers.
#[cfg(test)]
impl Row {
    pub(in crate::device_chain) fn height(self) -> f32 {
        if self.parameters().into_iter().any(has_label_row) {
            detail::DEVICE_LABELLED_ROW
        } else {
            detail::CONTROL_HEIGHT
        }
    }
}

/// The height of rows stacked 2 px apart.
#[cfg(test)]
pub(in crate::device_chain) fn rows_height(heights: impl IntoIterator<Item = f32>) -> f32 {
    let mut count = 0.0;
    let total: f32 = heights.into_iter().inspect(|_| count += 1.0).sum();
    total + (count - 1.0f32).max(0.0) * detail::DEVICE_ROW_GAP
}

/// A cell around `rows_height`: its edge, strip, the gap under the strip and its padding.
#[cfg(test)]
pub(in crate::device_chain) fn cell_around(rows: f32) -> f32 {
    2.0 * detail::DEVICE_CELL_EDGE
        + detail::DEVICE_CELL_STRIP
        + detail::DEVICE_ROW_GAP
        + rows
        + detail::DEVICE_CELL_PADDING
}

/// The View cell's rows: the display, a rule with 4 px on each side, and the two count lines.
#[cfg(test)]
pub(in crate::device_chain) const VIEW_ROWS: f32 = detail::PARTICLES_DISPLAY_HEIGHT
    + 2.0 * detail::CONTROL_GAP
    + detail::DEVICE_CELL_EDGE
    + super::readout::ROWS_HEIGHT;

#[cfg(test)]
impl Cell {
    /// The rows of the cell's tallest page, which sets what it needs: the Motion cell keeps one
    /// size for every mode.
    pub(in crate::device_chain) fn rows_needed(&self) -> f32 {
        match self.body {
            Body::View => VIEW_ROWS,
            _ => ParticleMotion::ALL
                .into_iter()
                .map(|motion| rows_height(self.body.rows(motion).iter().map(|row| row.height())))
                .fold(0.0, f32::max),
        }
    }

    /// What the cell needs, the least it can be: it is drawn as tall as the body.
    pub(in crate::device_chain) fn needed(&self) -> f32 {
        cell_around(self.rows_needed())
    }
}

/// The room for cells in a body: its height less the 4 px inset above and below.
#[cfg(test)]
pub(in crate::device_chain) const BODY: f32 =
    detail::DEVICE_BODY_HEIGHT - 2.0 * detail::DEVICE_BODY_INSET;

/// The face's width: its columns, 4 px apart, and the body's inset on each side.
pub(in crate::device_chain) fn face_width() -> f32 {
    let columns = COLUMNS.len() as f32;
    columns * detail::DEVICE_CELL_WIDTH
        + (columns - 1.0) * detail::CONTROL_GAP
        + 2.0 * detail::DEVICE_BODY_INSET
}
