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
    MessageArgument, OscAddress, ParameterKey, ParameterRef, PathLevel, PathVariable, Project,
    Summary, TARGET_PATH, TargetView, TrackId, ValuePart, VariableKey,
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
    /// The hits a Path field in the hit row edits, through one of their path variables: one
    /// hit's value and the address it sends to, or how several hits stand.
    Hit {
        track: TrackId,
        slot: usize,
        hits: Vec<usize>,
        variable: VariableKey,
    },
    /// What a clip's lane sends, as the clip editor's message line reads it: a message lane (its
    /// header, a hit on it, or the Message field showing it), a Target event or an envelope lane,
    /// by its header or by some of its hits or points.
    Line(crate::inspector::message_line::Source),
    /// A row of a Triggers device: its number, its text or a field typed in place.
    Trigger(TrackId, EventRef),
    /// The own Path of a device that is not a Target (a Triggers device's), named for its kind.
    DevicePath(TrackId, DeviceId),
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
                .event_message(
                    &project.definitions,
                    reference,
                    &pins,
                    qtable_engine::model::Draw::default,
                )?
                .piece
                .into_owned();
            let absolute = matches!(piece_path, OscAddress::Absolute(_));
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = &piece_path;
            Some((*track, PathLevel::Under, piece("Hit", text), absolute))
        }
        Subject::Trigger(track, event) => {
            // The row's own piece, after the Paths down to the device's.
            let row = project
                .track(*track)?
                .device(event.device)?
                .triggers()?
                .row(&event.key)?;
            let address = row.path.address();
            let absolute = matches!(address, OscAddress::Absolute(_));
            let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = address;
            Some((
                *track,
                PathLevel::Device(event.device),
                piece("Trigger", text),
                absolute,
            ))
        }
        Subject::DevicePath(track, device) => {
            let found = project.track(*track)?.device(*device)?;
            let path = qtable_engine::model::DeviceHost::new(found, &project.definitions).path()?;
            Some((
                *track,
                PathLevel::Under,
                piece(found.kind.default_name(), path.as_str()),
                false,
            ))
        }
        Subject::Receiver(_)
        | Subject::ReceiverNode(_)
        | Subject::ReceiverForm(..)
        | Subject::Line(_) => None,
    }
}

/// What the Info View says first about a Triggers row: its name, the message it sends, and what
/// fires it besides its button and the clip. The addresses follow.
pub(crate) fn trigger_lines(project: &Project, subject: &Subject) -> Vec<String> {
    let Subject::Trigger(track, event) = subject else {
        return Vec::new();
    };
    let Some(row) = trigger_row(project, *track, event) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if !row.name.is_empty() {
        lines.push(row.name.clone());
    }
    lines.push(format!("Sends {}", row.text()));
    // Its expressions, as a message lane's Info View tells them.
    lines.extend(message_expression_lines(&row.path, &row.arguments, None));
    let sources: Vec<_> =
        crate::device_chain::triggers_face::sources(project, *track, &event.key, event.device)
            .iter()
            .map(crate::map_mode::labels::source_line)
            .collect();
    lines.push(if sources.is_empty() {
        "Fired by its number and by clip hits; map a note or key in Map Mode".to_owned()
    } else {
        format!("Also fired by {}", sources.join(", "))
    });
    lines
}

/// A message lane's expressions, one line each in the order they sit (the address's, then the
/// arguments'), saying what each draws from (design of 2026-12-15, "How it reads"): `pick(0..48):
/// one of 49 values, chosen at each send`. Which value a coming send takes depends on the launch,
/// so no line says; the Monitor shows what was sent.
pub(crate) fn expression_lines(
    project: &Project,
    source: &crate::inspector::message_line::Source,
) -> Vec<String> {
    use crate::inspector::event_editor::lanes::Identity;
    match &source.lane {
        Identity::Message(key) => project
            .clip(source.track, source.slot)
            .and_then(|clip| {
                clip.lanes
                    .iter()
                    .filter_map(|l| l.message())
                    .find(|m| m.key == *key)
            })
            .map_or_else(Vec::new, |lane| {
                message_expression_lines(
                    &lane.path,
                    &lane.arguments,
                    project
                        .track(source.track)
                        .map(|track| (track, &project.definitions)),
                )
            }),
        // A Triggers row's lane reads as a message lane does.
        Identity::Event(event) => trigger_row(project, source.track, event)
            .map_or_else(Vec::new, |row| {
                message_expression_lines(&row.path, &row.arguments, None)
            }),
        Identity::Envelope(_) => Vec::new(),
    }
}

/// The Triggers row `event` names on `track`, if it names one.
fn trigger_row<'a>(
    project: &'a Project,
    track: TrackId,
    event: &EventRef,
) -> Option<&'a qtable_engine::model::TriggerRow> {
    project
        .track(track)?
        .device(event.device)?
        .triggers()?
        .row(&event.key)
}

/// A message's expressions, one line each in the order they sit: the address's, then the
/// arguments'. A reference reads against `track`, the lane's track (a Triggers row has none and
/// holds no reference).
fn message_expression_lines(
    path: &qtable_engine::model::MessagePath,
    arguments: &[MessageArgument],
    track: Option<(
        &qtable_engine::model::Track,
        &qtable_engine::model::Definitions,
    )>,
) -> Vec<String> {
    let arguments = arguments.iter().filter_map(|argument| match argument {
        MessageArgument::Expr(expression) => Some(expression),
        _ => None,
    });
    path.expressions()
        .chain(arguments)
        .map(|expression| match (expression.reference(), track) {
            (Some(reference), Some((track, definitions))) => {
                reference_line(track, definitions, reference)
            }
            _ => expression_line(expression),
        })
        .collect()
}

/// A reference as the Info View tells it (design of 2026-12-20, "How it reads"): what it reads
/// on its track, its type and the value the Target holds now: `target.opacity: Opacity on Layer,
/// a Float, read at each send; now 0.80`. One that names nothing there says why, and that it
/// sends nothing: no such parameter, or the resolver's reason when the parameter is there
/// (two Targets have it, or it has several arguments and the reference names none of them).
fn reference_line(
    track: &qtable_engine::model::Track,
    definitions: &qtable_engine::model::Definitions,
    reference: &qtable_engine::model::Reference,
) -> String {
    use qtable_engine::model::{FieldType, ReferenceError};
    let text = reference.text();
    let resolved = match track.resolve_reference(definitions, reference) {
        Ok(resolved) => resolved,
        Err(ReferenceError::NoParameter { .. }) => {
            return format!("{text}: no such parameter on this track's Target; sends nothing");
        }
        Err(why) => return format!("{text}: {why}; sends nothing"),
    };
    let mut name = resolved.parameter.display_name().to_owned();
    if resolved.parameter.fields.len() > 1 {
        name = format!("{name} {}", resolved.field.display_name(resolved.position));
    }
    let kind = match resolved.field_type() {
        FieldType::Float => "a Float",
        FieldType::Int => "an Int",
        FieldType::Bool => "a Bool",
        FieldType::String => "text",
    };
    let now = resolved
        .sent(resolved.stored())
        .map(|value| format!("; now {}", crate::control::argument_text(&value)))
        .unwrap_or_default();
    format!(
        "{text}: {name} on {}, {kind}, read at each send{now}",
        track.name
    )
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
        Summary::Step { count } => {
            format!("{count} {} in order, then from the start", values(count))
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
        Summary::Reference => "the track's Target value, read at each send".to_owned(),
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
    if absolute {
        return Some(vec![AddressDetail {
            address: piece.path.clone(),
            breakdown: format!("{} (Absolute)", breakdown(&[piece])),
        }]);
    }
    let mut lines: Vec<_> = crate::path_context::paths(project, source, level)
        .into_iter()
        .map(|(destination, mut segments)| {
            segments.push(piece.clone());
            let address: String = segments.iter().map(|s| s.path.as_str()).collect();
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
    let (Subject::TargetEntry(EntryRef::Event { track, event }) | Subject::Trigger(track, event)) =
        subject
    else {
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

/// What a message reads a Target parameter, or one of its arguments, by: "In a message:
/// {target.opacity}" (design of 2026-12-20).
pub(crate) fn reference_line_of(project: &Project, subject: &Subject) -> Option<String> {
    let references = match subject {
        Subject::TargetField(..) => {
            vec![crate::target_reference::of(
                project,
                &subject.parameter_field()?,
            )?]
        }
        Subject::TargetEntry(entry) if entry.is_parameter() => {
            crate::target_reference::of_parameter(
                project,
                entry.track(),
                entry.device()?,
                entry.key(),
            )
        }
        _ => return None,
    };
    crate::target_reference::info_line(&references)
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
    if let Some(Subject::Line(source)) = state.subject() {
        return frame(line_body(project, entry, source));
    }
    let mut body = column![
        text(entry.title).size(HEADER_SIZE),
        text(entry.text).size(TEXT_SIZE)
    ]
    .spacing(6);
    if let Some(name) = state.subject().and_then(|s| field_label(project, s)) {
        body = body.push(text(name).size(TEXT_SIZE));
    }
    if let Some(subject) = state.subject() {
        for line in trigger_lines(project, subject) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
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
    if let Some(line) = state.subject().and_then(|s| reference_line_of(project, s)) {
        body = body.push(text(line).size(TEXT_SIZE));
    }
    frame(body)
}

/// A lane of a clip, its hits or points, read as the message line reads them: the whole message
/// at each destination (off ones marked, an expression in its braces), where the address comes
/// from, a line per expression of a message lane, its type tags and values, then what the entry
/// says, dim. A lane that has gone shows the entry alone.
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
        for expression in expression_lines(project, source) {
            body = body.push(text(expression).size(TEXT_SIZE));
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
            let off = if address.destination.is_none_or(|d| d.active) {
                ""
            } else {
                " (off)"
            };
            AddressDetail {
                address: match address.destination {
                    Some(destination) => {
                        format!("{}: {}{values}{off}", destination.name, address.address)
                    }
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
        .style(crate::style::view_panel)
        .into()
}

#[cfg(test)]
mod tests;
