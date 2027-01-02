//! Hits whose message reads a Surface value (`{target.opacity}`, decided 2026-12-20): the value
//! is read on the scheduler when the hit is sent, as a following hit's path variable is
//! (`following.rs`), never through project edits.
//!
//! The planner builds the hit's packet from the stored value and notes, for each reference, the
//! argument it fills, the Surface argument it reads and how that argument converts. At dispatch
//! each is read again at the hit's own beat (the send instant less the route's delay): what a
//! hand, an envelope or the held value gives then, else the value stored then, converted as the
//! Surface converts it. So a track delay shifts the hit and the value together, every output
//! sends the same value, an envelope step on the hit's tick applies first, and a hand move made
//! after planning is heard by the hits whose beat comes after it, and only by those.
//!
//! A path variable a message reads (`{var.box}`, decided 2026-12-22) goes the same way, in an
//! argument or in the address: the control's value at the hit's beat, sampled as a hit that
//! follows the Surface samples it ([`VariablesThen`]) and never what another hit pins. A message
//! has no Surface path of its own, so the rebuild of a following hit and this one never meet.
//!
//! A reference that names nothing on the track sends nothing: the hit is consumed on time. Its
//! planned send carries a report, built when planned, which dispatch hands to the event queue
//! once per launch of the clip (decided 2026-12-20: the user sees the skip). A reference that names
//! something but reads nothing at the hit's beat (an Enum past its options) skips its line too;
//! its report is built only when dispatch first meets it in a launch ([`Planner::unread_report`]),
//! so planning a hit that reads builds no words for a skip that rarely comes.
use std::sync::Arc;

use rosc::{OscMessage, OscPacket};

use super::carry::{Carries, Fixed};
use super::following::VariablesThen;
use super::values::{InForce, Values};
use super::*;
use crate::model::{
    ArgumentWire, Clip, ClipId, DeviceRef, Draw, EntryKey, Expression, FieldDef, FieldRef, HitRef,
    MAX_MESSAGE_LINES, Message, MessageBlock, MessageKey, ParameterRef, ReadType, ReadValue,
    Reference, ReferenceError, ResolvedRead, Track, VariableKey, VariableValues, lane_hash,
    no_references,
};
use crate::sender::{hit_packet, osc_type};

/// Who owns a message a hit sends, for the once-per-launch report of a skipped send: a clip's
/// message lane, or a Triggers row on the clip's track.
pub(super) struct Owner<'a> {
    /// What the report is kept under: the lane's key, or the row's, under its device.
    pub key: MessageKey,
    /// The owner's message, for the report's address and the clip's name when it has none.
    pub block: Option<&'a MessageBlock>,
}

impl<'a> Owner<'a> {
    /// The owner of what `hit`, in `clip` on `track`, sends. Looks it up and copies its key, so
    /// it is asked only for a line that is skipped.
    pub fn of(track: &'a Track, clip: &'a Clip, hit: &HitRef) -> Self {
        match hit {
            HitRef::Message(lane) => Self::lane(clip, lane),
            HitRef::Event(row) => Self::row(track, row),
        }
    }

    /// How a report names the line at `line` of the block: counted from 1, or 0 for a block of
    /// one line, which needs no number.
    pub fn shown_line(&self, line: usize) -> usize {
        match self.block {
            Some(block) if block.lines.len() > 1 => line + 1,
            _ => 0,
        }
    }

    fn lane(clip: &'a Clip, key: &MessageKey) -> Self {
        Self {
            key: key.clone(),
            block: clip
                .lanes
                .iter()
                .filter_map(crate::model::Lane::message)
                .find(|l| l.key == *key)
                .map(|l| &l.block),
        }
    }

    /// A Triggers row's: its key is made under its device's, so it can't meet a lane's.
    pub fn row(track: &'a Track, reference: &crate::model::EventRef) -> Self {
        Self {
            key: MessageKey(format!("{}/{}", reference.device.0, reference.key.0)),
            block: track
                .device(reference.device)
                .and_then(|device| device.triggers())
                .and_then(|list| list.row(&reference.key))
                .map(|row| &row.block),
        }
    }
}

/// What a planned send of a message that reads Surface values does when it goes out.
#[derive(Clone, Debug)]
pub enum Refers {
    /// One optional reference plan per message of a block.
    Block(Arc<[Option<Refers>]>),
    /// Each reference that is a whole argument, read again at the hit's beat.
    Read(Arc<[ReferenceRead]>),
    /// A line that reads a Surface value inside a larger expression, or in its address: built
    /// again at the hit's beat.
    Worked(Arc<Worked>),
    /// A reference names nothing on the track: the hit sends nothing, and says so once per launch.
    Dangling(Arc<SkippedSend>),
}

impl Refers {
    /// Whether a line of the hit names nothing on its track.
    pub(super) fn dangles(&self) -> bool {
        match self {
            Self::Dangling(_) => true,
            Self::Block(lines) => lines.iter().flatten().any(Self::dangles),
            Self::Read(_) | Self::Worked(_) => false,
        }
    }

    /// Whether a line of the hit reads a Surface value when it goes out.
    pub(super) fn reads(&self) -> bool {
        match self {
            Self::Block(lines) => lines.iter().flatten().any(Self::reads),
            Self::Read(_) | Self::Worked(_) => true,
            Self::Dangling(_) => false,
        }
    }
}

/// How many messages a planned `packet` sends: a block's skipped lines keep their place in it with
/// an empty message that never goes out.
pub(super) fn sent_messages(packet: &OscPacket, refers: Option<&Refers>) -> u64 {
    match refers {
        Some(Refers::Block(lines)) => lines
            .iter()
            .filter(|line| !matches!(line, Some(Refers::Dangling(_))))
            .count() as u64,
        Some(Refers::Dangling(_)) => 0,
        Some(Refers::Read(_) | Refers::Worked(_)) | None => {
            crate::sender::packet_message_count(packet)
        }
    }
}

/// One reference of a planned send: the argument it fills and what of the Surface it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceRead {
    /// Where the line that holds it sits in its block.
    line: usize,
    planned_nothing: bool,
    /// Its place among the packet's arguments.
    argument: usize,
    field: FieldRef,
    source: Source,
}

/// How a value read at a hit's beat becomes what the message sends, held apart from the project.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// A parameter's argument: its key as the Surface's stored values name it, and how the Surface
    /// converts it.
    Parameter { entry: EntryKey, wire: ArgumentWire },
    /// A path variable, whose number reads to a value of its set.
    Variable {
        key: VariableKey,
        values: VariableValues,
        ty: ReadType,
    },
}

impl ReferenceRead {
    /// The read of `resolved`, on `track`, that fills the argument `argument` of the line `line`.
    pub(super) fn of(track: &Track, resolved: &ResolvedRead, line: usize, argument: usize) -> Self {
        let (planned_nothing, field, source) = match resolved {
            ResolvedRead::Parameter(resolved) => (
                resolved.sent(resolved.stored()).is_none(),
                FieldRef {
                    parameter: resolved.parameter_ref(track.id),
                    field: resolved.field.key.clone(),
                },
                Source::Parameter {
                    entry: resolved.parameter.key.clone(),
                    wire: resolved.wire(),
                },
            ),
            ResolvedRead::Variable(resolved) => (
                false,
                FieldRef {
                    parameter: resolved.parameter_ref(track.id),
                    field: resolved.variable.field_key(),
                },
                Source::Variable {
                    key: resolved.variable.key.clone(),
                    values: resolved.variable.values.clone(),
                    ty: resolved.read_type(),
                },
            ),
        };
        Self {
            line,
            planned_nothing,
            argument,
            field,
            source,
        }
    }

    /// The control it reads.
    pub(super) fn field(&self) -> &FieldRef {
        &self.field
    }

    /// The number its control holds at the musical instant `musical`, offsets and all: what a line
    /// carries to its sends (`carry.rs`). None where nothing is known of it then.
    pub(super) fn number(&self, values: &Values, musical: Instant) -> Option<f64> {
        let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
        match values.in_force(&self.field.parameter, musical, &mut numbers) {
            InForce::Indexed(positions) => positions
                .iter()
                .position(|p| p.key.field == self.field.field)
                .map(|i| numbers[i]),
            InForce::Stored(project) => {
                let DeviceRef::Chain(device) = self.field.parameter.device;
                let surface = project
                    .track(self.field.parameter.track)?
                    .surface_view(&project.definitions, device)?;
                match &self.source {
                    Source::Parameter { entry, .. } => surface.value(entry, &self.field.field),
                    Source::Variable { key, values, .. } => {
                        let value = surface.variable(key)?.current();
                        values.contains(&value).then(|| values.number(&value))?
                    }
                }
            }
            InForce::Unknown => None,
        }
    }

    /// What it gives with its control at `number`.
    fn at(&self, number: f64) -> Read {
        match &self.source {
            Source::Parameter { wire, .. } => match wire.argument(number) {
                Some(argument) => Read::Value(argument),
                None => Read::Nothing,
            },
            Source::Variable { values, ty, .. } => {
                Read::Value(values.quantise(number).read_as(*ty))
            }
        }
    }

    fn unread(&self) -> Unread {
        // A block holds 16 lines and a message 16 arguments at most.
        Unread {
            line: self.line as u8,
            at: At::Argument(self.argument as u8),
        }
    }
}

/// A planned line that is worked out when it goes out: what its draws need, and each Surface value
/// it reads, once each.
#[derive(Clone, Debug)]
pub struct Worked {
    /// Where the line sits in its block.
    line: usize,
    /// The planned draw, so a value drawn is the one the plan drew whatever the Surface holds.
    draw: Draw,
    reads: Vec<WorkedRead>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WorkedRead {
    reference: Reference,
    read: ReferenceRead,
    /// What the project's stored value gives: what it reads where nothing says otherwise.
    stored: ReadValue,
}

impl WorkedRead {
    /// What `reference` names on `track`, or why it names nothing.
    pub(super) fn of(
        track: &Track,
        definitions: &crate::model::Definitions,
        reference: &Reference,
    ) -> Result<Self, ReferenceError> {
        let resolved = track.resolve_read(definitions, reference)?;
        Ok(Self {
            reference: reference.clone(),
            read: ReferenceRead::of(track, &resolved, 0, 0),
            stored: resolved.stored(),
        })
    }

    /// What it gives at the musical instant `musical`.
    pub(super) fn standing(&self, values: &Values, musical: Instant) -> ReadValue {
        self.given(read_at(values, &self.read, musical))
    }

    fn given(&self, read: Read) -> ReadValue {
        ReadValue {
            ty: self.stored.ty,
            value: match read {
                Read::Planned => self.stored.value.clone(),
                Read::Value(value) => Some(value),
                Read::Nothing => None,
            },
        }
    }
}

impl Worked {
    /// What `reference` reads: what its line `fixed` as it ran, else what stands at the musical
    /// instant `musical`.
    fn read(
        &self,
        (values, fixed): (&Values, Option<Fixed>),
        reference: &Reference,
        musical: Instant,
    ) -> Option<ReadValue> {
        let read = self
            .reads
            .iter()
            .find(|read| read.reference == *reference)?;
        Some(read.given(read_fixed((values, fixed), &read.read, self.line, musical)))
    }
}

/// A hit skipped because its message reads a Surface value its track doesn't have: what a client
/// tells the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedSend {
    pub line: usize,
    pub track: TrackId,
    /// The clip the hit is in; None where a press, a note or a key fired a Triggers row.
    pub clip: Option<ClipId>,
    /// The clip's name, or its message when it has none; a fired row's name or message. A block of
    /// several lines gives its first.
    pub clip_name: String,
    pub lane: MessageKey,
    /// The address the hit would have gone to, before track and output resolution.
    pub address: String,
    /// The reference as typed (`target.opacity`), or the expression that had no value.
    pub reference: String,
    /// Why it names nothing on the track.
    pub why: ReferenceError,
}

impl SkippedSend {
    /// "Clip 'Fade' skipped /event: no target.opacity on this track", or, when the parameter is
    /// there but the reference still names nothing, the resolver's reason: "…: two Surfaces on
    /// this track have a parameter 'opacity'".
    pub fn text(&self) -> String {
        let why = why_shown(&self.reference, &self.why);
        let whose = match self.clip {
            Some(_) => format!("Clip '{}'", self.clip_name),
            None => format!("Row '{}'", self.clip_name),
        };
        if self.line == 0 {
            format!("{whose} skipped {}: {why}", self.address)
        } else {
            format!("{whose} skipped line {} {}: {why}", self.line, self.address)
        }
    }
}

/// Why `reference` gave nothing, as the line that tells of a skipped send says it.
pub(super) fn why_shown(reference: &str, why: &ReferenceError) -> String {
    match why {
        ReferenceError::NoParameter { .. } | ReferenceError::NoVariable { .. } => {
            format!("no {reference} on this track")
        }
        // Without the names there are, which the typed check lists.
        ReferenceError::NoSurfaceNamed { name, .. } => {
            format!("no Surface '{name}' on this track")
        }
        // Nor the options there are.
        ReferenceError::NoOption { control, value, .. } => {
            format!("{control} has no option {value}")
        }
        other => other.to_string(),
    }
}

/// A line skipped at dispatch: its place in the block, and the expression that had no value at the
/// hit's beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unread {
    pub line: u8,
    pub at: At,
}

/// Which of a line's expressions had no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// The n-th of its address's, from 0.
    Address(u8),
    /// The one that is its n-th argument, from 0.
    Argument(u8),
}

impl Unread {
    /// For `expression`, one of the expressions `message` holds, as the line `line`.
    fn of(line: usize, message: &Message, expression: &Expression) -> Self {
        let place = |place: usize| u8::try_from(place).unwrap_or(u8::MAX);
        let argument = message.arguments.iter().position(|argument| {
            argument
                .expression()
                .is_some_and(|held| std::ptr::eq(held, expression))
        });
        let address = || {
            message
                .path
                .expressions()
                .position(|held| std::ptr::eq(held, expression))
        };
        Self {
            line: place(line),
            at: match argument {
                Some(argument) => At::Argument(place(argument)),
                None => At::Address(place(address().unwrap_or_default())),
            },
        }
    }

    fn expression(self, message: &Message) -> Option<&Expression> {
        match self.at {
            At::Address(at) => message.path.expressions().nth(usize::from(at)),
            At::Argument(at) => message.arguments.get(usize::from(at))?.expression(),
        }
    }
}

/// The lines one hit skipped at dispatch, at most one entry each, held without a list on the heap.
#[derive(Default)]
pub(super) struct Unreads {
    lines: [Option<Unread>; MAX_MESSAGE_LINES],
    count: usize,
}

impl Unreads {
    pub fn push(&mut self, unread: Unread) {
        if let Some(slot) = self.lines.get_mut(self.count) {
            *slot = Some(unread);
            self.count += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = Unread> + '_ {
        self.lines[..self.count].iter().copied().flatten()
    }
}

/// What a referring planned send of the line `line`, which holds `message`, needs: None for one
/// that reads no Surface value. It resolves each reference itself rather than through
/// `Track::message_strands`, since a line that resolves keeps what each resolution gives. `address`
/// is the line's own, for the report of one that names nothing. `draw` is asked only for a line
/// that is worked out when it goes out.
pub(super) fn refers(
    project: &Project,
    track: &Track,
    (clip, hit): (&Clip, &HitRef),
    (line, address): (usize, &str),
    message: &Message,
    draw: impl FnOnce() -> Draw,
) -> Option<Refers> {
    let dangling = |(reference, why): (String, ReferenceError)| {
        Refers::Dangling(Arc::new(skipped(
            track,
            (clip, hit),
            (line, address),
            reference,
            why,
        )))
    };
    if message
        .expressions()
        .any(|e| e.reference().is_none() && !e.references().is_empty())
    {
        return Some(match worked_reads(project, track, line, message) {
            Ok(reads) => Refers::Worked(Arc::new(Worked {
                line,
                draw: draw(),
                reads,
            })),
            Err(stranded) => dangling(stranded),
        });
    }
    let mut reads = Vec::new();
    for (argument, expression, reference) in message
        .arguments
        .iter()
        .enumerate()
        .filter_map(|(i, a)| Some((i, a.expression()?, a.reference()?)))
    {
        match track.resolve_read(&project.definitions, reference) {
            // A variable that mixes numbers and names has no type an argument can take.
            Ok(resolved) if !expression.fits(&[resolved.read_type()]) => {
                return track
                    .expression_strands(&project.definitions, expression)
                    .map(dangling);
            }
            Ok(resolved) => reads.push(ReferenceRead::of(track, &resolved, line, argument)),
            Err(why) => return Some(dangling((reference.text(), why))),
        }
    }
    (!reads.is_empty()).then(|| Refers::Read(reads.into()))
}

/// Each Surface value `message` reads, once each; else the first of its expressions that can send
/// nothing on `track`, and why.
fn worked_reads(
    project: &Project,
    track: &Track,
    line: usize,
    message: &Message,
) -> Result<Vec<WorkedRead>, (String, ReferenceError)> {
    let mut reads: Vec<WorkedRead> = Vec::new();
    let mut types = Vec::new();
    for expression in message.expressions() {
        types.clear();
        for reference in expression.references() {
            let resolved = track
                .resolve_read(&project.definitions, reference)
                .map_err(|why| (reference.text(), why))?;
            types.push(resolved.read_type());
            if !reads.iter().any(|read| read.reference == *reference) {
                reads.push(WorkedRead {
                    reference: reference.clone(),
                    read: ReferenceRead::of(track, &resolved, line, 0),
                    stored: resolved.stored(),
                });
            }
        }
        if !expression.fits(&types)
            && let Some(stranded) = track.expression_strands(&project.definitions, expression)
        {
            return Err(stranded);
        }
    }
    Ok(reads)
}

/// The plan of a line whose expression has no value on this send (a division by 0): it sends
/// nothing, and says so once per launch, as a line whose reference names nothing does: "Clip
/// 'Rise' skipped /level: 1 / 0 has no value".
pub(super) fn no_value(
    track: &Track,
    owner: (&Clip, &HitRef),
    line: (usize, &str),
    expression: &Expression,
) -> Refers {
    let reference = expression.text().trim().to_owned();
    let why = ReferenceError::NoValue {
        reference: reference.clone(),
    };
    Refers::Dangling(Arc::new(skipped(track, owner, line, reference, why)))
}

/// The report of the skipped line `line` of what `hit` sends, at `address`.
#[cold]
#[inline(never)]
pub(super) fn skipped(
    track: &Track,
    (clip, hit): (&Clip, &HitRef),
    (line, address): (usize, &str),
    reference: String,
    why: ReferenceError,
) -> SkippedSend {
    let owner = Owner::of(track, clip, hit);
    SkippedSend {
        line: owner.shown_line(line),
        track: track.id,
        clip: Some(clip.id),
        clip_name: if clip.name.is_empty() {
            owner
                .block
                .map_or_else(String::new, MessageBlock::shown_line)
        } else {
            clip.name.clone()
        },
        lane: owner.key,
        address: address.into(),
        reference,
        why,
    }
}

/// What one reference reads at the musical instant `musical`.
enum Read {
    Value(crate::model::OscArgument),
    /// It selects nothing then, or its Surface is gone: the hit sends nothing.
    Nothing,
    /// Nothing says otherwise: the planned value stands.
    Planned,
}

/// What `read`, of the line `line`, gives a send: the number its line `fixed` as it ran, else what
/// stands at the musical instant `musical`.
fn read_fixed(
    (values, fixed): (&Values, Option<Fixed>),
    read: &ReferenceRead,
    line: usize,
    musical: Instant,
) -> Read {
    match fixed.and_then(|fixed| fixed.number(line, &read.field)) {
        Some(number) => read.at(number),
        None => read_at(values, read, musical),
    }
}

fn read_at(values: &Values, read: &ReferenceRead, musical: Instant) -> Read {
    let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
    let found = values.in_force(&read.field.parameter, musical, &mut numbers);
    let (entry, wire) = match &read.source {
        Source::Parameter { entry, wire } => (entry, wire),
        Source::Variable {
            key,
            values: set,
            ty,
        } => {
            let then = VariablesThen::of(found, &numbers, &read.field.parameter);
            return match then.value(key, set) {
                Some(value) => Read::Value(value.read_as(*ty)),
                None => Read::Planned,
            };
        }
    };
    let value = match found {
        InForce::Indexed(positions) => {
            match positions
                .iter()
                .position(|p| p.key.field == read.field.field)
            {
                Some(i) => numbers[i],
                None => return Read::Planned,
            }
        }
        InForce::Stored(project) => {
            let DeviceRef::Chain(device) = read.field.parameter.device;
            match project
                .track(read.field.parameter.track)
                .and_then(|t| t.surface_view(&project.definitions, device))
                .and_then(|target| target.value(entry, &read.field.field))
            {
                Some(value) => value,
                None => return Read::Nothing,
            }
        }
        InForce::Unknown => return Read::Planned,
    };
    match wire.argument(value) {
        Some(argument) => Read::Value(argument),
        None => Read::Nothing,
    }
}

/// What `reference` reads on `track` at the instant `now` of a fire by hand, by a note or by a
/// key, which falls on no beat: what a hand, an envelope or the held value gives then, else the
/// stored value, converted as the Surface converts it; no value where that selects nothing. Why it
/// names nothing, when it does.
pub(super) fn read_now(
    values: &Values,
    project: &Project,
    track: &Track,
    reference: &crate::model::Reference,
    now: Instant,
) -> Result<ReadValue, ReferenceError> {
    let resolved = track.resolve_read(&project.definitions, reference)?;
    let read = ReferenceRead::of(track, &resolved, 0, 0);
    let stored = resolved.stored();
    Ok(ReadValue {
        ty: stored.ty,
        value: match read_at(values, &read, now) {
            Read::Value(argument) => Some(argument),
            Read::Nothing => None,
            Read::Planned => stored.value,
        },
    })
}

/// Why `expression` had no value for a send that read its Surface values by `read`, and the part
/// of it to name: a reference that names nothing or selects nothing, else the whole of it.
#[cold]
pub(super) fn why_unread(
    expression: &Expression,
    read: impl Fn(&Reference) -> Result<ReadValue, ReferenceError>,
) -> (String, ReferenceError) {
    let no_value = |text: String| {
        let why = ReferenceError::NoValue {
            reference: text.clone(),
        };
        (text, why)
    };
    for reference in expression.references() {
        match read(reference) {
            Ok(ReadValue { value: Some(_), .. }) => {}
            Ok(ReadValue { value: None, .. }) => return no_value(reference.text()),
            Err(why) => return (reference.text(), why),
        }
    }
    no_value(expression.text().trim().to_owned())
}

/// Each control the line `line`, which holds `message`, reads on `track`, once each. A read that names
/// nothing is left out: its line sends nothing, and says why where it is planned.
pub(super) fn reads_of(
    definitions: &crate::model::Definitions,
    track: &Track,
    line: usize,
    message: &Message,
) -> Vec<ReferenceRead> {
    let mut reads: Vec<ReferenceRead> = Vec::new();
    for reference in message.expressions().flat_map(Expression::references) {
        if let Ok(resolved) = track.resolve_read(definitions, reference) {
            let read = ReferenceRead::of(track, &resolved, line, 0);
            if !reads.iter().any(|held| held.field == read.field) {
                reads.push(read);
            }
        }
    }
    reads
}

impl Planner {
    /// The packet one line of a due hit sends through `output` in place of `planned`: at the address
    /// its path variables give, with the Surface values it reads. What its line read as the beat ran
    /// comes from `carries`, the rest from `values` at the hit's beat. None where `planned` stands;
    /// an error where a read gives nothing, so the line sends nothing.
    pub(super) fn sent_line(
        &self,
        (values, carries): (&Values, &Carries),
        event: &DueEvent,
        output: TrackId,
        planned: &OscPacket,
        (follows, refers): (Option<&ParameterRef>, Option<&Refers>),
    ) -> Result<Option<OscPacket>, Unread> {
        if follows.is_none() && !matches!(refers, Some(Refers::Read(_) | Refers::Worked(_))) {
            return Ok(None);
        }
        let from = (values, carries.of(self, event));
        // A hit that takes a path variable from its Surface goes where the variable stood.
        let following = follows
            .and_then(|parameter| self.following_packet(from, event, output, planned, parameter));
        let packet = following.as_ref().unwrap_or(planned);
        match refers {
            Some(Refers::Read(reads)) => self
                .referring_packet_result(from, event, output, packet, reads)
                .map(Some),
            Some(Refers::Worked(worked)) => {
                self.worked_packet(from, event, output, worked).map(Some)
            }
            _ => Ok(following),
        }
    }

    /// The packet a referring hit sends through `output` instead of `planned`: each reference
    /// read at the hit's beat. None when one reads nothing then, so the hit sends nothing.
    #[cfg(test)]
    pub(super) fn referring_packet(
        &self,
        values: &Values,
        event: &DueEvent,
        output: TrackId,
        planned: &OscPacket,
        reads: &[ReferenceRead],
    ) -> Option<OscPacket> {
        self.referring_packet_result((values, None), event, output, planned, reads)
            .ok()
    }

    /// [`Planner::referring_packet`], with the read that gave nothing.
    pub(super) fn referring_packet_result(
        &self,
        (values, fixed): (&Values, Option<Fixed>),
        event: &DueEvent,
        output: TrackId,
        planned: &OscPacket,
        reads: &[ReferenceRead],
    ) -> Result<OscPacket, Unread> {
        let OscPacket::Message(message) = planned else {
            return Ok(planned.clone());
        };
        let Some(first) = reads.first() else {
            return Ok(planned.clone());
        };
        let track = first.field.parameter.track;
        let Some(musical) = delay::shift(event.at, -self.project.send_delay_ms(track, output))
        else {
            return Ok(planned.clone());
        };
        let mut args = message.args.clone();
        for read in reads {
            match read_fixed((values, fixed), read, read.line, musical) {
                Read::Value(argument) => {
                    if let Some(slot) = args.get_mut(read.argument) {
                        *slot = osc_type(&argument);
                    }
                }
                Read::Nothing => return Err(read.unread()),
                Read::Planned if read.planned_nothing => return Err(read.unread()),
                Read::Planned => {}
            }
        }
        Ok(OscPacket::Message(OscMessage {
            addr: message.addr.clone(),
            args,
        }))
    }

    /// The packet the line `worked` of `event`'s hit sends through `output`: the line built again
    /// with its Surface values as they stand at the hit's beat and the draw it was planned with.
    /// An error where it has no value then, or the hit no longer resolves, so it sends nothing.
    pub(super) fn worked_packet(
        &self,
        (values, fixed): (&Values, Option<Fixed>),
        event: &DueEvent,
        output: TrackId,
        worked: &Worked,
    ) -> Result<OscPacket, Unread> {
        // A hit that no longer resolves reports nothing: its voice has no launch to report under.
        let gone = Unread {
            line: worked.line as u8,
            at: At::Address(0),
        };
        let hit = self.planned_hit(event).ok_or(gone)?;
        let track = self.project.track(hit.voice.track).ok_or(gone)?;
        let musical = delay::shift(event.at, -self.project.send_delay_ms(track.id, output))
            .unwrap_or(event.at);
        let read = |reference: &Reference| worked.read((values, fixed), reference, musical);
        let definition = &hit.event().definition;
        let message = track
            .hit_line(hit.clip, definition, worked.line, || worked.draw, &read)
            .ok_or(gone)?;
        let address = self
            .project
            .resolve_event_address(track.id, output, &message.piece)
            .ok_or(gone)?;
        let no_value = std::cell::Cell::new(None);
        hit_packet(&message, &[], &address, || worked.draw, &read, &no_value).ok_or_else(|| match (
            message.line,
            no_value.get(),
        ) {
            (Some(line), Some(expression)) => Unread::of(worked.line, line, expression),
            _ => gone,
        })
    }

    /// Note that the hit `event` sends skipped the line shown as `line` (from 1). True the first
    /// time in its voice's launch, when the user is told; a skip already told costs a look at a
    /// short list.
    pub(super) fn note_skip(&mut self, event: &DueEvent, line: usize) -> bool {
        let Some(hit) = self.planned_hit(event) else {
            return false;
        };
        let key = (lane_hash(&hit.event().definition), line);
        let Some(voice) = self.voices.iter_mut().find(|v| v.id == event.voice) else {
            return false;
        };
        let first = !voice.reported_skip.contains(&key);
        if first {
            voice.reported_skip.push(key);
        }
        first
    }

    /// The report of a line that `event`'s hit skipped at dispatch, its address as the plan drew
    /// it, or as typed where it reads the Surface. Asked once per launch and line, so it looks everything up again.
    #[cold]
    pub(super) fn unread_report(
        &self,
        clock: &impl TempoClock,
        event: &DueEvent,
        unread: Unread,
    ) -> Option<SkippedSend> {
        let hit = self.planned_hit(event)?;
        let track = self.project.track(hit.voice.track)?;
        let mut report = None;
        track.each_hit_message(
            &self.project.definitions,
            hit.clip,
            &hit.event().definition,
            &hit.event().variables,
            || self.draw_of(&hit, clock),
            &no_references,
            |line, message| {
                if line == usize::from(unread.line)
                    && let Some(expression) =
                        message.line.and_then(|message| unread.expression(message))
                {
                    let reference = expression.text().trim().to_owned();
                    let why = ReferenceError::NoValue {
                        reference: reference.clone(),
                    };
                    report = Some(skipped(
                        track,
                        (hit.clip, &hit.event().definition),
                        (line, message.piece.text()),
                        reference,
                        why,
                    ));
                }
            },
        );
        report
    }
}
