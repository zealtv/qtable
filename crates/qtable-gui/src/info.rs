//! Contextual help is GUI state only; hovering never edits the set or commits a field.
//!
//! The protocol (ids, hover, wrappers) lives in the control layer, `control::help`; this
//! panel supplies the app's help ids (`registry::Id`) and subjects, and renders what hovers
//! report.
mod registry;

pub(crate) use crate::control::help::{Help, region, region_about, region_declaring, widget};
use crate::control::help::{HelpId, Source};
use crate::control::steady::Room;
use crate::messages::Message;
use crate::style::detail::{HEADER_SIZE, INFO_VIEW_WIDTH, TEXT_SIZE};
use iced::widget::{column, container, scrollable, text};
use iced::{Element, Length};
use qtable_engine::model::{
    Assign, Definitions, DeviceId, DeviceRef, EntryKey, EventRef, Expression, FieldDef, FieldKey,
    FieldRef, Gives, MessageBlock, MessageLine, NO_END, OscAddress, OscArgument, ParameterKey,
    ParameterRef, PathLevel, PathVariable, Project, Reach, ReadValue, Reference, ReferenceError,
    ResolvedRead, Setter, Summary, SurfaceView, TARGET_PATH, TimeRead, Track, TrackId, ValuePart,
    VariableKey,
};
use qtable_engine::scheduler::AutomationValue;
pub(crate) use registry::Id;

pub(crate) type Hover = crate::control::help::Hover<Id>;

impl HelpId for Id {
    type Subject = Subject;
}

/// A Surface entry by its stable keys, never by its place in the events or parameters list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EntryRef {
    Parameter(ParameterRef),
    Event { track: TrackId, event: EventRef },
}

impl EntryRef {
    /// The entry of a Surface device that `key` names, as a parameter or as an event.
    pub(crate) fn surface(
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

    pub(crate) fn device(&self) -> Option<DeviceId> {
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

    pub(crate) fn key(&self) -> &str {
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
    /// A Surface's own Path.
    TargetPath(TrackId, DeviceId),
    /// An argument of a Surface entry, by the entry and the argument's key.
    SurfaceField(EntryRef, FieldKey),
    /// An entry of a Surface.
    SurfaceEntry(EntryRef),
    /// A receiver's row in the Browser.
    Receiver(crate::browser::receivers::ServerId),
    /// A node of a receiver's namespace in the Browser.
    ReceiverNode(crate::browser::receivers::NodeRef),
    /// One of a node's other forms (an `OVERLOADS` entry), by its place in the node's list.
    ReceiverForm(crate::browser::receivers::NodeRef, usize),
    /// The row, or its menu's item, of an app that takes OSC and serves no namespace.
    ReceiverApp(crate::browser::receivers::apps::AppRef),
    /// An item of the menu on a receiver's row.
    ReceiverImport(
        crate::browser::receivers::NodeRef,
        crate::browser::receivers::ImportKind,
    ),
    /// Add as Output, in the menu on a receiver's own row.
    ReceiverOutput(crate::browser::receivers::NodeRef),
    /// A folder of presets in the Browser.
    PresetFolder(crate::browser::presets::Place),
    /// A preset in the Browser.
    Preset(crate::browser::presets::Place),
    /// A folder of scripts in the Browser.
    ScriptFolder(crate::browser::scripts::Place),
    /// A script in the Browser.
    Script(crate::browser::scripts::Place),
    /// The hits a Variables field in the hit row edits, through one of their variables: one
    /// hit's value and the address it sends to, or how several hits stand.
    Hit {
        track: TrackId,
        slot: usize,
        hits: Vec<usize>,
        variable: VariableKey,
    },
    /// What a clip's lane sends, as the clip editor's message line reads it: a message lane (its
    /// header, a hit on it, or the Message field showing it), a Surface event or an envelope lane,
    /// by its header or by some of its hits or points.
    Line(crate::inspector::message_line::Source),
    /// One line of a block, under its line field in a stack: the lane's (`Line`) or the row's
    /// (`Trigger`) subject, and the line, from 0.
    BlockLine(Box<Subject>, usize),
    /// A row of a Triggers device: its number, its text or a field typed in place.
    Trigger(TrackId, EventRef),
    /// The own Path of a device that is not a Surface (a Triggers device's), named for its kind.
    DevicePath(TrackId, DeviceId),
    /// A Monitor, for what its place in the chain lets it show.
    Monitor(DeviceId),
    /// A row of the left column's Monitor view, by the lines that tell its message whole.
    Sent(Vec<String>),
    /// The row lit in the list of what may be typed.
    Offer(Box<crate::completion::Told>),
    /// A place in the script of a clip. What stands there is worked out when drawn, as the text is typed on.
    Word(
        qtable_engine::model::ClipId,
        crate::control::tall_text::Letter,
    ),
    /// The cursor's place in a line of a message typed on this track, as a byte of it.
    InMessage(TrackId, String, usize),
    /// A row of the Browser's Reference.
    Entry(&'static qtable_engine::script::reference::Entry),
}

impl Subject {
    /// The argument a parameter-field subject stands for.
    pub(crate) fn parameter_field(&self) -> Option<FieldRef> {
        match self {
            Self::SurfaceField(EntryRef::Parameter(parameter), field) => Some(FieldRef {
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
        Subject::BlockLine(inner, _) => path_subject(project, inner),
        Subject::SurfaceField(entry, _) | Subject::SurfaceEntry(entry) => {
            let device = entry.device()?;
            let (_, surface) = surface_of(project, entry.track(), device)?;
            let path = if entry.is_parameter() {
                &surface
                    .parameters()
                    .iter()
                    .find(|p| p.key.0 == entry.key())?
                    .path
            } else {
                &surface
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
            let (_, surface) = surface_of(project, *track, *device)?;
            Some((
                *track,
                PathLevel::Under,
                piece(qtable_engine::model::SURFACE_NAME, surface.path().as_str()),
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
            if hits.len() > 1 || event.drawn.is_some() {
                // Several hits: the entry's path with its braces, as a lane shows it. A row whose
                // path holds an expression reads so for one hit too: what it draws, or reads of
                // the clip, is known only as it sends.
                let path = event.path;
                let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = path;
                return Some((
                    *track,
                    PathLevel::Device(device.id),
                    piece("Event", text),
                    matches!(path, OscAddress::Absolute(_)),
                ));
            }
            // One hit: the piece it sends, as its owner answers (a Surface's with its variables
            // at the values this hit sends), after the track's Paths.
            let pins = crate::inspector::hit_path::sounding_pins(project, *track, clip, hit);
            let piece_path = owner
                .event_message(
                    &project.definitions,
                    reference,
                    &pins,
                    qtable_engine::model::Draw::default,
                    &qtable_engine::model::no_references,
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
            // A row of setters or comments alone goes to no address.
            let address = row.block.first_message()?.path.address();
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
        | Subject::ReceiverImport(..)
        | Subject::ReceiverOutput(_)
        | Subject::ReceiverApp(_)
        | Subject::PresetFolder(_)
        | Subject::Preset(_)
        | Subject::ScriptFolder(_)
        | Subject::Script(_)
        | Subject::Line(_)
        | Subject::Sent(_)
        | Subject::Offer(_)
        | Subject::Word(..)
        | Subject::InMessage(..)
        | Subject::Entry(_)
        | Subject::Monitor(_) => None,
    }
}

/// What the Info View says first about a Triggers row: its name, the message it sends or what its
/// setter does, and what fires it besides its button and the clip. The addresses follow.
/// `automation` is what the engine publishes, for the values in force now.
pub(crate) fn trigger_lines(
    project: &Project,
    automation: &[AutomationValue],
    subject: &Subject,
    line: Option<usize>,
) -> Vec<String> {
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
    // A block says how many lines and what kinds, and, under one of its line fields, that line.
    match (crate::block_lines::summary(&row.block), line) {
        (Some(summary), Some(line)) => {
            lines.push(summary);
            lines.extend(crate::block_lines::line_info(&row.block, line));
        }
        (Some(summary), None) => lines.push(summary),
        // A setter alone says what it does below.
        (None, _) if row.block.writes() => {}
        (None, _) if row.block.first_message().is_none() => lines.push(row.text()),
        (None, _) => lines.push(format!("Sends {}", row.text())),
    }
    // Its expressions and setters, as a message lane's Info View tells them.
    let here = Here::of(project, *track, automation);
    lines.extend(block_expression_lines(&row.block, line, here));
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
    if row.on_stop {
        lines.push("Fires when the track stops playing".to_owned());
    }
    lines
}

/// A message lane's expressions, one line each in the order they sit (the address's, then the
/// arguments'), saying what each draws from (design of 2026-12-15, "How it reads"): `pick(0..48):
/// one of 49 values, chosen at each send`. Which value a coming send takes depends on the launch,
/// so no line says; the Monitor shows what was sent. A setter's line says what it does (accepted
/// 2026-12-21). Under one line of a block (`line`, from 0), that line's alone.
pub(crate) fn expression_lines(
    project: &Project,
    automation: &[AutomationValue],
    source: &crate::inspector::message_line::Source,
    line: Option<usize>,
) -> Vec<String> {
    // A Triggers row's lane reads as a message lane does.
    crate::inspector::message_line::block_of(project, source).map_or_else(Vec::new, |block| {
        let here = Here::of(project, source.track, automation);
        block_expression_lines(block, line, here)
    })
}

/// Where a lane or a row stands: the track whose Surfaces it reads and writes, and what the engine
/// publishes of their controls.
#[derive(Clone, Copy)]
pub(crate) struct Here<'a> {
    track: &'a Track,
    definitions: &'a Definitions,
    automation: &'a [AutomationValue],
}

impl<'a> Here<'a> {
    pub(crate) fn of(
        project: &'a Project,
        track: TrackId,
        automation: &'a [AutomationValue],
    ) -> Option<Self> {
        Some(Self {
            track: project.track(track)?,
            definitions: &project.definitions,
            automation,
        })
    }

    /// What `reference` gives now: from the value in force, which a hand, an envelope or a setter
    /// gave its control; None where it names nothing here.
    pub(crate) fn read(&self, reference: &Reference) -> Option<ReadValue> {
        let read = self.track.resolve_read(self.definitions, reference).ok()?;
        // What a message can read a setter can write, so one resolver names the control of both.
        let control = self
            .track
            .resolve_setter(self.definitions, reference)
            .ok()?;
        Some(read.at(qtable_engine::scheduler::in_force(
            control.stored,
            published(self.automation, &control.field),
        )))
    }

    pub(crate) fn track_id(&self) -> TrackId {
        self.track.id
    }

    /// What may be typed at byte `caret` of `line`, a line of a message here.
    pub(crate) fn completion(
        &self,
        line: &str,
        caret: usize,
    ) -> Option<qtable_engine::model::Completion> {
        self.track.completion(self.definitions, line, caret)
    }

    /// What `reference` names here, the number its control holds now, and its value as the
    /// control writes it.
    pub(crate) fn held(&self, reference: &Reference) -> Option<crate::control::completion::Held> {
        let read = self.track.resolve_read(self.definitions, reference).ok()?;
        let control = self
            .track
            .resolve_setter(self.definitions, reference)
            .ok()?;
        let number = qtable_engine::scheduler::in_force(
            control.stored,
            published(self.automation, &control.field),
        );
        let value = read.at(number).value.map(|value| {
            let shown = match &read {
                ResolvedRead::Parameter(read) => {
                    crate::inspector::message_line::as_shown(read.field, &value)
                }
                ResolvedRead::Variable(_) => None,
            };
            shown.unwrap_or_else(|| crate::control::argument_text(&value))
        });
        let (surface, chooses) = match &read {
            ResolvedRead::Parameter(read) => (
                read.surface,
                read.field.control == qtable_engine::model::Control::Enum,
            ),
            ResolvedRead::Variable(read) => (read.surface, false),
        };
        Some(crate::control::completion::Held {
            name: Self::bare_name(&read),
            surface: surface.device.name.clone(),
            chooses,
            number,
            value,
        })
    }

    /// Whether `expression` can send nothing here, whatever its Surface holds.
    pub(crate) fn strands(&self, expression: &Expression) -> bool {
        (self.track.expression_strands(self.definitions, expression)).is_some()
    }

    /// What names the box of an expression that only reads, its `value` as shown there, and the room that
    /// value keeps: one read goes by its own name, its value as its control writes it and in that control's
    /// room; more go as typed, and nothing says how far their value goes.
    pub(crate) fn reads(
        &self,
        expression: &Expression,
        value: &OscArgument,
    ) -> (String, Option<String>, Room) {
        let written = || Some(crate::control::argument_text(value));
        let Some(reference) = expression.lone_read() else {
            let typed = format!("{{{}}}", expression.text());
            return (typed, written(), Room::unbounded(value));
        };
        let name = match &reference.field {
            Some(field) => format!("{}.{}", reference.parameter.0, field.0),
            None => reference.parameter.0.clone(),
        };
        let (shown, room) = match self.track.resolve_read(self.definitions, reference) {
            Ok(ResolvedRead::Parameter(read)) => (
                crate::inspector::message_line::as_shown(read.field, value),
                Room::of_field(read.field),
            ),
            Ok(ResolvedRead::Variable(read)) => {
                let sent_as = qtable_engine::model::FieldType::of(value);
                (
                    None,
                    Room::of_variable(&read.variable.values, Some(sent_as)),
                )
            }
            Err(_) => (None, Room::Own),
        };
        (name, shown, room)
    }

    /// The room of a value that `expression` puts in an address: a path variable's, or a whole number's.
    /// None where nothing says how wide it gets.
    pub(crate) fn room_in_address(&self, expression: &Expression) -> Option<Room> {
        let reference = expression.lone_read()?;
        match self.track.resolve_read(self.definitions, reference).ok()? {
            ResolvedRead::Variable(read) => Some(Room::of_variable(&read.variable.values, None)),
            ResolvedRead::Parameter(read) => Some(Room::of_field(read.field)),
        }
    }

    /// `; now 0.60`, or nothing where `reference` has no value now.
    fn now(&self, reference: &Reference) -> String {
        self.read(reference)
            .and_then(|read| read.value)
            .map(|value| format!("; now {}", crate::control::argument_text(&value)))
            .unwrap_or_default()
    }

    /// What a read names, by the names its Surface shows: `Gain on Layer`, `Pos y on Layer`,
    /// `variable box on Layer`.
    fn name(&self, read: &ResolvedRead) -> String {
        format!("{} on {}", Self::bare_name(read), self.track.name)
    }

    fn bare_name(read: &ResolvedRead) -> String {
        match read {
            ResolvedRead::Parameter(resolved) => {
                let name = resolved.parameter.display_name();
                let only = qtable_engine::model::FieldDef::only_control(&resolved.parameter.fields);
                if only == Some(resolved.position) {
                    name.to_owned()
                } else {
                    format!("{name} {}", resolved.field.display_name(resolved.position))
                }
            }
            ResolvedRead::Variable(resolved) => format!("variable {}", resolved.variable.name),
        }
    }
}

/// What the Info View says of each expression and setter of `block`, line by line; of one line's
/// (`line`, from 0) alone where the pointer rests on it.
fn block_expression_lines(
    block: &MessageBlock,
    line: Option<usize>,
    here: Option<Here>,
) -> Vec<String> {
    block
        .lines
        .iter()
        .enumerate()
        .filter(|(at, _)| line.is_none_or(|line| line == *at))
        .flat_map(|(_, line)| match line {
            MessageLine::Message(message) => message_expression_lines(message.expressions(), here),
            MessageLine::Setter(setter) => {
                here.map_or_else(Vec::new, |here| setter_lines(setter, here))
            }
            MessageLine::Comment(_) => Vec::new(),
        })
        .collect()
}

/// A setter as the Info View tells it: what it does, then what its right side draws from or reads,
/// in the words a message's expressions take.
fn setter_lines(setter: &Setter, here: Here) -> Vec<String> {
    let mut lines = vec![setter_line(setter, here)];
    for line in message_expression_lines(setter.value().expression().into_iter(), Some(here)) {
        let line = at_each_hit(line);
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines
}

/// An expression's line for a setter, which sends nothing: it works its right side out at each hit.
fn at_each_hit(mut line: String) -> String {
    const SEND: &str = "at each send";
    // The last one is the line's own; a name typed before it may hold the words too.
    if let Some(at) = line.rfind(SEND) {
        line.replace_range(at..at + SEND.len(), "at each hit");
    }
    match line.strip_suffix("; sends nothing") {
        Some(rest) => format!("{rest}; writes nothing"),
        None => line,
    }
}

/// What a setter does and what its control holds now: `surface.gain += 0.1: adds 0.1 to Gain on
/// Layer at each hit; now 0.60`. One that can write nothing says why.
fn setter_line(setter: &Setter, here: Here) -> String {
    let shown = |text: &str| crate::inspector::lane_model::shown(text).into_owned();
    let text = shown(&setter.text());
    let target = setter.target();
    if let Some((part, why)) = here.track.setter_strands(here.definitions, setter) {
        return format!("{}: {}; writes nothing", shown(&part), names_nothing(&why));
    }
    let (Ok(read), Ok(control)) = (
        here.track.resolve_read(here.definitions, target),
        here.track.resolve_setter(here.definitions, target),
    ) else {
        return text;
    };
    // An Enum, or a variable with a list of values: += and -= step through what it has.
    let choice = match &read {
        ResolvedRead::Parameter(resolved) => {
            resolved.field.control == qtable_engine::model::Control::Enum
        }
        ResolvedRead::Variable(resolved) => resolved.variable.values.is_listed(),
    };
    let by = shown(&setter.value_text());
    // A plain value is the same at every hit, so one that can't be written never is.
    if let Some(given) = setter.value().value()
        && control
            .value(setter.assign(), control.stored, &given)
            .is_none()
    {
        let why = if choice && setter.assign() == Assign::Set {
            format!("{} has no option {by}", shown(&target.text()))
        } else {
            "it gives no value".to_owned()
        };
        return format!("{text}: {why}; writes nothing");
    }
    let name = here.name(&read);
    let does = match setter.assign() {
        Assign::Set => format!("sets {name} to {by}"),
        Assign::Add if choice => format!("steps {name} on by {by}"),
        Assign::Subtract if choice => format!("steps {name} back by {by}"),
        Assign::Add => format!("adds {by} to {name}"),
        Assign::Subtract => format!("takes {by} from {name}"),
        Assign::Multiply => format!("multiplies {name} by {by}"),
        Assign::Divide => format!("divides {name} by {by}"),
    };
    format!("{text}: {does} at each hit{}", here.now(target))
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
/// arguments'. Each reads against `track`, the track of the lane or Triggers row that holds it. One
/// that reads Surface values among other things is followed by a line for each of them.
fn message_expression_lines<'a>(
    expressions: impl Iterator<Item = &'a Expression>,
    here: Option<Here>,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for expression in expressions {
        // A read alone in the address (`/{var.box}`) needs no line of its own for the part.
        match (expression.lone_read(), here) {
            (Some(reference), Some(here)) => {
                // What it reads may be there and still not suit where it stands (a variable
                // of numbers and names, in an argument).
                lines.push(
                    match here.track.expression_strands(here.definitions, expression) {
                        Some((
                            text,
                            why @ qtable_engine::model::ReferenceError::Untyped { .. },
                        )) => {
                            format!("{text}: {why}; sends nothing")
                        }
                        _ => reference_line(here, reference),
                    },
                );
            }
            (None, Some(here)) if !expression.references().is_empty() => {
                lines.push(reading_line(here, expression));
                for reference in expression.references() {
                    let line = reference_line(here, reference);
                    if !lines.contains(&line) {
                        lines.push(line);
                    }
                }
            }
            _ => lines.push(expression_line(expression, None)),
        }
    }
    lines
}

/// An expression that reads Surface values among other things, on its track: what it can give
/// there and, where the values it reads settle it, what it gives now: `surface.cutoff * 0.5: a
/// Float, worked out at each send; now 0.40`. One that makes no sense there says why.
fn reading_line(here: Here, expression: &Expression) -> String {
    let Here {
        track, definitions, ..
    } = here;
    if let Some((_, why)) = track.expression_strands(definitions, expression) {
        let text = crate::inspector::lane_model::shown(expression.text().trim()).into_owned();
        return format!("{text}: {why}; sends nothing");
    }
    let reach = track
        .read_types(definitions, expression)
        .ok()
        .and_then(|types| expression.reach_on(&types));
    let now = expression
        .only_reads()
        .then(|| {
            expression.evaluate_with(&qtable_engine::model::Draw::default(), &|reference| {
                here.read(reference)
            })
        })
        .flatten()
        .map(|value| format!("; now {}", crate::control::argument_text(&value)))
        .unwrap_or_default();
    format!("{}{now}", expression_line(expression, reach))
}

/// A reference as the Info View tells it (design of 2026-12-20, "How it reads"): what it reads
/// on its track, its type and the value the Surface holds now: `target.opacity: Opacity on Layer,
/// a Float, read at each send; now 0.80`, the value in force, as a send would read it. One that names nothing there says why, and that it
/// sends nothing: no such parameter, or the resolver's reason when the parameter is there
/// (two Surfaces have it, or it has several arguments and the reference names none of them).
fn reference_line(here: Here, reference: &Reference) -> String {
    use qtable_engine::model::{FieldType, ReadType};
    let text = reference.text();
    let resolved = match here.track.resolve_read(here.definitions, reference) {
        Ok(resolved) => resolved,
        Err(why) => return format!("{text}: {}; sends nothing", names_nothing(&why)),
    };
    let kind = match resolved.read_type() {
        ReadType::Argument(FieldType::Float) => "a Float".to_owned(),
        ReadType::Argument(FieldType::Int) => "an Int".to_owned(),
        ReadType::Argument(FieldType::Bool) => "a Bool".to_owned(),
        ReadType::Argument(FieldType::Colour) => "a Colour".to_owned(),
        ReadType::Argument(FieldType::String) | ReadType::Names => "text".to_owned(),
        ReadType::Whole(low, high) if low == high => format!("the whole number {low}"),
        ReadType::Whole(low, high) => format!("a whole number from {low} to {high}"),
        ReadType::Mixed => "a number or a name".to_owned(),
    };
    format!(
        "{text}: {}, {kind}, read at each send{}",
        here.name(&resolved),
        here.now(reference)
    )
}

/// Why a reference names nothing on its track, without the names there are, which the typed check
/// lists.
fn names_nothing(why: &ReferenceError) -> String {
    match why {
        ReferenceError::NoParameter {
            surface: Some(name),
            ..
        } => format!("no such parameter on Surface '{name}'"),
        ReferenceError::NoParameter { .. } => {
            "no such parameter on this track's Surface".to_owned()
        }
        ReferenceError::NoSurfaceNamed { name, .. } => {
            format!("no Surface '{name}' on this track")
        }
        ReferenceError::NoVariable { .. } => "no such variable on this track's Surface".to_owned(),
        why => why.to_string(),
    }
}

/// One expression as the Info View tells it: its text, then what it draws from. A `true`
/// function adds that it differs every session. `on_track` is what one that reads Surface values can
/// give on its track.
fn expression_line(expression: &Expression, on_track: Option<Reach>) -> String {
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
        Summary::Chance { percent } if percent <= 0.0 => "never true".to_owned(),
        Summary::Chance { percent } if percent >= 100.0 => "always true".to_owned(),
        Summary::Chance { percent } => {
            format!("true {percent}% of the time, chosen at each send")
        }
        Summary::HitCount => {
            "the count of hits since the launch, from 0, or of a row's fires".to_owned()
        }
        Summary::Time(read) => match read {
            TimeRead::ClipPhase => {
                "a Float from 0 up to 1: how far through the clip's loop, at each send"
            }
            TimeRead::ClipBeat => "a Float: beats since the clip was launched, at each send",
            TimeRead::SetBeat => "a Float: the set's beat, at each send",
            TimeRead::SetTempo => "a Float: the tempo in beats per minute, at each send",
        }
        .to_owned(),
        Summary::Reference => "the track's Surface value, read at each send".to_owned(),
        Summary::Worked(reach) => worked(on_track.unwrap_or(reach), expression.gives()),
    };
    let session = if expression.is_fresh() {
        ", different every session"
    } else {
        ""
    };
    // A draw name links or separates draws: said by name, so two lines that share one read alike.
    let named = expression
        .draw_name()
        .map(|name| format!(", drawn with {name}"))
        .unwrap_or_default();
    let text = crate::inspector::lane_model::shown(expression.text().trim()).into_owned();
    format!("{text}: {what}{named}{session}")
}

/// What arithmetic can give, worked out from the expression when typed: "an Int from 60 to 70,
/// worked out at each send", or "the Float 468.75" where it has one value.
fn worked(reach: Reach, gives: Gives) -> String {
    let int = match gives {
        Gives::Text => "a whole number",
        _ => "an Int",
    };
    match reach {
        Reach::Int { low, high } if low == high => format!("the whole number {low}"),
        // Nothing bounds a Surface value, so neither end is worth saying.
        Reach::Int {
            low: i32::MIN,
            high: i32::MAX,
        } => format!("{int}, worked out at each send"),
        Reach::Int {
            low: i32::MIN,
            high,
        } => format!("{int} up to {high}, worked out at each send"),
        // A count has no top worth saying: `hit.n + 1` is "from 1 up".
        Reach::Int {
            low,
            high: i32::MAX,
        } => {
            format!("{int} from {low} up, worked out at each send")
        }
        Reach::Int { low, high } => {
            format!("{int} from {low} to {high}, worked out at each send")
        }
        Reach::Float { low, high } if low == high => format!("the Float {low:?}"),
        // A beat has no top worth saying either, so `clip.beat / 4` is "from 0.0 up"; nor has a
        // Surface value, so `min(1, surface.gain)` is "up to 1.0".
        Reach::Float { low, high } if f64::from(high) > NO_END => {
            format!("a Float from {low:?} up, worked out at each send")
        }
        Reach::Float { low, high } if f64::from(low) < -NO_END => {
            format!("a Float up to {high:?}, worked out at each send")
        }
        Reach::Float { low, high } => {
            format!("a Float from {low:?} to {high:?}, worked out at each send")
        }
        Reach::AnyFloat => "a Float, worked out at each send".to_owned(),
        Reach::Bool => "true or false, worked out at each send".to_owned(),
        Reach::Text => "text, worked out at each send".to_owned(),
    }
}

fn values(count: u64) -> &'static str {
    if count == 1 { "value" } else { "values" }
}

/// How many of a variable's parts the Info View lists before counting the rest.
const SHOWN_PARTS: usize = 6;

/// A variable's set of values as the Info View says it, part by part, without listing a range:
/// `box: 0 to 48, 49 values`, `group: strings, brass, all, 3 values`, `box: 0 to 49, all,
/// g1, 52 values`.
fn variable_span(variable: &PathVariable) -> String {
    let count = variable.values.len();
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
    format!("{}: {text}, {count} {}", variable.name, values(count))
}

/// The variable a module (or the editor's Name and Values) stands for, on a Surface or a Remap: a field of the
/// reserved `TARGET_PATH` entry, keyed by the variable.
fn held_variable<'a>(project: &'a Project, subject: &Subject) -> Option<&'a PathVariable> {
    let Subject::SurfaceField(entry, key) = subject else {
        return None;
    };
    if !entry.is_parameter() || entry.key() != TARGET_PATH {
        return None;
    }
    let (_, device) = project.device(entry.device()?)?;
    device.path_variable(&VariableKey(key.0.clone()))
}

/// What the Info View says first about a variable (design of 2026-12-09, Seeing it): on
/// a variable, its name, span and value; on a hit's Variables field, its value or that it follows.
/// The addresses follow these lines.
pub(crate) fn variable_lines(project: &Project, subject: &Subject) -> Vec<String> {
    if let Some(variable) = held_variable(project, subject) {
        return vec![
            format!("Variable {}", variable.name),
            variable_span(variable),
            format!("Value: {}", variable.current().text()),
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
    let Some((surface, _)) = crate::inspector::hit_path::hit_variables(project, *track, hit) else {
        return Vec::new();
    };
    let Some(found) = surface.variable(variable) else {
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
                    "follows the Surface, {} by this clip's envelope",
                    value.text()
                ),
                None => format!(
                    "follows the Surface ({})",
                    surface.surface_value(found).text()
                ),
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
                None => format!("{count} selected hits follow the Surface"),
            },
            _ => format!("{count} selected hits: their values differ"),
        }
    };
    vec![format!("Variable {}", found.name), standing]
}

/// Under a Target Path, each variable it holds, and under an entry each one a send of it takes, in
/// its address or an argument, with how many values it has, after the addresses (which show the
/// braces as typed).
pub(crate) fn variable_spans(project: &Project, subject: &Subject) -> Vec<String> {
    let spans = |variables: Vec<&PathVariable>| -> Vec<String> {
        variables.into_iter().map(variable_span).collect()
    };
    match subject {
        Subject::TargetPath(track, device) => surface_of(project, *track, *device)
            .map(|(_, target)| spans(target.placed_variables()))
            .unwrap_or_default(),
        Subject::SurfaceEntry(entry) | Subject::SurfaceField(entry, _) => {
            let Some((_, target)) = entry
                .device()
                .and_then(|d| surface_of(project, entry.track(), d))
            else {
                return Vec::new();
            };
            entry_parts(target, entry)
                .map(|(path, fields)| spans(target.entry_variables(path, fields)))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Under a Surface entry, a line for each variable its own arguments take, saying which take it and
/// the value in force: `Track follows track, now 3`. A variable in the Target Path isn't the entry's
/// own, so it has its span alone (`variable_spans`).
pub(crate) fn follow_lines(
    project: &Project,
    automation: &[AutomationValue],
    subject: &Subject,
) -> Vec<String> {
    let Subject::SurfaceEntry(entry) = subject else {
        return Vec::new();
    };
    let Some((device, surface)) = entry
        .device()
        .and_then(|d| surface_of(project, entry.track(), d))
    else {
        return Vec::new();
    };
    let Some((_, fields)) = entry_parts(surface, entry) else {
        return Vec::new();
    };
    let line = |variable: &PathVariable| {
        let names: Vec<_> = (fields.iter().enumerate())
            .filter(|(_, field)| field.variable.as_ref() == Some(&variable.name))
            .map(|(position, field)| field.display_name(position))
            .collect();
        let names: Vec<&str> = names.iter().map(|name| &**name).collect();
        let control = FieldRef {
            parameter: ParameterRef {
                track: entry.track(),
                device: DeviceRef::Chain(device.id),
                key: ParameterKey(TARGET_PATH.into()),
            },
            field: variable.field_key(),
        };
        let number = qtable_engine::scheduler::in_force(
            variable.control_number(),
            published(automation, &control),
        );
        format!(
            "{} {} {}, now {}",
            listed(&names),
            if names.len() == 1 {
                "follows"
            } else {
                "follow"
            },
            variable.name,
            variable.values.quantise(number).text()
        )
    };
    let taken = surface.argument_variables(fields);
    taken.into_iter().map(line).collect()
}

/// What the engine publishes of `control`, if anything drives it.
fn published(
    automation: &[AutomationValue],
    control: &FieldRef,
) -> Option<(f64, qtable_engine::scheduler::AutomationState)> {
    automation
        .iter()
        .find(|value| value.field == *control)
        .map(|value| (value.value, value.state))
}

/// The path and arguments of the entry `entry` names on `surface`.
fn entry_parts<'a>(
    surface: SurfaceView<'a>,
    entry: &EntryRef,
) -> Option<(&'a OscAddress, &'a [FieldDef])> {
    if entry.is_parameter() {
        let mut parameters = surface.parameters().iter();
        let found = parameters.find(|p| p.key.0 == entry.key())?;
        Some((&found.path, &found.fields))
    } else {
        let found = surface.events().iter().find(|e| e.key.0 == entry.key())?;
        Some((&found.path, &found.fields))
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

fn surface_of(
    project: &Project,
    track: TrackId,
    device: qtable_engine::model::DeviceId,
) -> Option<(
    &qtable_engine::model::Device,
    qtable_engine::model::SurfaceView<'_>,
)> {
    let owner = project.track(track)?;
    let found = owner.device(device)?;
    Some((found, found.surface_view(&project.definitions)?))
}

/// How many lanes in how many clips play an event of the Surface; `None` for other subjects
/// and for parameters. This count has its one home here (the device chain's design, Info View).
pub(crate) fn uses(project: &Project, subject: &Subject) -> Option<String> {
    let (Subject::SurfaceEntry(EntryRef::Event { track, event }) | Subject::Trigger(track, event)) =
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
    let Subject::SurfaceField(entry, key) = subject else {
        return None;
    };
    let (_, surface) = surface_of(project, entry.track(), entry.device()?)?;
    let (name, fields) = if entry.is_parameter() {
        let p = surface
            .parameters()
            .iter()
            .find(|p| p.key.0 == entry.key())?;
        (p.display_name(), &p.fields)
    } else {
        let e = surface.events().iter().find(|e| e.key.0 == entry.key())?;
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

/// What the receiver's definition says about the subject, as plain text: a Surface's own
/// description under its Path, an entry's description under its title, and an argument's own
/// description followed by its entry's. Empty descriptions are left out, and nothing is
/// interpreted: a line break stays one, and a link stays text.
/// What a Monitor shows from where it sits, in words built from its chain (decided 2026-12-21):
/// on a track, the clip's own messages and the devices to its left, then the devices after it,
/// which it doesn't show. Other Monitors add nothing, so they go unnamed. On a Group, an Output or
/// Main, its whole scope. A device that acts on what passes sends nothing of its own: it is named for
/// what it has done to the messages by then, or does after (decided 2026-12-29).
pub(crate) fn monitor_lines(project: &Project, subject: &Subject) -> Vec<String> {
    use qtable_engine::model::{Device, DeviceKind, DeviceRole, TrackKind};
    let Subject::Monitor(device) = subject else {
        return Vec::new();
    };
    let Some((track, found)) = project.device(*device) else {
        return Vec::new();
    };
    if !matches!(found.kind, DeviceKind::Monitor(_)) {
        return Vec::new();
    }
    let whole = match track.kind {
        TrackKind::Track => None,
        TrackKind::Group => Some("Shows every message its tracks send, as it reaches this place."),
        TrackKind::Output => {
            Some("Shows every message sent to this Output, as it reaches this place.")
        }
        TrackKind::Main => Some("Shows every message sent, as it reaches this place."),
    };
    let at = track.device_index(*device).unwrap_or(0);
    fn names(devices: &[Device], role: DeviceRole) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for d in devices {
            let named = d.kind.capabilities().role == role
                && !matches!(d.kind, DeviceKind::Monitor(_))
                && !names.contains(&d.name.as_str());
            if named {
                names.push(&d.name);
            }
        }
        names
    }
    let (left, right) = (&track.devices[..at], &track.devices[at + 1..]);
    let acted = |devices, when| {
        let names = names(devices, DeviceRole::Processor);
        let acts = if names.len() == 1 { "acts" } else { "act" };
        (!names.is_empty()).then(|| format!("{} {acts} on them {when}.", listed(&names)))
    };
    let acted = [acted(left, "first"), acted(right, "after it")];
    if let Some(whole) = whole {
        let whole = Some(whole.to_owned());
        return [whole].into_iter().chain(acted).flatten().collect();
    }
    let sends = |devices| names(devices, DeviceRole::Source);
    let (before, after) = (sends(left), sends(right));
    let mut lines = vec![if before.is_empty() {
        "Shows the clip's own messages only.".to_owned()
    } else {
        format!(
            "Shows the clip's own messages and what {} send{}.",
            listed(&before),
            if before.len() == 1 { "s" } else { "" }
        )
    }];
    if !after.is_empty() {
        lines.push(format!(
            "{} {} after it and {} shown.",
            listed(&after),
            if after.len() == 1 { "sits" } else { "sit" },
            if after.len() == 1 { "isn't" } else { "aren't" }
        ));
    }
    lines.extend(acted.into_iter().flatten());
    lines
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub(crate) fn descriptions(project: &Project, subject: &Subject) -> Vec<String> {
    let (entry, field) = match subject {
        Subject::SurfaceEntry(entry) => (entry, None),
        Subject::SurfaceField(entry, field) => (entry, Some(field)),
        Subject::TargetPath(track, device) => {
            let description = project
                .track(*track)
                .and_then(|owner| owner.device(*device))
                .and_then(|found| found.surface_view(&project.definitions))
                .map(|surface| surface.definition.description.clone());
            return description.into_iter().filter(|d| !d.is_empty()).collect();
        }
        _ => return Vec::new(),
    };
    let Some((_, surface)) = entry
        .device()
        .and_then(|d| surface_of(project, entry.track(), d))
    else {
        return Vec::new();
    };
    let (description, fields) = if entry.is_parameter() {
        let Some(p) = surface.parameters().iter().find(|p| p.key.0 == entry.key()) else {
            return Vec::new();
        };
        (&p.description, &p.fields)
    } else {
        let Some(e) = surface.events().iter().find(|e| e.key.0 == entry.key()) else {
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

/// What a message reads a Surface parameter, or one of its arguments, by: "In a message:
/// {target.opacity}" (design of 2026-12-20).
pub(crate) fn reference_line_of(project: &Project, subject: &Subject) -> Option<String> {
    let references = match subject {
        Subject::SurfaceField(..) => {
            vec![crate::surface_reference::of(
                project,
                &subject.parameter_field()?,
            )?]
        }
        Subject::SurfaceEntry(entry) if entry.is_parameter() => {
            crate::surface_reference::of_parameter(
                project,
                entry.track(),
                entry.device()?,
                entry.key(),
            )
        }
        _ => return None,
    };
    crate::surface_reference::info_line(&references)
}

/// What moves the control that is told about: a line for each modulator (`modulate::info_lines`).
pub(crate) fn moved_lines(app: &crate::app::App) -> Vec<String> {
    let field = app
        .info
        .subject()
        .and_then(|subject| crate::parameter_gesture::subject_field(app, subject));
    let played = field.map(|field| crate::parameter_gesture::played_with(app, &field));
    crate::device_chain::modulate::info_lines(app, &played.unwrap_or_default())
}

/// One-line registration for controls in the application's message domain.
pub(crate) fn help<'a>(content: impl Into<Element<'a, Message>>, id: Id) -> Element<'a, Message> {
    widget(content, id, Message::Info)
}

pub(crate) fn view(
    theme: crate::control::Theme,
    state: &State,
    project: &Project,
    automation: &[AutomationValue],
    moved: &[String],
    receivers: &crate::browser::receivers::State,
    presets: &crate::browser::presets::State,
) -> Element<'static, Message> {
    let entry = state.id().entry();
    // Under one line of a block's stack: the lane's or row's subject, told for that line.
    let (subject, line) = match state.subject() {
        Some(Subject::BlockLine(inner, line)) => (Some(&**inner), Some(*line)),
        subject => (subject, None),
    };
    if let Some(Subject::Line(source)) = subject {
        return frame(
            theme,
            line_body(&theme, project, automation, entry, source, line),
        );
    }
    if let Some(Subject::Sent(lines)) = subject {
        let mut body = column![text(entry.title).size(HEADER_SIZE)].spacing(6);
        for line in lines {
            body = body.push(text(line.clone()).size(TEXT_SIZE));
        }
        let hint = text(entry.text).size(TEXT_SIZE).color(theme.label_ink);
        return frame(theme, body.push(hint));
    }
    if let Some(Subject::Offer(told)) = subject {
        let [said, example] = offer_texts(project, automation, told);
        return frame(
            theme,
            column![
                text(told.head.clone()).size(HEADER_SIZE),
                text(said).size(TEXT_SIZE),
                text(example).size(TEXT_SIZE).color(theme.label_ink),
            ]
            .spacing(6),
        );
    }
    let mut body = column![
        text(entry.title).size(HEADER_SIZE),
        text(entry.text).size(TEXT_SIZE)
    ]
    .spacing(6);
    if let Some(name) = subject.and_then(|s| field_label(project, s)) {
        body = body.push(text(name).size(TEXT_SIZE));
    }
    if let Some(subject) = subject {
        for line in trigger_lines(project, automation, subject, line) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
        for line in variable_lines(project, subject) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
        let span = (subject.parameter_field())
            .and_then(|field| crate::device_chain::remap_face::span_line(project, &field));
        if let Some(line) = span {
            body = body.push(text(line).size(TEXT_SIZE));
        }
        for line in moved {
            body = body.push(text(line.clone()).size(TEXT_SIZE));
        }
        for line in monitor_lines(project, subject) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
        for description in descriptions(project, subject) {
            body = body.push(text(description).size(TEXT_SIZE));
        }
        let browser = crate::browser::receivers::info_lines(receivers, subject)
            .into_iter()
            .chain(crate::browser::presets::info_lines(presets, subject));
        for (line, dim) in browser {
            let line = text(line).size(TEXT_SIZE);
            body = body.push(if dim {
                line.color(theme.label_ink)
            } else {
                line
            });
        }
    }
    if let Some(lines) = subject.and_then(|s| address_details(project, s)) {
        body = body.push(text("Addresses").size(TEXT_SIZE).color(theme.label_ink));
        for line in lines {
            body = body.push(text(line.address).size(TEXT_SIZE));
            if !line.breakdown.is_empty() {
                body = body.push(text(line.breakdown).size(TEXT_SIZE));
            }
        }
    }
    if let Some(subject) = subject {
        let spans = variable_spans(project, subject);
        for line in (follow_lines(project, automation, subject).into_iter()).chain(spans) {
            body = body.push(text(line).size(TEXT_SIZE));
        }
    }
    if let Some(used) = subject.and_then(|s| uses(project, s)) {
        body = body.push(text(used).size(TEXT_SIZE));
    }
    if let Some(line) = subject.and_then(|s| reference_line_of(project, s)) {
        body = body.push(text(line).size(TEXT_SIZE));
    }
    frame(theme, body)
}

/// What a word of a script says: how it is written, its sentence, what the set knows of it, and its example.
pub(crate) fn told(
    theme: crate::control::Theme,
    told: crate::script_tab::Told,
) -> Element<'static, Message> {
    let mut body = column![
        text(told.head).size(HEADER_SIZE),
        text(told.line).size(TEXT_SIZE)
    ]
    .spacing(6);
    if let Some(about) = told.about {
        body = body.push(text(about).size(TEXT_SIZE));
    }
    if !told.example.is_empty() {
        let example = text(told.example).size(TEXT_SIZE);
        body = body.push(example.color(theme.label_ink));
    }
    frame(theme, body)
}

/// What a row of the completion list says below its name, with the value now, and its example.
pub(crate) fn offer_texts(
    project: &Project,
    automation: &[AutomationValue],
    told: &crate::completion::Told,
) -> [String; 2] {
    let held = told.reads.as_ref().and_then(|reference| {
        Here::of(project, told.track, automation)?
            .held(reference)?
            .value
    });
    let now = held.map_or_else(String::new, |value| format!("; now {value}"));
    let said = format!("{}{now}.{}", told.text, told.more);
    [said, told.example.clone()]
}

/// A lane of a clip, its hits or points, read as the message line reads them: the whole message
/// at each destination (off ones marked, an expression in its braces), where the address comes
/// from, a line per expression of a message lane, its type tags and values, then what the entry
/// says, dim. A setter goes to no address, so it shows what it does alone. A lane that has gone
/// shows the entry alone.
fn line_body(
    theme: &crate::control::Theme,
    project: &Project,
    automation: &[AutomationValue],
    entry: registry::Entry,
    source: &crate::inspector::message_line::Source,
    block_line: Option<usize>,
) -> iced::widget::Column<'static, Message> {
    let dim = theme.label_ink;
    let mut body = column![text(entry.title).size(HEADER_SIZE)].spacing(6);
    for (line, dimmed) in line_texts(project, automation, source, block_line) {
        let line = text(line).size(TEXT_SIZE);
        body = body.push(if dimmed { line.color(dim) } else { line });
    }
    body.push(text(entry.text).size(TEXT_SIZE).color(dim))
}

/// What `line_body` says between its title and its entry's text, and which lines are dim.
fn line_texts(
    project: &Project,
    automation: &[AutomationValue],
    source: &crate::inspector::message_line::Source,
    block_line: Option<usize>,
) -> Vec<(String, bool)> {
    let mut texts = Vec::new();
    // A block of several lines: how many and of what kinds, then the line under the pointer.
    if let Some(block) = crate::inspector::message_line::block_of(project, source) {
        texts.extend(crate::block_lines::summary(block).map(|line| (line, false)));
        texts.extend(
            block_line
                .and_then(|line| crate::block_lines::line_info(block, line))
                .map(|line| (line, false)),
        );
    }
    let line = crate::inspector::message_line::of_source_line(project, source, block_line)
        .filter(|line| line.piece.is_some());
    for line in line.iter().flat_map(line_addresses) {
        texts.push((line.address, false));
        if !line.breakdown.is_empty() {
            texts.push((line.breakdown, true));
        }
    }
    let expressions = expression_lines(project, automation, source, block_line);
    texts.extend(expressions.into_iter().map(|line| (line, false)));
    texts.extend(line.map(|line| (line.sends(), false)));
    texts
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

fn frame(
    theme: crate::control::Theme,
    body: iced::widget::Column<'static, Message>,
) -> Element<'static, Message> {
    container(crate::control::viewport::scrolled(
        theme.pixels,
        body,
        scrollable,
    ))
    .padding(8)
    .width(Length::Fixed(INFO_VIEW_WIDTH))
    .height(Length::Fill)
    .style(move |_| crate::style::view_panel(&theme))
    .into()
}

#[cfg(test)]
mod tests;
