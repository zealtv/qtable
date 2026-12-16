//! Contextual help is GUI state only; hovering never edits the set or commits a field.
//!
//! The protocol (ids, hover, wrappers) lives in the control layer, `control::help`; this
//! panel supplies the app's help ids (`registry::Id`) and subjects, and renders what hovers
//! report.
mod registry;

pub(crate) use crate::control::help::{Help, region, region_about, region_declaring, widget};
use crate::control::help::{HelpId, Source};
use crate::messages::Message;
use crate::style::detail::{HEADER_SIZE, INFO_VIEW_WIDTH, TEXT_SIZE};
use iced::widget::{column, container, scrollable, text};
use iced::{Element, Length};
use qtable_engine::model::{
    DeviceId, DeviceRef, EntryKey, EventRef, Expression, FieldKey, FieldRef, Gives,
    MessageArgument, MessageKey, MessageLane, OscAddress, ParameterKey, ParameterRef, PathLevel,
    PathVariable, Project, SceneId, Summary, TARGET_PATH, TargetView, TrackId, ValuePart,
    VariableKey,
};
pub(crate) use registry::Id;

pub(crate) type Hover = crate::control::help::Hover<Id>;

impl HelpId for Id {
    type Subject = Subject;
}

/// A Target entry by its stable keys, never by its place in the events or parameters list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EntryRef {
    Parameter(ParameterRef),
    Event { track: TrackId, event: EventRef },
}

impl EntryRef {
    /// The entry of a Target device that `key` names, as a parameter or as an event.
    pub(crate) fn target(
        parameter: bool,
        track: TrackId,
        device: DeviceId,
        key: &EntryKey,
    ) -> Self {
        if parameter {
            Self::Parameter(ParameterRef {
                track,
                device: DeviceRef::Chain(device),
                key: ParameterKey(key.0.clone()),
            })
        } else {
            Self::Event {
                track,
                event: EventRef {
                    device,
                    key: key.clone(),
                },
            }
        }
    }

    pub(crate) fn track(&self) -> TrackId {
        match self {
            Self::Parameter(parameter) => parameter.track,
            Self::Event { track, .. } => *track,
        }
    }

    fn device(&self) -> Option<DeviceId> {
        match self {
            Self::Parameter(ParameterRef {
                device: DeviceRef::Chain(device),
                ..
            }) => Some(*device),
            Self::Event { event, .. } => Some(event.device),
        }
    }

    fn is_parameter(&self) -> bool {
        matches!(self, Self::Parameter(_))
    }

    fn key(&self) -> &str {
        match self {
            Self::Parameter(parameter) => &parameter.key.0,
            Self::Event { event, .. } => &event.key.0,
        }
    }
}

/// What a path field stands for, so the Info View can list its addresses while the pointer
/// rests on it. The addresses are worked out when drawn, never stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Subject {
    /// A track's own Path.
    Path(TrackId),
    /// A clip lane, by the clip's track and scene and the lane's event, so a hover that
    /// outlives a change to the lane list resolves to nothing rather than to another lane.
    /// Only a capture builds one without a pointer (`dev-hooks`).
    #[cfg_attr(not(any(test, feature = "dev-hooks")), allow(dead_code))]
    Lane {
        track: TrackId,
        scene: SceneId,
        event: EventRef,
    },
    /// A Target's own Path.
    TargetPath(TrackId, DeviceId),
    /// An argument of a Target entry, by the entry and the argument's key.
    TargetField(EntryRef, FieldKey),
    /// An entry of a Target.
    TargetEntry(EntryRef),
    /// A receiver's row in the Browser.
    Receiver(crate::browser::receivers::ServerId),
    /// A node of a receiver's namespace in the Browser.
    ReceiverNode(crate::browser::receivers::NodeRef),
    /// One of a node's other forms (an `OVERLOADS` entry), by its place in the node's list.
    ReceiverForm(crate::browser::receivers::NodeRef, usize),
    /// One of a clip's message lanes, by the clip's track and slot and the lane's key: its
    /// header, a hit on it, or the Message field showing it.
    Message {
        track: TrackId,
        slot: usize,
        key: MessageKey,
    },
    /// The hits a Path field in the hit row edits, through one of their path variables: one
    /// hit's value and the address it sends to, or how several hits stand.
    Hit {
        track: TrackId,
        slot: usize,
        hits: Vec<usize>,
        variable: VariableKey,
    },
    /// What a Target event or envelope lane sends, as the clip editor's message line reads it:
    /// the lane by its header, or by some of its hits or points.
    Line(crate::inspector::message_line::Source),
}

impl Subject {
    /// The argument a parameter-field subject stands for.
    pub(crate) fn parameter_field(&self) -> Option<FieldRef> {
        match self {
            Self::TargetField(EntryRef::Parameter(parameter), field) => Some(FieldRef {
                parameter: parameter.clone(),
                field: field.clone(),
            }),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    current: Option<(Source, Id, Option<Subject>)>,
    /// Capture-only: window focus changes cannot clear a seeded entry; a hover can replace it.
    pinned: bool,
}

impl State {
    pub(crate) fn update(&mut self, hover: Hover) {
        if self.pinned && !matches!(hover, Hover::Enter(..)) {
            return;
        }
        match hover {
            Hover::Enter(source, id, subject) => {
                self.pinned = false;
                self.current = Some((source, id, subject));
            }
            Hover::Leave(source)
                if self
                    .current
                    .as_ref()
                    .is_some_and(|(owner, ..)| *owner == source) =>
            {
                self.current = None;
            }
            Hover::Clear => self.current = None,
            Hover::Leave(_) => {}
        }
    }

    pub(crate) fn id(&self) -> Id {
        self.current.as_ref().map_or(Id::InfoView, |(_, id, _)| *id)
    }

    pub(crate) fn subject(&self) -> Option<&Subject> {
        self.current
            .as_ref()
            .and_then(|(.., subject)| subject.as_ref())
    }

    /// Capture-only: start with a subject's help showing, without a pointer.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn show(&mut self, id: Id, subject: Subject) {
        self.current = Some((Source::new(), id, Some(subject)));
        self.pinned = true;
    }
}

const NO_DESTINATION: &str = "No destination configured.";

struct AddressDetail {
    address: String,
    breakdown: String,
}

fn path_subject(
    project: &Project,
    subject: &Subject,
) -> Option<(
    TrackId,
    PathLevel,
    crate::control::path_field::Segment,
    bool,
)> {
    use crate::control::path_field::{Ownership, Segment};
    let piece = |label, path: &str| Segment::new(label, path, Ownership::Own);
    match subject {
        Subject::TargetField(entry, _) | Subject::TargetEntry(entry) => {
            let device = entry.device()?;
            let (_, target) = target_of(project, entry.track(), device)?;
            let path = if entry.is_parameter() {
                &target
                    .parameters()
                    .iter()
                    .find(|p| p.key.0 == entry.key())?
                    .path
            } else {
                &target
                    .events()
                    .iter()
                    .find(|e| e.key.0 == entry.key())?
                    .path
            };
            let label = if entry.is_parameter() {
                "Param"
            } else {
                "Event"
            };
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = path;
            Some((
                entry.track(),
                PathLevel::Device(device),
                piece(label, text),
                matches!(path, OscAddress::Absolute(_)),
            ))
        }
        Subject::TargetPath(track, device) => {
            let (_, target) = target_of(project, *track, *device)?;
            Some((
                *track,
                PathLevel::Under,
                piece("Target", target.path().as_str()),
                false,
            ))
        }
        Subject::Path(track) => {
            let own = project.track(*track)?;
            let label = if own.capabilities().destination {
                "Output"
            } else if own.capabilities().foldable {
                "Group"
            } else {
                "Track"
            };
            Some((
                *track,
                PathLevel::Track,
                piece(label, own.path.as_str()),
                false,
            ))
        }
        Subject::Lane {
            track,
            scene,
            event,
        } => {
            let owner = project.track(*track)?;
            let reference = lane_event(project, *track, *scene, event)?;
            let path = owner.event(&project.definitions, &reference)?.1.path;
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = path;
            Some((
                *track,
                PathLevel::Device(reference.device),
                piece("Event", text),
                matches!(path, OscAddress::Absolute(_)),
            ))
        }
        Subject::Hit {
            track, slot, hits, ..
        } => {
            let clip = project.clip(*track, *slot)?;
            let hit = clip.events.get(*hits.first()?)?;
            let reference = hit.definition.event()?;
            let owner = project.track(*track)?;
            let (device, event) = owner.event(&project.definitions, reference)?;
            if hits.len() > 1 {
                // Several hits: the entry's path with its braces, as a lane shows it.
                let path = event.path;
                let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = path;
                return Some((
                    *track,
                    PathLevel::Device(device.id),
                    piece("Event", text),
                    matches!(path, OscAddress::Absolute(_)),
                ));
            }
            // One hit: the piece it sends, as its owner answers (a Target's with its variables
            // at the values this hit sends), after the track's Paths.
            let pins = crate::inspector::hit_path::sounding_pins(project, *track, clip, hit);
            let piece_path = owner
                .event_message(&project.definitions, reference, &pins)?
                .piece
                .into_owned();
            let absolute = matches!(piece_path, OscAddress::Absolute(_));
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = &piece_path;
            Some((*track, PathLevel::Under, piece("Hit", text), absolute))
        }
        Subject::Message { track, slot, key } => {
            let lane = message_lane(project, *track, *slot, key)?;
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = lane.path.address();
            Some((
                *track,
                PathLevel::Under,
                piece("Message", text),
                matches!(lane.path.address(), OscAddress::Absolute(_)),
            ))
        }
        Subject::Receiver(_)
        | Subject::ReceiverNode(_)
        | Subject::ReceiverForm(..)
        | Subject::Line(_) => None,
    }
}

/// The message lane a subject names, while the clip still holds it.
fn message_lane<'a>(
    project: &'a Project,
    track: TrackId,
    slot: usize,
    key: &MessageKey,
) -> Option<&'a MessageLane> {
    project
        .clip(track, slot)?
        .lanes
        .iter()
        .filter_map(|l| l.message())
        .find(|m| m.key == *key)
}

/// What a message lane or a Target lane sends, as its OSC type tags and its values: `Sends s s f
/// f s: lfo, sine, 0.2, 1.0, 4s`, with each argument's name first for a Target's (`Sends s:
/// file clicks`). Control characters (only a hand-edited set can hold one) show as their
/// Unicode pictures. The message line composes it, so the two can't disagree.
pub(crate) fn message_sends(project: &Project, subject: &Subject) -> Option<String> {
    let source = match subject {
        Subject::Message { track, slot, key } => crate::inspector::message_line::Source {
            track: *track,
            slot: *slot,
            lane: crate::inspector::event_editor::lanes::Identity::Message(key.clone()),
            items: Vec::new(),
        },
        Subject::Line(source) => source.clone(),
        _ => return None,
    };
    Some(crate::inspector::message_line::of_source(project, &source)?.sends())
}

/// A message lane's expressions, one line each in the order they sit (the address's, then the
/// arguments'), saying what each draws from (design of 2026-12-15, "How it reads"): `pick(0..48):
/// one of 49 values, chosen at each send`. Which value a coming send takes depends on the launch,
/// so no line says; the Monitor shows what was sent.
pub(crate) fn expression_lines(project: &Project, subject: &Subject) -> Vec<String> {
    let Subject::Message { track, slot, key } = subject else {
        return Vec::new();
    };
    let Some(lane) = message_lane(project, *track, *slot, key) else {
        return Vec::new();
    };
    let arguments = lane.arguments.iter().filter_map(|argument| match argument {
        MessageArgument::Expr(expression) => Some(expression),
        _ => None,
    });
    lane.path
        .expressions()
        .chain(arguments)
        .map(expression_line)
        .collect()
}

/// One expression as the Info View tells it: its text, then what it draws from. A `true`
/// function adds that it differs every session.
fn expression_line(expression: &Expression) -> String {
    let what = match expression.summary() {
        Summary::Pick { count } => {
            format!("one of {count} {}, chosen at each send", values(count))
        }
        Summary::Shuffle { count } => {
            format!("each of {count} {} once, then reshuffled", values(count))
        }
        Summary::Whole { low, high } => {
            let kind = match expression.gives() {
                Gives::Text => "a whole number",
                _ => "an Int",
            };
            format!("{kind} from {low} to {high}, chosen at each send")
        }
        Summary::Float { low, high } => {
            format!("a Float from {low:?} to {high:?}, chosen at each send")
        }
    };
    let session = if expression.is_fresh() {
        ", different every session"
    } else {
        ""
    };
    let text = crate::inspector::lane_model::shown(expression.text().trim()).into_owned();
    format!("{text}: {what}{session}")
}

fn values(count: u64) -> &'static str {
    if count == 1 { "value" } else { "values" }
}

/// How many of a variable's parts the Info View lists before counting the rest.
const SHOWN_PARTS: usize = 6;

/// A variable's set of values as the Info View says it, part by part, without listing a range:
/// `box: 0 to 48, 49 addresses`, `group: strings, brass, all, 3 addresses`, `box: 0 to 49, all,
/// g1, 52 addresses`.
fn variable_span(variable: &PathVariable) -> String {
    let count = variable.values.len();
    let addresses = if count == 1 { "address" } else { "addresses" };
    // Values may hold hundreds of names: the first few parts stand for them on one short line.
    let parts = variable.values.parts();
    let shown = &parts[..parts.len().min(SHOWN_PARTS)];
    let mut text = shown
        .iter()
        .map(|part| match part {
            ValuePart::Range(start, end) => format!("{start} to {end}"),
            ValuePart::Name(name) => name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    if parts.len() > SHOWN_PARTS {
        let rest = count - shown.iter().map(ValuePart::count).sum::<u64>();
        text = format!("{text} and {rest} more");
    }
    format!("{}: {text}, {count} {addresses}", variable.name)
}

/// The variable a PATH cell (or the editor's Name and Values) stands for: a field of the
/// reserved `TARGET_PATH` entry, keyed by the variable.
fn subject_variable<'a>(
    project: &'a Project,
    subject: &Subject,
) -> Option<(TargetView<'a>, &'a PathVariable)> {
    let Subject::TargetField(entry, key) = subject else {
        return None;
    };
    if !entry.is_parameter() || entry.key() != TARGET_PATH {
        return None;
    }
    let (_, target) = target_of(project, entry.track(), entry.device()?)?;
    let variable = target.variable(&VariableKey(key.0.clone()))?;
    Some((target, variable))
}

/// What the Info View says first about a path variable (design of 2026-12-09, Seeing it): on
/// a variable, its name, span and value; on a hit's Path field, its value or that it follows.
/// The addresses follow these lines.
pub(crate) fn variable_lines(project: &Project, subject: &Subject) -> Vec<String> {
    if let Some((target, variable)) = subject_variable(project, subject) {
        return vec![
            format!("Path variable {}", variable.name),
            variable_span(variable),
            format!("Value: {}", target.target_value(variable).text()),
        ];
    }
    let Subject::Hit {
        track,
        slot,
        hits,
        variable,
    } = subject
    else {
        return Vec::new();
    };
    let Some(clip) = project.clip(*track, *slot) else {
        return Vec::new();
    };
    let Some(hit) = hits.first().and_then(|&i| clip.events.get(i)) else {
        return Vec::new();
    };
    let Some(reference) = hit.definition.event() else {
        return Vec::new();
    };
    let Some((target, _)) = crate::inspector::hit_path::hit_variables(project, *track, hit) else {
        return Vec::new();
    };
    let Some(found) = target.variable(variable) else {
        return Vec::new();
    };
    let pin = |hit: &qtable_engine::model::Event| {
        hit.variables
            .get(variable)
            .filter(|v| found.values.contains(v))
            .cloned()
    };
    let standing = if let [_] = hits.as_slice() {
        let value = match pin(hit) {
            Some(value) => value.text().into_owned(),
            None => match crate::inspector::hit_path::envelope_value(
                clip,
                reference.device,
                found,
                hit.position,
            ) {
                Some(value) => format!(
                    "follows the Target, {} by this clip's envelope",
                    value.text()
                ),
                None => format!("follows the Target ({})", target.target_value(found).text()),
            },
        };
        format!("This hit: {value}")
    } else {
        let pins: Vec<_> = hits
            .iter()
            .filter_map(|&i| clip.events.get(i))
            .map(pin)
            .collect();
        let count = pins.len();
        match pins.first() {
            Some(first) if pins.iter().all(|p| p == first) => match first {
                Some(value) => format!("{count} selected hits: {}", value.text()),
                None => format!("{count} selected hits follow the Target"),
            },
            _ => format!("{count} selected hits: their values differ"),
        }
    };
    vec![format!("Path variable {}", found.name), standing]
}

/// Under a Target Path, or an entry or lane under it, each path variable it holds and how many
/// addresses it spans, after the addresses (which show the braces as typed).
pub(crate) fn variable_spans(project: &Project, subject: &Subject) -> Vec<String> {
    let spans = |target: TargetView<'_>, path: Option<&OscAddress>| -> Vec<String> {
        match path {
            Some(path) => target.entry_variables(path),
            None => target.placed_variables(),
        }
        .into_iter()
        .map(variable_span)
        .collect()
    };
    match subject {
        Subject::TargetPath(track, device) => target_of(project, *track, *device)
            .map(|(_, target)| spans(target, None))
            .unwrap_or_default(),
        Subject::TargetEntry(entry) | Subject::TargetField(entry, _) => {
            let Some((_, target)) = entry
                .device()
                .and_then(|d| target_of(project, entry.track(), d))
            else {
                return Vec::new();
            };
            let path = if entry.is_parameter() {
                target
                    .parameters()
                    .iter()
                    .find(|p| p.key.0 == entry.key())
                    .map(|p| &p.path)
            } else {
                target
                    .events()
                    .iter()
                    .find(|e| e.key.0 == entry.key())
                    .map(|e| &e.path)
            };
            path.map(|path| spans(target, Some(path)))
                .unwrap_or_default()
        }
        Subject::Lane {
            track,
            scene,
            event,
        } => {
            let Some(reference) = lane_event(project, *track, *scene, event) else {
                return Vec::new();
            };
            // Path variables are a Target's own; another owner's lane spans none.
            project
                .event(*track, &reference)
                .and_then(|(device, event)| {
                    let target = device.target_view(&project.definitions)?;
                    Some(spans(target, Some(event.path)))
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn address_details(project: &Project, subject: &Subject) -> Option<Vec<AddressDetail>> {
    let (source, level, piece, absolute) = path_subject(project, subject)?;
    let breakdown = |segments: &[crate::control::path_field::Segment]| {
        segments
            .iter()
            .filter(|s| !s.path.is_empty())
            .map(|s| format!("{} {}", s.label, s.path))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    // A message lane's address line is the whole message: the address, then its values.
    let values = match subject {
        Subject::Message { track, slot, key } => message_lane(project, *track, *slot, key)
            .map(|lane| crate::inspector::lane_model::message_parts(lane).1)
            .filter(|values| !values.is_empty())
            .map(|values| format!(" {values}"))
            .unwrap_or_default(),
        _ => String::new(),
    };
    if absolute {
        return Some(vec![AddressDetail {
            address: format!("{}{values}", piece.path),
            breakdown: format!("{} (Absolute)", breakdown(&[piece])),
        }]);
    }
    let mut lines: Vec<_> = crate::path_context::paths(project, source, level)
        .into_iter()
        .map(|(destination, mut segments)| {
            segments.push(piece.clone());
            let address: String = segments.iter().map(|s| s.path.as_str()).collect();
            let address = format!("{address}{values}");
            let off = if destination.mixer.active {
                ""
            } else {
                " (off)"
            };
            AddressDetail {
                address: format!("{}: {address}{off}", destination.name),
                breakdown: breakdown(&segments),
            }
        })
        .collect();
    // One hit's address is resolved whole; a breakdown would only repeat it.
    if matches!(subject, Subject::Hit { hits, .. } if hits.len() == 1) {
        for line in &mut lines {
            line.breakdown.clear();
        }
    }
    if lines.is_empty() {
        lines.push(AddressDetail {
            address: NO_DESTINATION.to_owned(),
            breakdown: String::new(),
        });
    }
    Some(lines)
}

#[cfg(test)]
pub(crate) fn addresses(project: &Project, subject: &Subject) -> Option<Vec<String>> {
    Some(
        address_details(project, subject)?
            .into_iter()
            .map(|line| line.address)
            .collect(),
    )
}

fn target_of(
    project: &Project,
    track: TrackId,
    device: qtable_engine::model::DeviceId,
) -> Option<(
    &qtable_engine::model::Device,
    qtable_engine::model::TargetView<'_>,
)> {
    let owner = project.track(track)?;
    let found = owner.device(device)?;
    Some((found, found.target_view(&project.definitions)?))
}

/// How many lanes in how many clips play an event of the Target; `None` for other subjects
/// and for parameters. This count has its one home here (the device chain's design, Info View).
pub(crate) fn uses(project: &Project, subject: &Subject) -> Option<String> {
    let Subject::TargetEntry(EntryRef::Event { track, event }) = subject else {
        return None;
    };
    let (lanes, clips) = project.track(*track)?.event_uses(event);
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    Some(format!(
        "Used by {} in {}",
        plural(lanes, "lane", "lanes"),
        plural(clips, "clip", "clips")
    ))
}

/// The lane's event, if the clip on that track and scene still has a lane for it.
fn lane_event(
    project: &Project,
    track: TrackId,
    scene: SceneId,
    event: &EventRef,
) -> Option<EventRef> {
    let slot = project.scenes.iter().position(|s| s.id == scene)?;
    let clip = project.track(track)?.clip(slot)?;
    clip.lane_refs().into_iter().find(|r| r == event)
}

/// A lane's event, as `Track::event_label` tells it apart; `None` for other subjects.
pub(crate) fn label(project: &Project, subject: &Subject) -> Option<String> {
    let Subject::Lane {
        track,
        scene,
        event,
    } = subject
    else {
        return None;
    };
    let owner = project.track(*track)?;
    let reference = lane_event(project, *track, *scene, event)?;
    owner.event(&project.definitions, &reference)?;
    Some(
        owner
            .event_label(&project.definitions, &reference)
            .into_owned(),
    )
}

fn field_label(project: &Project, subject: &Subject) -> Option<String> {
    let Subject::TargetField(entry, key) = subject else {
        return None;
    };
    let (_, target) = target_of(project, entry.track(), entry.device()?)?;
    let (name, fields) = if entry.is_parameter() {
        let p = target
            .parameters()
            .iter()
            .find(|p| p.key.0 == entry.key())?;
        (p.display_name(), &p.fields)
    } else {
        let e = target.events().iter().find(|e| e.key.0 == entry.key())?;
        (e.display_name(), &e.fields)
    };
    let field = fields.iter().position(|f| &f.key == key)?;
    Some(format!(
        "{name} · {} ({} of {})",
        fields[field].display_name(field),
        field + 1,
        fields.len()
    ))
}

/// What the receiver's definition says about the subject, as plain text: a Target's own
/// description under its Path, an entry's description under its title, and an argument's own
/// description followed by its entry's. Empty descriptions are left out, and nothing is
/// interpreted: a line break stays one, and a link stays text.
pub(crate) fn descriptions(project: &Project, subject: &Subject) -> Vec<String> {
    let (entry, field) = match subject {
        Subject::TargetEntry(entry) => (entry, None),
        Subject::TargetField(entry, field) => (entry, Some(field)),
        Subject::TargetPath(track, device) => {
            let description = project
                .track(*track)
                .and_then(|owner| owner.device(*device))
                .and_then(|found| found.target_view(&project.definitions))
                .map(|target| target.definition.description.clone());
            return description.into_iter().filter(|d| !d.is_empty()).collect();
        }
        _ => return Vec::new(),
    };
    let Some((_, target)) = entry
        .device()
        .and_then(|d| target_of(project, entry.track(), d))
    else {
        return Vec::new();
    };
    let (description, fields) = if entry.is_parameter() {
        let Some(p) = target.parameters().iter().find(|p| p.key.0 == entry.key()) else {
            return Vec::new();
        };
        (&p.description, &p.fields)
    } else {
        let Some(e) = target.events().iter().find(|e| e.key.0 == entry.key()) else {
            return Vec::new();
        };
        (&e.description, &e.fields)
    };
    let own = field
        .and_then(|key| fields.iter().find(|f| &f.key == key))
        .map(|f| &f.description);
    own.into_iter()
        .chain([description])
        .filter(|d| !d.is_empty())
        .cloned()
        .collect()
}

/// One-line registration for controls in the application's message domain.
pub(crate) fn help<'a>(content: impl Into<Element<'a, Message>>, id: Id) -> Element<'a, Message> {
    widget(content, id, Message::Info)
}

pub(crate) fn view(
    state: &State,
    project: &Project,
    receivers: &crate::browser::receivers::State,
) -> Element<'static, Message> {
    let entry = state.id().entry();
    if let Some(subject @ Subject::Message { .. }) = state.subject() {
        return frame(message_body(project, entry, subject));
    }
    if let Some(Subject::Line(source)) = state.subject() {
        return frame(line_body(project, entry, source));
    }
    let mut body = column![
        text(entry.title).size(HEADER_SIZE),
        text(entry.text).size(TEXT_SIZE)
    ]
    .spacing(6);
    if let Some(label) = state.subject().and_then(|s| label(project, s)) {
        body = body.push(text("Event").size(TEXT_SIZE).color(crate::style::DISABLED));
        body = body.push(text(label).size(TEXT_SIZE));
    }
    if let Some(name) = state.subject().and_then(|s| field_label(project, s)) {
        body = body.push(text(name).size(TEXT_SIZE));
    }
    if let Some(subject) = state.subject() {
        for line in variable_lines(project, subject) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
        for description in descriptions(project, subject) {
            body = body.push(text(description).size(TEXT_SIZE));
        }
        for (line, dim) in crate::browser::receivers::info_lines(receivers, subject) {
            let line = text(line).size(TEXT_SIZE);
            body = body.push(if dim {
                line.color(crate::style::DISABLED)
            } else {
                line
            });
        }
    }
    if let Some(lines) = state.subject().and_then(|s| address_details(project, s)) {
        body = body.push(
            text("Addresses")
                .size(TEXT_SIZE)
                .color(crate::style::DISABLED),
        );
        for line in lines {
            body = body.push(text(line.address).size(TEXT_SIZE));
            if !line.breakdown.is_empty() {
                body = body.push(text(line.breakdown).size(TEXT_SIZE));
            }
        }
    }
    if let Some(subject) = state.subject() {
        for line in variable_spans(project, subject) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
    }
    if let Some(used) = state.subject().and_then(|s| uses(project, s)) {
        body = body.push(text(used).size(TEXT_SIZE));
    }
    frame(body)
}

/// A message lane reads as what it sends: its whole address with its values per destination
/// (an expression in its braces), where that address comes from, a line per expression, its
/// type tags and values, then what the entry says, dim.
fn message_body(
    project: &Project,
    entry: registry::Entry,
    subject: &Subject,
) -> iced::widget::Column<'static, Message> {
    let dim = crate::style::DISABLED;
    let mut body = column![text(entry.title).size(HEADER_SIZE)].spacing(6);
    for line in address_details(project, subject).unwrap_or_default() {
        body = body.push(text(line.address).size(TEXT_SIZE));
        if !line.breakdown.is_empty() {
            body = body.push(text(line.breakdown).size(TEXT_SIZE).color(dim));
        }
    }
    for line in expression_lines(project, subject) {
        body = body.push(text(line).size(TEXT_SIZE));
    }
    if let Some(sends) = message_sends(project, subject) {
        body = body.push(text(sends).size(TEXT_SIZE));
    }
    body.push(text(entry.text).size(TEXT_SIZE).color(dim))
}

/// A Target lane, its hits or points, read as the message line reads them: the whole message at
/// each destination (off ones marked), where the address comes from, its type tags and values,
/// then what the entry says, dim. A lane that has gone shows the entry alone.
fn line_body(
    project: &Project,
    entry: registry::Entry,
    source: &crate::inspector::message_line::Source,
) -> iced::widget::Column<'static, Message> {
    let dim = crate::style::DISABLED;
    let mut body = column![text(entry.title).size(HEADER_SIZE)].spacing(6);
    if let Some(line) = crate::inspector::message_line::of_source(project, source) {
        for line in line_addresses(&line) {
            body = body.push(text(line.address).size(TEXT_SIZE));
            if !line.breakdown.is_empty() {
                body = body.push(text(line.breakdown).size(TEXT_SIZE).color(dim));
            }
        }
        body = body.push(text(line.sends()).size(TEXT_SIZE));
    }
    body.push(text(entry.text).size(TEXT_SIZE).color(dim))
}

/// The message line's addresses as the Info View lists them: `Out: /bop/kick 1 (off)` per
/// destination, the absolute address alone, or that no destination is configured. The values
/// follow only where every argument has one (`mixed` counts); a header's names are left to the
/// "Sends" line, where they can't read as values.
fn line_addresses(line: &crate::inspector::message_line::Line) -> Vec<AddressDetail> {
    let valued = line
        .arguments
        .iter()
        .all(|a| a.value != crate::inspector::message_line::Value::Unset);
    let values = if valued && !line.arguments.is_empty() {
        format!(" {}", line.arguments_text())
    } else {
        String::new()
    };
    let mut lines: Vec<_> = line
        .addresses()
        .into_iter()
        .map(|address| {
            let off = if address.active { "" } else { " (off)" };
            AddressDetail {
                address: match address.destination {
                    Some(name) => format!("{name}: {}{values}{off}", address.address),
                    None => format!("{}{values}", address.address),
                },
                breakdown: address.breakdown,
            }
        })
        .collect();
    if lines.is_empty() {
        lines.push(AddressDetail {
            address: NO_DESTINATION.to_owned(),
            breakdown: String::new(),
        });
    }
    lines
}

#[cfg(test)]
pub(crate) fn line_lines(project: &Project, subject: &Subject) -> Option<Vec<String>> {
    let Subject::Line(source) = subject else {
        return None;
    };
    let line = crate::inspector::message_line::of_source(project, source)?;
    Some(
        line_addresses(&line)
            .into_iter()
            .flat_map(|l| [l.address, l.breakdown])
            .filter(|l| !l.is_empty())
            .chain([line.sends()])
            .collect(),
    )
}

fn frame(body: iced::widget::Column<'static, Message>) -> Element<'static, Message> {
    container(scrollable(body))
        .padding(8)
        .width(Length::Fixed(INFO_VIEW_WIDTH))
        .height(Length::Fill)
        .style(crate::style::panel)
        .into()
}

#[cfg(test)]
mod tests;
