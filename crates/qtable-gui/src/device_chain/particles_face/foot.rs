//! The line at the foot of the face (decided 2026-12-23): `sends`, the Update message with a box per
//! argument, and at its right end, always, the stream's health counts, with how much goes out before
//! them. The three parts keep their places, so a value that changes moves nothing: each has the room it can
//! need, and how much goes out is told whole, short or not at all by what it takes with `MAX_POINTS` points
//! at the highest Rate.
//!
//! A box filled from a point shows a dot in the points' ink and the field's name. While the pointer is
//! on a point in the display the line reads that point's message with its values now; `vx` and `vy`
//! keep their names, since the engine's view of the points doesn't carry them. While nothing goes out
//! the line says why, with no message and no `sends`. While the editor is open, which shows the message, the
//! line says only how much goes out, or reads the point under the pointer. It reads and never sends.
use super::display::Standing;
use super::readout;
use crate::app::App;
use crate::control::device_layout;
use crate::control::help::Help;
use crate::control::path_readout::{Boxed, Note, Sends};
use crate::control::points_display::Dot;
use crate::control::steady::{BLANK, Room};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::ControlId;
use crate::info::Id;
use crate::inspector::message_line::{self, Argument, ArgumentInk, Line, Value};
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{container, row, text};
use iced::{Element, Length};
use qtable_engine::model::{
    Device, MAX_POINTS, OscArgument, ParticleBounds, ParticleForm, ParticleParameter as P,
    ParticlesDevice, PointField, TemplateArgument, TrackId,
};

/// What the line says.
#[derive(Debug, PartialEq)]
pub(super) enum Foot {
    Sends(Box<Line>, Boxed),
    /// While the editor shows the message: only how much goes out.
    Much(String),
    /// Nothing goes out, and why.
    Nothing(&'static str),
}

/// Why nothing goes out: the device's standing, or no point. Points that Clear shrinks out still
/// send until the last has gone.
fn nothing(standing: Option<Standing>, points: usize, any: bool) -> Option<&'static str> {
    match standing {
        Some(Standing::Faulted) => Some("Faulted: nothing is sent until the device is edited"),
        Some(Standing::Off) => Some("Off: nothing is sent"),
        Some(Standing::Muted) => Some("Muted: nothing is sent"),
        Some(Standing::Held) => Some("Held: nothing is sent until Play"),
        Some(Standing::Cleared) if !any => Some("Cleared: nothing is sent"),
        None if points == 0 => Some("No points: nothing is sent"),
        Some(Standing::Cleared) | None => None,
    }
}

/// The line for the device as it stands now.
pub(super) fn line(
    app: &App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
    standing: Option<Standing>,
) -> Foot {
    let settings = &particles.settings;
    let shown = |parameter: P| super::shown(app, track, device.id, particles, parameter);
    let dots = app.points.dots(device.id);
    // Before the first view arrives, as many as Count asks for.
    let points = match dots.len() {
        0 => shown(P::Count).round().max(0.0) as usize,
        some => some,
    };
    if let Some(why) = nothing(standing, points, !dots.is_empty()) {
        return Foot::Nothing(why);
    }
    if !crate::device_chain::goes_out(app, device.id) {
        return Foot::Nothing("No output: nothing is sent");
    }
    let on = super::points::pointed(app, device.id);
    let template = &settings.update;
    let frame = settings.form == ParticleForm::Frame;
    if device.expanded && on.is_none() {
        let rate = shown(P::Rate);
        return Foot::Much(much(frame, points, template.arguments.len(), rate));
    }
    let mut arguments = Vec::with_capacity(1 + template.arguments.len());
    if frame {
        let count = OscArgument::Int(points as i32);
        arguments.push(Argument {
            room: Room::number([0.0, MAX_POINTS as f64], 0),
            ..argument("count", Some("count"), Value::Sent(count), None)
        });
    }
    let decimals = decimals(settings.bounds.size_scale());
    arguments.extend(template.arguments.iter().map(|a| match a {
        TemplateArgument::Constant(value) => argument("", None, Value::Sent(value.clone()), None),
        TemplateArgument::Point { field, value_type } => {
            let id = |slot: usize| super::points::id(settings, slot);
            let sent = on.and_then(|(slot, dot)| sent(*field, slot, dot, id(slot)));
            match sent.map(|sent| sent.convert(*value_type)) {
                Some(sent) => {
                    let number = match &sent {
                        OscArgument::Float(v) => Some(format!("{v:.decimals$}")),
                        _ => None,
                    };
                    Argument {
                        room: room(*field, &settings.bounds, &sent, decimals),
                        ..argument(field.name(), Some(field.name()), Value::Sent(sent), number)
                    }
                }
                None => Argument {
                    ink: ArgumentInk::Point,
                    ..argument(field.name(), None, Value::Unset, None)
                },
            }
        }
    }));
    let boxed = Boxed {
        name: on.map(|(slot, _)| format!("point {}", super::points::id(settings, slot))),
        // Short of room it goes before the address does, which says more here.
        sends: Sends::WithRoom,
        keeps_name: false,
        note: Some(match on {
            Some(_) => Note::Next("now".to_owned()),
            None => {
                let count = shown(P::Count).round().max(0.0) as usize;
                note(
                    frame,
                    [points, count],
                    template.arguments.len(),
                    shown(P::Rate),
                )
            }
        }),
    };
    let line = message_line::of_template(app.project(), track, &template.address, arguments);
    Foot::Sends(Box::new(line), boxed)
}

/// What a point sends for `field`, or None for a field the engine's view doesn't carry.
fn sent(field: PointField, slot: usize, dot: Dot, id: i32) -> Option<OscArgument> {
    match field {
        PointField::Id => Some(OscArgument::Int(id)),
        PointField::Slot => Some(OscArgument::Int(slot as i32)),
        PointField::X => Some(OscArgument::Float(dot.x)),
        PointField::Y => Some(OscArgument::Float(dot.y)),
        PointField::Size => Some(OscArgument::Float(dot.size)),
        PointField::Vx | PointField::Vy => None,
    }
}

fn argument(name: &str, from: Option<&str>, value: Value, shown: Option<String>) -> Argument {
    let tag = match &value {
        Value::Sent(sent) => sent.type_tag().into(),
        _ => String::new(),
    };
    Argument {
        name: name.to_owned(),
        tag,
        value,
        ink: ArgumentInk::Text,
        variable: from.map(str::to_owned),
        shown,
        room: Room::Own,
    }
}

/// The room `sent`, a point's `field`, keeps while the point moves within `bounds`. Its Id and its Slot stay
/// as they are.
fn room(field: PointField, bounds: &ParticleBounds, sent: &OscArgument, decimals: usize) -> Room {
    let range = match field {
        PointField::X => [bounds.x_min, bounds.x_max],
        PointField::Y => [bounds.y_min, bounds.y_max],
        PointField::Size => [0.0, bounds.size_scale()],
        PointField::Id | PointField::Slot | PointField::Vx | PointField::Vy => return Room::Own,
    };
    match sent {
        OscArgument::Float(_) => Room::number(range, decimals),
        OscArgument::Int(_) => Room::number(range, 0),
        other => Room::unbounded(other),
    }
}

/// How many decimals tell a thousandth of a room `span` wide, so a moving value keeps its length.
fn decimals(span: f64) -> usize {
    (3.0 - span.log10().floor()).clamp(0.0, 6.0) as usize
}

/// The most that goes out, since points that stand still go out only at Keep-alive:
/// `12 points × 25 Hz = up to 300 a second`, or for one message a tick `1 message of 61 arguments × 25 Hz`.
fn much(frame: bool, points: usize, arguments: usize, rate: f64) -> String {
    let hz = (rate * 100.0).round() / 100.0;
    if frame {
        let arguments = 1 + points * arguments;
        let noun = plural(arguments, "argument");
        return format!("1 message of {arguments} {noun} × {hz} Hz");
    }
    let noun = plural(points, "point");
    let second = a_second(points, rate);
    format!("{points} {noun} × {hz} Hz = up to {second} a second")
}

/// How many messages `points` make at `rate`, to one decimal.
fn a_second(points: usize, rate: f64) -> f64 {
    (points as f64 * rate * 10.0).round() / 10.0
}

/// `much` at the line's end. Short of room, without the first noun. Its numbers are filled up to the digits
/// they have with `count` points, so that a point more or less moves none of it.
pub(super) fn note(frame: bool, [points, count]: [usize; 2], arguments: usize, rate: f64) -> Note {
    let forms = |points: usize, rate: f64| {
        let whole = much(frame, points, arguments, rate);
        let short = if frame {
            whole.replacen("1 message of ", "", 1)
        } else {
            whole.replacen(&format!(" {}", plural(points, "point")), "", 1)
        };
        [whole, short]
    };
    let now = forms(points, rate);
    let full = forms(points.max(count), rate);
    let [whole, short] = std::array::from_fn(|form| filled(&now[form], &full[form]));
    // A rate with two decimals, which reads wider than the highest.
    let widest = forms(
        MAX_POINTS,
        P::Rate.spec(&ParticleBounds::default()).max - 0.01,
    );
    Note::End {
        whole,
        short,
        widest,
    }
}

/// `text` with each number that is shorter than the one in its place in `full` filled up at its front.
fn filled(text: &str, full: &str) -> String {
    let whole = |word: &str| word.split('.').next().map_or(0, str::len);
    let number = |word: &str| word.starts_with(|c: char| c.is_ascii_digit());
    let words = text.split(' ').zip(full.split(' ')).map(|(word, full)| {
        let short = if number(word) && number(full) {
            whole(full).saturating_sub(whole(word))
        } else {
            0
        };
        BLANK.to_string().repeat(short) + word
    });
    words.collect::<Vec<_>>().join(" ")
}

fn plural(count: usize, noun: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{noun}{end}")
}

/// How many messages the settings make, for the open editor: `3 points × 25 Hz = up to 75 messages a second`. It goes
/// by Count, whatever stands on the display now.
pub(super) fn messages_a_second(shown: super::view::Shown<'_>) -> String {
    let settings = &shown.particles.settings;
    let points = shown.value(P::Count).round().max(0.0) as usize;
    let rate = shown.value(P::Rate);
    let frame = settings.form == ParticleForm::Frame;
    let much = much(frame, points, settings.update.arguments.len(), rate);
    let one = a_second(points, rate) == 1.0;
    let messages = if one { "message" } else { "messages" };
    much.replace(" a second", &format!(" {messages} a second"))
}

/// Before the first text and after the last count.
const INSET: f32 = 8.0;
/// On each side of the line between the message's part and the counts.
const DIVIDER_GAP: f32 = 6.0;
/// Below plain text, so it shares the baseline of the message's line.
const RAISE: f32 = 2.0;

/// Plain words at the line's left.
fn words<'a>(words: String, ink: iced::Color) -> Element<'a, Message> {
    let words = text(words).size(detail::TEXT_SIZE).color(ink);
    container(words.wrapping(text::Wrapping::None))
        .padding(iced::Padding::ZERO.left(INSET).bottom(RAISE))
        .info(Id::ParticlesMessage, Message::Info)
}

/// The line and the counts, as wide as the face.
pub(super) fn view<'a>(
    app: &'a App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
    location: View,
    standing: Option<Standing>,
) -> Element<'a, Message> {
    let message: Element<'a, Message> = match line(app, device, particles, track, standing) {
        Foot::Sends(line, boxed) => {
            let owner = ControlOwner::Device(device.id);
            let id = ControlId::action(location, "particles-message", owner);
            let controls = app.controls();
            let line =
                message_line::boxed_readout(&controls, (id, Id::ParticlesMessage), &line, boxed);
            // The line brings 5 px of its own before its text.
            container(line)
                .padding(iced::Padding::ZERO.left(INSET - 5.0))
                .into()
        }
        Foot::Much(much) => words(much, app.theme.path_parent),
        Foot::Nothing(why) => words(why.to_owned(), app.theme.control_foreground),
    };
    let counts = readout::line(app, readout::counts(app, device.id));
    let line = row![
        container(message).width(Length::Fill).clip(true),
        container(counts)
            .padding(
                iced::Padding::ZERO
                    .left(DIVIDER_GAP)
                    .right(INSET)
                    .bottom(RAISE)
            )
            .info(Id::ParticlesHealth, Message::Info),
    ]
    .align_y(iced::Alignment::Center);
    device_layout::foot(app.theme, line)
}
