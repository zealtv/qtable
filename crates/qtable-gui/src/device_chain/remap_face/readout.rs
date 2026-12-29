//! What the face reads out: a number as it came or left, its place on a row's bar, and the message at the
//! foot (`sends /pad/xy 806 313`). It reads and never sends.
use super::{Last, number_of};
use crate::app::App;
use crate::control::path_readout::{Boxed, Note, Sends};
use crate::control::pixels::Canvas;
use crate::control::steady::Room;
use crate::control::{ControlKind, Interaction, Slider, State, Theme};
use crate::inspector::message_line::{self, Argument, ArgumentInk, Line, Value};
use iced::widget::canvas::{Geometry, Program};
use iced::{Element, Length, Rectangle, Renderer, mouse};
use qtable_engine::model::{
    Device, OscAddress, OscArgument, RemapDevice, RemapOutside, RemapRow, RemapType, Rgba, TrackId,
    format_float,
};
use qtable_engine::remap::{leaves_alone, part_address};
use qtable_engine::sent::{OscMessage, OscType};

/// What stands for a number before a message came.
pub(super) const NONE: &str = "\u{2014}";

/// A stored bound as its box writes it: whole for a row whose numbers leave whole, where it is.
pub(super) fn stored(value: f64, as_type: RemapType) -> String {
    if as_type == RemapType::Int && value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format_float(value, None)
    }
}

/// A number a lane may move, as its box writes it: with up to four decimals, since a lane gives it many.
pub(super) fn moving(value: f64, as_type: RemapType) -> String {
    if as_type == RemapType::Int && value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format_float(value, Some(4))
    }
}

/// How many decimals tell about a hundredth of a range, so that a moving number keeps its length.
fn decimals([from, to]: [f64; 2]) -> usize {
    match (to - from).abs() {
        0.0 => 2,
        span if span < 0.1 => 4,
        span if span < 1.0 => 3,
        span if span < 100.0 => 2,
        _ => 1,
    }
}

/// An argument that holds a number, as a row reads it beside others from `range`.
pub(super) fn number(argument: Option<&OscType>, range: [f64; 2]) -> String {
    match argument {
        Some(OscType::Int(value)) => value.to_string(),
        Some(OscType::Float(value)) => format!("{value:.*}", decimals(range)),
        _ => NONE.to_owned(),
    }
}

/// Where the number that came in stands between In Start and In End, 0 to 1. None before one came.
pub(super) fn place(row: &RemapRow, came: Option<&OscType>) -> Option<f64> {
    let value = number_of(came)?;
    let [from, to] = row.input;
    Some(if from == to {
        f64::from(value >= from)
    } else {
        ((value - from) / (to - from)).clamp(0.0, 1.0)
    })
}

/// A row's bar, painted as a slider's is; nothing takes hold of it.
struct Bar {
    slider: Slider,
    theme: Theme,
    state: State,
}

pub(super) fn bar<'a, M: 'a>(theme: Theme, place: Option<f64>, on: bool) -> Element<'a, M> {
    let bar = Bar {
        slider: Slider {
            fraction: place.unwrap_or(0.0),
            ..Slider::default()
        },
        theme,
        state: State {
            inactive: !on,
            ..State::default()
        },
    };
    Canvas::new(theme.pixels, bar)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

impl<M> Program<M> for Bar {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame =
            crate::control::pixels::Frame::new(renderer, self.theme.pixels, bounds.size());
        let look = self.slider.look(&self.theme, self.state, Interaction::Idle);
        self.slider
            .paint(&mut frame, Rectangle::with_size(bounds.size()), &look);
        vec![frame.into_geometry()]
    }
}

/// The first message that one leaves as, of those its rows' addresses make of it.
pub(super) struct FirstOut<'a> {
    pub(super) address: String,
    /// Each with its place in the message that came, counted from 1.
    pub(super) arguments: Vec<(usize, &'a OscType)>,
    /// How many more leave with it.
    pub(super) more: usize,
}

pub(super) fn first_out<'a>(remap: &RemapDevice, left: &'a OscMessage) -> FirstOut<'a> {
    let alone = |row: &&RemapRow| leaves_alone(row, left).is_some();
    let alone: Vec<_> = remap.rows.iter().filter(alone).collect();
    let mut arguments: Vec<_> = (1..).zip(&left.args).collect();
    let goes = |at: usize| alone.iter().any(|row| usize::from(row.argument) == at);
    match alone.first() {
        // Every number has an address of its own, and nothing else is left.
        Some(row) if arguments.iter().all(|(at, _)| goes(*at)) => {
            arguments.retain(|(at, _)| *at == usize::from(row.argument));
            FirstOut {
                address: part_address(&left.addr, row),
                arguments,
                more: alone.len() - 1,
            }
        }
        _ => {
            arguments.retain(|(at, _)| !goes(*at));
            FirstOut {
                address: left.addr.clone(),
                arguments,
                more: alone.len(),
            }
        }
    }
}

/// What the foot says.
#[derive(Debug, PartialEq)]
pub(super) enum Foot {
    Sends(Box<Line>, Boxed),
    Says(&'static str),
}

pub(super) fn foot(
    app: &App,
    device: &Device,
    remap: &RemapDevice,
    track: TrackId,
    last: Option<&Last>,
) -> Foot {
    if !crate::device_chain::shown_on(app, device) {
        return Foot::Says("Off: everything passes as it came");
    }
    if remap.rows.is_empty() && remap.send_as.is_empty() {
        return Foot::Says("Everything passes as it came");
    }
    let Some(last) = last else {
        return Foot::Says("Nothing it picks has passed yet");
    };
    let first = first_out(remap, &last.left);
    let arguments = first.arguments.into_iter().filter_map(|(at, argument)| {
        let row = u8::try_from(at).ok().and_then(|at| remap.row(at));
        let (value, shown, room) = match argument {
            OscType::Float(value) => {
                let range = row.map_or([0.0, 1.0], RemapRow::out_span);
                let shown = format!("{value:.*}", decimals(range));
                (OscArgument::Float(*value), Some(shown), room(remap, row, 0))
            }
            OscType::Int(value) => (OscArgument::Int(*value), None, room(remap, row, 1)),
            OscType::String(text) => (OscArgument::String(text.clone()), None, Room::Own),
            OscType::Bool(on) => (OscArgument::Bool(*on), None, Room::Own),
            OscType::Color(c) => {
                let colour = Rgba([c.red, c.green, c.blue, c.alpha]);
                (OscArgument::Colour(colour), None, Room::Own)
            }
            _ => return None,
        };
        Some(Argument {
            name: String::new(),
            tag: value.type_tag().into(),
            value: Value::Sent(value),
            ink: ArgumentInk::Text,
            variable: None,
            shown,
            room,
        })
    });
    let address = OscAddress::Absolute(first.address);
    let line = message_line::of_template(app.project(), track, &address, arguments.collect());
    let boxed = Boxed {
        sends: Sends::Always,
        note: match first.more {
            0 => None,
            1 => Some(Note::Next("+1 message".into())),
            more => Some(Note::Next(format!("+{more} messages"))),
        },
        ..Boxed::default()
    };
    Foot::Sends(Box::new(line), boxed)
}

/// The room a row's number keeps on the line while it changes, if anything holds it to a range, which nothing
/// does on an open row. `whole` is 1 for a number that leaves whole.
fn room(remap: &RemapDevice, row: Option<&RemapRow>, whole: usize) -> Room {
    match row {
        Some(row) if remap.outside == RemapOutside::Clamp && !row.open => {
            let range = row.out_span();
            Room::number(range, if whole == 1 { 0 } else { decimals(range) })
        }
        _ => Room::Own,
    }
}
