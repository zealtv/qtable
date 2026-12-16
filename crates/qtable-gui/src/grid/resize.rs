//! Dragging a column's title-bar edge resizes it, snapping to the sizes in `width`. A track's or
//! group's edge is the right end of its title; an output's and Main's the left end, since they
//! sit against the window's right side (Live's manual names Main's left edge). With several
//! columns selected, dragging a selected one resizes them all to one width; Option (Alt) resizes
//! every column of the region, as Live's Option-drag resizes every track. A double-click on the
//! edge does nothing, as in Live (checked 2026-12-16). Not an undo step: a width is view state.
use super::layout::Column;
use super::{Action, width};
use iced::widget::canvas;
use iced::{Point, mouse};
use qtable_engine::model::{Region, TrackId, TrackKind};

/// A right-edge grab zone reaches this far into its column, and `PAST_RIGHT` beyond its edge,
/// over the gap: 7 points in all, the zone the 2026-12-16 mockups drew.
const INSIDE_RIGHT: f32 = 3.0;
const PAST_RIGHT: f32 = 4.0;
/// A left-edge grab zone reaches this far into its column.
const INSIDE_LEFT: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Right,
    Left,
}

fn edge(col: &Column) -> Edge {
    if col.caps.region == Region::Tracks {
        Edge::Right
    } else {
        Edge::Left
    }
}

/// Whether `at`, in canvas coordinates, is on the grab zone of `col`, which starts at `x`. Only
/// the title row grabs; the group bands above a nested title don't.
pub(super) fn on_edge(col: &Column, x: f32, at: Point) -> bool {
    let title = col.title(x);
    if at.y < title.y || at.y >= col.header_h {
        return false;
    }
    match edge(col) {
        Edge::Right => {
            let end = x + col.width;
            at.x >= end - INSIDE_RIGHT && at.x < end + PAST_RIGHT
        }
        Edge::Left => at.x >= x && at.x < x + INSIDE_LEFT,
    }
}

/// The index of the column whose grab zone holds `at`, if any.
pub(super) fn edge_at(cols: &[Column], xs: &[f32], at: Point) -> Option<usize> {
    (0..cols.len()).find(|&i| on_edge(&cols[i], xs[i], at))
}

/// A resize in progress, from the press on an edge to its release.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drag {
    tracks: Vec<TrackId>,
    sizes: &'static [u16],
    edge: Edge,
    /// The pointer's window x at the press, and the pressed column's width then.
    origin: f32,
    start: f32,
    /// The width last asked for.
    width: u16,
}

impl Drag {
    /// A press at window x `origin` on `col`'s edge, resizing `tracks` (the pressed one among
    /// them) of `kind` from the pressed column's present `start` width.
    pub(super) fn new(
        col: &Column,
        kind: TrackKind,
        tracks: Vec<TrackId>,
        start: f32,
        origin: f32,
    ) -> Self {
        let sizes = width::sizes(kind);
        Self {
            tracks,
            sizes,
            edge: edge(col),
            origin,
            start,
            width: width::snap(sizes, start),
        }
    }
}

/// The columns a press on `pressed`'s edge resizes: every one in `all` with Option held, the
/// selected ones when `pressed` is among several selected, otherwise `pressed` alone.
pub(super) fn targets(
    pressed: TrackId,
    selected: impl Iterator<Item = TrackId>,
    all: impl Iterator<Item = TrackId>,
    every: bool,
) -> Vec<TrackId> {
    if every {
        return all.collect();
    }
    let selected: Vec<_> = selected.collect();
    if selected.len() > 1 && selected.contains(&pressed) {
        selected
    } else {
        vec![pressed]
    }
}

/// Follow the pointer while `drag` is held: each move that reaches another size asks for it,
/// and the release ends the drag. Move positions are window coordinates, as the press was.
pub(super) fn update(
    drag: &mut Option<Drag>,
    event: &canvas::Event,
) -> Option<canvas::Action<Action>> {
    let current = drag.as_mut()?;
    match event {
        canvas::Event::Mouse(mouse::Event::CursorMoved { position }) => {
            let moved = position.x - current.origin;
            let wanted = current.start
                + match current.edge {
                    Edge::Right => moved,
                    Edge::Left => -moved,
                };
            let size = width::snap(current.sizes, wanted);
            if size == current.width {
                return Some(canvas::Action::request_redraw());
            }
            current.width = size;
            Some(canvas::Action::publish(Action::ResizeColumns {
                tracks: current.tracks.clone(),
                width: size,
            }))
        }
        canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        | canvas::Event::Window(iced::window::Event::Unfocused) => {
            *drag = None;
            Some(canvas::Action::request_redraw().and_capture())
        }
        _ => None,
    }
}

/// The pointer over a grab zone or during a resize.
pub(super) const INTERACTION: mouse::Interaction = mouse::Interaction::ResizingHorizontally;
