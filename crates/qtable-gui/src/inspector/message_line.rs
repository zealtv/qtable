//! The clip editor's message line (design of 2026-12-14): what the selected lane sends,
//! composed as playback composes it. One function from the editor's selection to a `Line`: the
//! address as path segments in their ink (older Paths dim, the parent piece mid, the lane's own
//! piece bright), then the arguments (name, type tag, value, mixed or enveloped), and whether the
//! line is the editable Message field or a read-out. `readout` draws a read-out line in any
//! row: the Message row on Events and Overview draws it in place of the field, and the end of
//! the Envelopes chooser row places the same piece for the chosen argument (`of_chosen`). The
//! Info View lists the line per destination with a "Sends" line.
//!
//! A Surface's face reads its entries by the same line: `of_entry` composes what one entry sends
//! with the values its controls show, and `boxed_readout` draws it with a box per value.
//!
//! The composition reuses what playback and the path fields already use: `path_context::paths`
//! for the Paths, `SurfaceView::resolved_path` and `hit_path::sounding_pins` for one hit's path
//! variables, `ParameterInfo::sent_argument` for a parameter's values. A lane that holds hits has
//! one builder whichever owns its message, a clip's message lane or a device's event: the owner
//! says where the values live (`HitValues`), as playback asks it (`Track::hit_message`), and only
//! a Surface adds variables and current values. A parameter sends every
//! argument in its definition's order, the enveloped one among them (checked against the packet
//! in this module's tests, 2026-12-14).

use super::event_editor::{ClipKey, State, lanes::Identity};
use super::hit_path::Followed;
use super::lane_view::{Choice, EditorTab};
use crate::control::measure::Face;
use crate::control::path_field::{Ownership, Segment};
use crate::control::path_readout::{Boxed, Ink, PathReadout, ReadValue, Short, SpanLine};
use crate::control::steady::{self, Room};
use crate::control::widgets::ControlMessage;
use crate::control::{SizeRole, Theme};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, Controls, DraftKey};
use crate::info::{EntryRef, Id, Subject};
use qtable_engine::model::{
    ArgumentRef, Breakpoint, Clip, DeviceRef, EntryKey, Event, EventRef, Expression, FieldDef,
    FieldKey, HitRef, HitValues, MAX_LANE_NUMBERS, MessageArgument, OscAddress, OscArgument,
    ParameterKey, PathLevel, PathValues, Project, Reference, SurfaceView, TARGET_PATH, TrackId,
    TriggerEncoding, canonical_argument, resolve_address,
};
use std::borrow::Cow;

/// What a line reads: one lane of a clip, by its header (no items) or by some of its hits (an
/// event or message lane) or points (an envelope lane), as indices into the clip's events or the
/// envelope's points. It is also the Info View's subject for the line, a lane header, a hit or a
/// point, so the two always tell the same message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) track: TrackId,
    pub(crate) slot: usize,
    pub(crate) lane: Identity,
    pub(crate) items: Vec<usize>,
}

/// The Paths before the lane's own piece, at one destination its track's paths resolve at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Destination {
    pub(crate) name: String,
    pub(crate) active: bool,
    /// Output, groups and track dim, then the parent piece mid (a Surface's Path, or the track
    /// for a message lane), as `path_context::paths` gives them; for one hit, the Target Path
    /// with its variables at the values the hit sends.
    pub(crate) prefix: Vec<Segment>,
}

/// One argument's value on the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    /// What goes on the wire.
    Sent(OscArgument),
    /// The selected hits or points differ here.
    Mixed,
    /// No value to tell: a lane header, or an envelope lane with no point selected. The line
    /// shows the argument's name.
    Unset,
    /// A message lane's expression, drawn at each send: the text between its braces, as typed.
    /// The line keeps it in its braces, as the lane does; the "Sends" line lists it bare.
    Drawn(String),
    /// A setter, a comment or a variable's own value, which goes to no address: whole, as typed.
    Line(String),
}

/// How an argument reads beside the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgumentInk {
    /// A hit's own value, a message lane's, or the value of the argument an envelope drives.
    Text,
    /// A header's argument name, or a parameter's argument at the Surface's current value beside
    /// the one an envelope drives.
    Dim,
    /// The argument the envelope drives, by name while no point is selected: automation red.
    Automation,
    /// A field of a moving point, by name: a dot in the points' ink before it.
    Point,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Argument {
    /// As the hit row and the Surface face name it; empty for a message lane's values.
    pub(crate) name: String,
    /// The OSC type tag it goes out with (`i`, `f`, `s`, `T`, `F`); differing tags of mixed
    /// values joined with `/`.
    pub(crate) tag: String,
    pub(crate) value: Value,
    pub(crate) ink: ArgumentInk,
    /// The variable whose value it sends, which a box names before the value. Only a face's own
    /// line says it (`of_entry`).
    pub(crate) variable: Option<String>,
    /// The value as its control on the face writes it (`0.80`), where that isn't as message text.
    /// Only a face's own line says it, so a drag there spills no digits (decided 2026-12-23).
    pub(crate) shown: Option<String>,
    /// The room its value keeps on the line while it changes.
    pub(crate) room: Room,
}

/// What `Argument::text` shows for values that differ, as the Variables group does.
pub(crate) const MIXED: &str = super::hit_path::MIXED;

impl Argument {
    /// As the line writes it: the value as message text (decided 2026-12-14: the text carries
    /// the type, `1` an Int, `1.0` a Float), `mixed`, or the argument's name.
    pub(crate) fn text(&self) -> Cow<'_, str> {
        match &self.value {
            Value::Sent(argument) => {
                Cow::Owned(super::lane_model::shown(&canonical_argument(argument)).into_owned())
            }
            Value::Mixed => Cow::Borrowed(MIXED),
            Value::Unset => Cow::Borrowed(&self.name),
            Value::Drawn(text) => {
                Cow::Owned(super::lane_model::shown(&format!("{{{text}}}")).into_owned())
            }
            Value::Line(text) => Cow::Borrowed(text),
        }
    }

    /// As the drawn line writes it: as its control shows it, else as `text`.
    pub(crate) fn reads(&self) -> Cow<'_, str> {
        self.shown
            .as_deref()
            .map_or_else(|| self.text(), Cow::Borrowed)
    }

    /// As the Info View's "Sends" line lists it: the name then the plain value, as message lanes
    /// list theirs (the tags already say the types).
    fn sends(&self) -> String {
        let value = match &self.value {
            Value::Sent(argument) => Some(plain(argument)),
            Value::Mixed => Some(MIXED.to_owned()),
            Value::Unset => None,
            Value::Drawn(text) => Some(super::lane_model::shown(text.trim()).into_owned()),
            Value::Line(text) => Some(text.clone()),
        };
        [Some(self.name.clone()).filter(|n| !n.is_empty()), value]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// One address the line resolves to, as the Info View lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Address<'a> {
    /// The destination it resolves at, or None for an absolute address, which ignores every Path.
    pub(crate) destination: Option<&'a Destination>,
    pub(crate) address: String,
    /// The non-empty pieces it comes from: `Output /bop · Track /kick · Event /hit`.
    pub(crate) breakdown: String,
}

/// The message line for one selection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    /// Each destination the track's paths resolve at, Main first; empty for an absolute entry and
    /// where the track reaches none.
    pub(crate) destinations: Vec<Destination>,
    /// The lane's own piece (bright): the event's, parameter's or message's path as typed, braces
    /// and all. None while nothing is selected.
    pub(crate) piece: Option<Segment>,
    /// The piece ignores every Path, as `abs` does.
    pub(crate) absolute: bool,
    pub(crate) arguments: Vec<Argument>,
    /// The type tag a Nil or Impulse event sends in place of arguments.
    pub(crate) trigger: Option<char>,
    /// The Message field (nothing selected, or a message lane); otherwise a read-out.
    pub(crate) editable: bool,
    /// What the Info View tells while the pointer rests on the line.
    pub(crate) subject: Option<Subject>,
    /// How many lines follow this one in its block: the dim `+2` after the values. A block's
    /// line reads its first message (decided 2026-12-21, as its compact views read it).
    pub(crate) more_lines: usize,
}

impl Line {
    /// The line of a parameter whose Send Mode is Off: its address is kept and nothing goes to it, so
    /// all of it is dim. Its values stay bright: it holds them, and a message can read them.
    fn unsent(mut self) -> Self {
        let paths = self.destinations.iter_mut().flat_map(|d| &mut d.prefix);
        for segment in paths.chain(&mut self.piece) {
            segment.ownership = Ownership::Inherited;
        }
        self
    }

    /// The address as the line draws it: the first destination's Paths, then the piece.
    pub(crate) fn segments(&self) -> Vec<Segment> {
        let prefix = self
            .destinations
            .first()
            .map(|d| d.prefix.clone())
            .unwrap_or_default();
        prefix.into_iter().chain(self.piece.clone()).collect()
    }

    fn resolve(&self, prefix: &[Segment]) -> String {
        let namespace: String = prefix.iter().map(|s| s.path.as_str()).collect();
        match &self.piece {
            Some(piece) if self.absolute => piece.path.clone(),
            Some(piece) => resolve_address(&namespace, &OscAddress::Relative(piece.path.clone())),
            None => namespace,
        }
    }

    /// Every address, one per destination, or the absolute one alone.
    pub(crate) fn addresses(&self) -> Vec<Address<'_>> {
        let breakdown = |segments: &[Segment]| {
            segments
                .iter()
                .filter(|s| !s.path.is_empty())
                .map(|s| format!("{} {}", s.label, s.path))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        if self.absolute {
            let piece: Vec<_> = self.piece.iter().cloned().collect();
            return vec![Address {
                destination: None,
                address: self.resolve(&[]),
                breakdown: format!("{} (Absolute)", breakdown(&piece)),
            }];
        }
        self.destinations
            .iter()
            .map(|d| {
                let segments: Vec<_> = d.prefix.iter().cloned().chain(self.piece.clone()).collect();
                Address {
                    destination: Some(d),
                    address: self.resolve(&d.prefix),
                    breakdown: breakdown(&segments),
                }
            })
            .collect()
    }

    /// How many other addresses the destinations give: the dim `+1` after the line.
    pub(crate) fn more(&self) -> usize {
        let mut distinct: Vec<String> = Vec::new();
        for address in self.addresses() {
            if !distinct.contains(&address.address) {
                distinct.push(address.address);
            }
        }
        distinct.len().saturating_sub(1)
    }

    /// The arguments as the line writes them, separated by spaces.
    pub(crate) fn arguments_text(&self) -> String {
        self.arguments
            .iter()
            .map(|a| a.text().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The Info View's "Sends" line: the type tags, then each argument by name and value
    /// (`Sends s f: file clicks, gain 0.5`). A header names its arguments without values.
    pub(crate) fn sends(&self) -> String {
        if self.arguments.is_empty() {
            return match self.trigger {
                Some(tag) => format!("Sends {tag}"),
                None => "Sends no values".into(),
            };
        }
        let tags: Vec<_> = self.arguments.iter().map(|a| a.tag.as_str()).collect();
        let values: Vec<_> = self.arguments.iter().map(Argument::sends).collect();
        format!("Sends {}: {}", tags.join(" "), values.join(", "))
    }
}

/// The line drawn to read, not type (`Line::editable` false): its address in the path inks,
/// the arguments after it (a value bright, a name dim, the enveloped argument's name in
/// automation red), and the dim `+N` of further destinations. Pointing at it gives the Info
/// View the line's lane. It never wraps: short of room, it cuts (`Short::Cut`, filling the row
/// it holds) or gives way whole (`Short::GiveWay`, as wide as its text, for a row's
/// lowest-priority element).
pub(crate) fn readout<M: ControlMessage<DraftKey> + 'static>(
    controls: &Controls<'_>,
    (track, slot): (TrackId, usize),
    line: &Line,
    short: Short,
) -> iced::Element<'static, M> {
    let id = ControlId::action(
        View::Clip,
        "message line",
        ControlOwner::ClipSlot(track, slot),
    );
    read(controls, (id, Id::MessageLine), line, short, None)
}

/// The line drawn to read with a box per argument, after the name of what sends it. It fills the
/// row it holds.
pub(crate) fn boxed_readout<M: ControlMessage<DraftKey> + 'static>(
    controls: &Controls<'_>,
    identity: (ControlId, Id),
    line: &Line,
    boxed: Boxed,
) -> iced::Element<'static, M> {
    read(controls, identity, line, Short::Cut, Some(boxed))
}

/// The text of `boxed_readout` alone, with no name before it, for a list that draws many.
pub(crate) fn boxed_line(theme: Theme, line: &Line) -> SpanLine {
    let kind = kind(line, Short::Cut, Some(Boxed::default()));
    SpanLine::new(&kind, crate::style::detail::TEXT_SIZE, theme, true)
}

/// Where all of `boxed_readout` stands in a row `width` wide.
#[cfg(test)]
pub(crate) fn boxed_places(
    line: &Line,
    boxed: Boxed,
    width: f32,
) -> crate::control::path_readout::Places {
    let kind = kind(line, Short::Cut, Some(boxed));
    let theme = crate::control::LIVE_DARK;
    SpanLine::new(&kind, crate::style::detail::TEXT_SIZE, theme, true).places(width)
}

fn read<M: ControlMessage<DraftKey> + 'static>(
    controls: &Controls<'_>,
    (id, help): (ControlId, Id),
    line: &Line,
    short: Short,
    boxed: Option<Boxed>,
) -> iced::Element<'static, M> {
    controls.path_readout(
        Control::new(id, help, kind(line, short, boxed)).role(match short {
            Short::Cut => SizeRole::Fill,
            Short::GiveWay => SizeRole::Content,
        }),
    )
}

fn kind(line: &Line, short: Short, boxed: Option<Boxed>) -> PathReadout<Option<Subject>> {
    let values = line
        .arguments
        .iter()
        .map(|argument| ReadValue {
            text: argument.reads().into_owned(),
            ink: match argument.ink {
                ArgumentInk::Text => Ink::Value,
                ArgumentInk::Dim => Ink::Dim,
                ArgumentInk::Automation => Ink::Automation,
                ArgumentInk::Point => Ink::Point,
            },
            from: argument.variable.clone(),
            // A name, `mixed` or an expression isn't a value of the argument's.
            room: match argument.value {
                Value::Sent(_) | Value::Line(_) => argument.room.clone(),
                _ => Room::Own,
            },
        })
        .collect();
    // In words where each value has its box: `+2` beside them reads as two more values.
    let lines = match boxed {
        Some(_) => crate::block_lines::more_lines(line.more_lines),
        None => crate::block_lines::more(line.more_lines),
    };
    PathReadout {
        address: line.segments(),
        values,
        more: line.more(),
        lines,
        short,
        boxed,
        subject: line.subject.clone(),
    }
}

/// What the editor's selection names, for the line.
#[derive(Debug, PartialEq)]
pub(super) enum Selected {
    Nothing,
    One(Identity, Vec<usize>),
    Several,
}

/// The selection in the clip at `key`, as the Message field reads it (`State::message_for`): the
/// one picked hit's or point's lane, else the content selection's one lane with the items on it,
/// else the one selected header with its selected point; more than one lane is several.
pub(super) fn selected(state: &State, key: ClipKey, clip: &Clip) -> Selected {
    if let Some(content) = state.content.as_ref().filter(|s| s.key == key) {
        if content.count() == 1 {
            if let Some(event) = content.hits.first().and_then(|&i| clip.events.get(i)) {
                return Selected::One(Identity::of_hit(&event.definition), content.hits.clone());
            }
            if let Some((target, point)) = content.points.first() {
                return Selected::One(Identity::Envelope(target.clone()), vec![*point]);
            }
        }
        return match content.lanes.as_slice() {
            [] => Selected::Nothing,
            [lane] => {
                let items = match lane {
                    Identity::Envelope(target) => envelope_items(state, key, target),
                    _ => content
                        .hits
                        .iter()
                        .copied()
                        .filter(|&i| {
                            clip.events
                                .get(i)
                                .is_some_and(|e| Identity::of_hit(&e.definition) == *lane)
                        })
                        .collect(),
                };
                Selected::One(lane.clone(), items)
            }
            _ => Selected::Several,
        };
    }
    match state
        .lanes
        .as_ref()
        .filter(|s| s.key == key)
        .map(|s| s.items.as_slice())
    {
        None | Some([]) => Selected::Nothing,
        Some([lane]) => {
            let items = match lane {
                Identity::Envelope(target) => envelope_items(state, key, target),
                _ => Vec::new(),
            };
            Selected::One(lane.clone(), items)
        }
        Some(_) => Selected::Several,
    }
}

/// The points of the envelope `target` the editor has selected in the clip at `key`: a content
/// selection's, else the one selected point's. The one reading of an envelope's selection, for
/// `selected` and `of_chosen`.
fn envelope_items(state: &State, key: ClipKey, target: &ArgumentRef) -> Vec<usize> {
    match state.content.as_ref().filter(|s| s.key == key) {
        Some(content) => content
            .points
            .iter()
            .filter(|(t, _)| t == target)
            .map(|(_, i)| *i)
            .collect(),
        None => state
            .point
            .as_ref()
            .filter(|p| p.lane.key == key && p.lane.target == *target)
            .map(|p| p.index)
            .into_iter()
            .collect(),
    }
}

/// The message line for the editor's selection in the clip at `key`: the Message field while
/// nothing or a message lane is selected, a read-out for a Surface event or envelope lane, its
/// hits or points, and None (the row shows nothing and takes no typing) for several lanes or a
/// lane that sends nothing.
pub(crate) fn of_selection(
    project: &Project,
    state: &State,
    key: ClipKey,
    clip: &Clip,
) -> Option<Line> {
    match selected(state, key, clip) {
        Selected::Nothing => Some(nothing(project, key.track)),
        Selected::Several => None,
        Selected::One(lane, items) => of_shown(
            project,
            &Source {
                track: key.track,
                slot: key.slot,
                lane,
                items,
            },
        ),
    }
}

/// The line a tab shows: on Events and Overview the selection's (`of_selection`), on Envelopes
/// the chosen argument's (`of_chosen`), or none while Envelopes has no argument to show.
pub(crate) fn of_tab(
    project: &Project,
    state: &State,
    key: ClipKey,
    clip: &Clip,
    choice: &Choice,
) -> Option<Line> {
    match (choice.tab, choice.one_lane()) {
        (EditorTab::Envelopes, Some(target)) => of_chosen(project, state, key, target),
        (EditorTab::Envelopes, None) => None,
        _ => of_selection(project, state, key, clip),
    }
}

/// The Envelopes tab's line: the argument its choosers show, with the points selected on its
/// lane (a time selection's, else the one selected point). None while that parameter sends
/// nothing itself, as for `of_source`.
pub(crate) fn of_chosen(
    project: &Project,
    state: &State,
    key: ClipKey,
    target: &ArgumentRef,
) -> Option<Line> {
    let items = envelope_items(state, key, target);
    of_source(
        project,
        &Source {
            track: key.track,
            slot: key.slot,
            lane: Identity::Envelope(target.clone()),
            items,
        },
    )
}

/// The line for one lane of a clip and some of its items; None while the clip no longer holds
/// it, or for an envelope whose parameter sends nothing itself (Device On, a variable, a
/// generator's shape).
pub(crate) fn of_source(project: &Project, source: &Source) -> Option<Line> {
    of_source_line(project, source, None)
}

/// `of_source` as the message line reads a block, by the one line its header shows
/// (`MessageBlock::shown_at`): its message, or a setter or comment as typed, with no address.
fn of_shown(project: &Project, source: &Source) -> Option<Line> {
    let Some(block) = block_of(project, source) else {
        return of_source(project, source);
    };
    let at = block.shown_at();
    match block.message(at) {
        Some(_) => of_source_line(project, source, Some(at)),
        None => {
            // A message lane is the Message field; a device's row reads out.
            let editable = matches!(source.lane, Identity::Message(_));
            no_message(Subject::Line(source.clone()), block, editable)
        }
    }
}

/// `of_source` for one line of the lane's block (`line`, from 0): that line's message, or None
/// for a line that sends nothing (a setter, a comment). `None` reads the block's first message, or
/// in a block with none the line it shows by, as typed and with no address.
pub(crate) fn of_source_line(
    project: &Project,
    source: &Source,
    line: Option<usize>,
) -> Option<Line> {
    let clip = project.clip(source.track, source.slot)?;
    match &source.lane {
        Identity::Message(key) => hits(project, source, clip, &HitRef::Message(key.clone()), line),
        Identity::Event(reference) => hits(
            project,
            source,
            clip,
            &HitRef::Event(reference.clone()),
            line,
        ),
        Identity::Envelope(target) => envelope(project, source, clip, target),
    }
}

/// The block a lane's hits send, when its owner holds one: a message lane's, a Triggers row's.
pub(crate) fn block_of<'a>(
    project: &'a Project,
    source: &Source,
) -> Option<&'a qtable_engine::model::MessageBlock> {
    match &source.lane {
        Identity::Message(key) => project
            .clip(source.track, source.slot)?
            .lanes
            .iter()
            .filter_map(|l| l.message())
            .find(|m| m.key == *key)
            .map(|m| &m.block),
        Identity::Event(reference) => project.event(source.track, reference)?.1.block,
        Identity::Envelope(_) => None,
    }
}

/// The message `line` of `block` names, or its first message for no line.
fn block_message(
    block: &qtable_engine::model::MessageBlock,
    line: Option<usize>,
) -> Option<&qtable_engine::model::Message> {
    match line {
        None => block.first_message(),
        Some(line) => match block.lines.get(line)? {
            qtable_engine::model::MessageLine::Message(message) => Some(message),
            _ => None,
        },
    }
}

/// The line of a block that shows by a setter or a comment: that line as typed, with no address,
/// for it goes to none.
fn no_message(
    subject: Subject,
    block: &qtable_engine::model::MessageBlock,
    editable: bool,
) -> Option<Line> {
    let shown = crate::block_lines::line_text(block.lines.get(block.shown_at())?);
    Some(Line {
        destinations: Vec::new(),
        piece: None,
        absolute: false,
        arguments: vec![Argument {
            name: String::new(),
            tag: String::new(),
            value: Value::Line(shown),
            ink: ArgumentInk::Text,
            variable: None,
            shown: None,
            room: Room::Own,
        }],
        trigger: None,
        editable,
        subject: Some(subject),
        more_lines: block.lines.len() - 1,
    })
}

/// Nothing selected: the empty Message field after the track's Paths.
fn nothing(project: &Project, track: TrackId) -> Line {
    Line {
        destinations: destinations(project, track, PathLevel::Under, None),
        piece: None,
        absolute: false,
        arguments: Vec::new(),
        trigger: None,
        editable: true,
        subject: None,
        more_lines: 0,
    }
}

/// What a lane's owner says its message is, for the line: the clip for its own message lane,
/// else the device that answers for the event (`Track::event`).
struct Owner<'a> {
    /// The piece's label: "Message" for the clip's own lane, "Event" for a device's.
    label: &'static str,
    path: &'a OscAddress,
    values: HitValues<'a>,
    trigger: TriggerEncoding,
    /// The Paths the piece sits under: the track's for a message lane, the device's own Path
    /// after them for an event.
    level: PathLevel,
    /// The Surface whose variables one hit resolves and whose current values a header shows:
    /// the Surface's own answer, which no other owner has.
    surface: Option<SurfaceView<'a>>,
    /// A message lane is the Message field; a device's event reads out.
    editable: bool,
    /// The lines of its block besides the one shown.
    more_lines: usize,
}

/// The line of a lane that holds hits, whichever owns its message (a clip's message lane or a
/// device's event); None while its owner no longer answers for it.
fn hits(
    project: &Project,
    source: &Source,
    clip: &Clip,
    lane: &HitRef,
    line: Option<usize>,
) -> Option<Line> {
    let track = source.track;
    let owner = match lane {
        HitRef::Message(key) => {
            let lane = clip
                .lanes
                .iter()
                .filter_map(|l| l.message())
                .find(|m| m.key == *key)?;
            let Some(message) = block_message(&lane.block, line) else {
                return match line {
                    Some(_) => None,
                    None => no_message(Subject::Line(source.clone()), &lane.block, true),
                };
            };
            // What `MessageLane::hit_message` sends, as typed: an expression stays unevaluated.
            Owner {
                label: "Message",
                path: message.path.address(),
                values: HitValues::OnLane(message.arguments.as_slice()),
                trigger: TriggerEncoding::Bare,
                level: PathLevel::Under,
                surface: None,
                editable: true,
                more_lines: lane.block.lines.len().saturating_sub(1),
            }
        }
        HitRef::Event(event) => {
            let (device, info) = project.event(track, event)?;
            if let Some(block) = info.block
                && line.is_none()
                && block.first_message().is_none()
            {
                return no_message(Subject::Line(source.clone()), block, false);
            }
            // A Triggers row's block: the line asked for, else what the row says it sends.
            let (path, values) = match (info.block, line) {
                (Some(block), Some(_)) => {
                    let message = block_message(block, line)?;
                    (
                        message.path.address(),
                        HitValues::OnLane(message.arguments.as_slice()),
                    )
                }
                _ => (info.path, info.values),
            };
            Owner {
                label: "Event",
                path,
                values,
                trigger: info.trigger,
                level: PathLevel::Device(device.id),
                surface: device.surface_view(&project.definitions),
                editable: false,
                more_lines: info.block.map_or(0, |b| b.lines.len().saturating_sub(1)),
            }
        }
    };
    let selected: Vec<&Event> = source
        .items
        .iter()
        .filter_map(|&i| clip.events.get(i))
        .filter(|e| e.definition == *lane)
        .collect();
    // One hit sends its own variables' values; a header or several hits keep the braces, as the
    // lane and the Info View show them.
    let resolved = match (selected.as_slice(), &owner.surface) {
        ([hit], Some(target)) => Some(
            target
                .resolved_path(&super::hit_path::sounding_pins(project, track, clip, hit))
                .into_owned(),
        ),
        _ => None,
    };
    let (piece, absolute) = own(owner.label, owner.path);
    let arguments = match owner.values {
        // The owner holds the message: what every hit sends.
        HitValues::OnEvent(arguments) => arguments
            .iter()
            .map(|argument| Argument {
                name: String::new(),
                tag: argument.type_tag().into(),
                value: Value::Sent(argument.clone()),
                ink: ArgumentInk::Text,
                variable: None,
                shown: None,
                room: Room::Own,
            })
            .collect(),
        // A message lane's: constant values as sent, an expression as typed.
        HitValues::OnLane(arguments) => arguments
            .iter()
            .map(|argument| match argument {
                // An expression's value is drawn at each send: the line shows it as typed, with
                // the type it was fixed to when typed. Where that hangs on a Surface value the
                // track says; one that can send nothing there shows none.
                MessageArgument::Expr(expression) => Argument {
                    name: String::new(),
                    tag: project
                        .track(track)
                        .and_then(|t| t.expression_type(&project.definitions, expression))
                        .map_or("", |field| field.type_tag())
                        .into(),
                    value: Value::Drawn(expression.text().to_owned()),
                    ink: ArgumentInk::Text,
                    variable: None,
                    shown: None,
                    room: Room::Own,
                },
                constant => {
                    let value = constant.value().expect("a value argument has a value");
                    Argument {
                        name: String::new(),
                        tag: value.type_tag().into(),
                        value: Value::Sent(value),
                        ink: ArgumentInk::Text,
                        variable: None,
                        shown: None,
                        room: Room::Own,
                    }
                }
            })
            .collect(),
        HitValues::OnHit(fields) if selected.is_empty() => fields
            .iter()
            .enumerate()
            .map(|(position, field)| Argument {
                name: field.display_name(position).into_owned(),
                tag: (match (&owner.surface, lane) {
                    (Some(target), HitRef::Event(event)) => {
                        target.current_argument(&event.key, field)
                    }
                    _ => field.default.clone(),
                })
                .type_tag()
                .into(),
                value: Value::Unset,
                ink: ArgumentInk::Dim,
                variable: None,
                shown: None,
                room: Room::Own,
            })
            .collect(),
        HitValues::OnHit(fields) => {
            let followed = |hit| Followed::by(project, track, clip, hit);
            let sent = sent_arguments(owner.surface.as_ref(), fields, &selected, followed);
            hit_arguments(fields, &sent)
        }
    };
    Some(Line {
        destinations: relative(absolute, || {
            destinations(project, track, owner.level, resolved.as_deref())
        }),
        piece: Some(piece),
        absolute,
        arguments,
        trigger: owner.trigger.letter(),
        editable: owner.editable,
        subject: Some(Subject::Line(source.clone())),
        more_lines: owner.more_lines,
    })
}

/// What each of `hits`, all of one event with these `fields`, sends: its own arguments, borrowed
/// as they are where none takes a variable, since every view asks for every selected hit.
fn sent_arguments<'h, 'p>(
    surface: Option<&SurfaceView>,
    fields: &[FieldDef],
    hits: &[&'h Event],
    followed: impl FnOnce(&'h Event) -> Followed<'p>,
) -> Vec<Cow<'h, [OscArgument]>> {
    let linked = surface.filter(|_| !fields.iter().all(FieldDef::has_control));
    let (Some(surface), Some(first)) = (linked, hits.first()) else {
        let own = |hit: &&'h Event| Cow::Borrowed(hit.arguments.as_slice());
        return hits.iter().map(own).collect();
    };
    let followed = followed(first);
    hits.iter()
        .map(|hit| {
            let mut arguments = hit.arguments.clone();
            for (position, value) in surface.variable_arguments(fields, &followed.pins(hit)) {
                if let Some(argument) = arguments.get_mut(position) {
                    *argument = value;
                }
            }
            Cow::Owned(arguments)
        })
        .collect()
}

/// The arguments by position of the hits that send `sent`, each hit's own values with a variable's
/// in place of the argument that takes it: `mixed` where they differ. Named as the hit row names
/// them.
fn hit_arguments(fields: &[FieldDef], sent: &[Cow<'_, [OscArgument]>]) -> Vec<Argument> {
    let count = sent.iter().map(|hit| hit.len()).max().unwrap_or(0);
    (0..count)
        .map(|position| {
            let values: Vec<Option<&OscArgument>> =
                sent.iter().map(|hit| hit.get(position)).collect();
            let value = match values.first() {
                Some(Some(first)) if values.iter().all(|v| *v == Some(*first)) => {
                    Value::Sent((*first).clone())
                }
                _ => Value::Mixed,
            };
            let mut tags: Vec<&str> = Vec::new();
            for found in values.into_iter().flatten() {
                if !tags.contains(&found.type_tag()) {
                    tags.push(found.type_tag());
                }
            }
            Argument {
                name: fields
                    .get(position)
                    .map(|f| f.display_name(position).into_owned())
                    .unwrap_or_else(|| FieldDef::position_label(position)),
                tag: tags.join("/"),
                value,
                ink: ArgumentInk::Text,
                variable: None,
                shown: None,
                room: (fields.get(position))
                    .filter(|field| field.has_control())
                    .map_or(Room::Own, Room::of_field),
            }
        })
        .collect()
}

fn envelope(project: &Project, source: &Source, clip: &Clip, target: &ArgumentRef) -> Option<Line> {
    let track = source.track;
    let owner = project.track(track)?;
    let host = owner.host(&project.definitions, target.device)?;
    let parameter = host.parameter(&target.parameter)?;
    let piece = host.address_piece(&target.parameter)?;
    let DeviceRef::Chain(device) = target.device;
    // A Surface's parameter reads as its Paths, the Target Path (mid) and its own path; another
    // kind's piece comes whole, after the track's Paths.
    let (level, path, taken) = match owner
        .device(device)
        .and_then(|d| d.surface_view(&project.definitions))
        .and_then(|view| Some((view, view.parameter(&target.parameter)?)))
    {
        // An argument that takes a variable sends the value the Surface holds for it.
        Some((view, definition)) => (
            PathLevel::Device(device),
            definition.path.clone(),
            view.variable_arguments(&definition.fields, &Default::default()),
        ),
        None => (PathLevel::Under, piece, Vec::new()),
    };
    let (piece, absolute) = own("Param", &path);
    let points = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .find(|e| e.target == *target)
        .map_or(&[][..], |e| e.points.as_slice());
    let chosen: Vec<_> = source.items.iter().filter_map(|&i| points.get(i)).collect();
    let driven = owner.lane_numbers(&project.definitions, target);
    // What each argument is sent at the chosen points, which for a colour isn't what a point holds.
    let sent: Vec<[f64; MAX_LANE_NUMBERS]> = driven.as_ref().map_or_else(
        |_| {
            let number = |p: &Breakpoint, n| p.numbers().nth(n).unwrap_or_default();
            let numbers = |p: &&Breakpoint| std::array::from_fn(|n| number(p, n));
            chosen.iter().map(numbers).collect()
        },
        |lane| {
            let reader = lane.reader(points);
            chosen.iter().map(|point| reader.sent_at(point)).collect()
        },
    );
    let driven = driven.map_or_else(|_| vec![target.clone()], |lane| lane.arguments);
    let arguments = parameter
        .fields
        .iter()
        .enumerate()
        .map(|(position, field)| {
            // A parameter's only control goes by the parameter's name, as its lane does.
            let name = if parameter.is_only_control(field) {
                parameter.name.to_string()
            } else {
                field.name.to_string()
            };
            let current = taken
                .iter()
                .find(|(at, _)| *at == position)
                .map(|(_, value)| value.clone())
                .or_else(|| parameter.sent_argument(field, field.value));
            // One that takes a variable has the value the variable holds, whatever the argument's own range.
            let room = match &field.variable {
                Some(_) => Room::Own,
                None => Room::sent(
                    field.value_type,
                    field.control,
                    &field.spec,
                    &field.options,
                    field.alpha,
                ),
            };
            let fallback = || match &current {
                Some(argument) => argument.type_tag().to_owned(),
                None => field.value_type.letter().to_string(),
            };
            let Some(number) = driven.iter().position(|a| a.field == *field.key) else {
                return Argument {
                    name,
                    tag: fallback(),
                    value: current.clone().map_or(Value::Unset, Value::Sent),
                    ink: ArgumentInk::Dim,
                    variable: None,
                    shown: None,
                    room,
                };
            };
            let sent: Vec<Option<OscArgument>> = (sent.iter())
                .map(|values| parameter.sent_argument(field, values[number]))
                .collect();
            let (value, ink) = match sent.first() {
                None => (Value::Unset, ArgumentInk::Automation),
                Some(Some(first)) if sent.iter().all(|s| s.as_ref() == Some(first)) => {
                    (Value::Sent(first.clone()), ArgumentInk::Text)
                }
                Some(_) => (Value::Mixed, ArgumentInk::Text),
            };
            let tag = match &value {
                Value::Sent(argument) => argument.type_tag().to_owned(),
                _ => fallback(),
            };
            Argument {
                name,
                tag,
                value,
                ink,
                variable: None,
                shown: None,
                room,
            }
        })
        .collect();
    let line = Line {
        destinations: relative(absolute, || destinations(project, track, level, None)),
        piece: Some(piece),
        absolute,
        arguments,
        trigger: None,
        editable: false,
        subject: Some(Subject::Line(source.clone())),
        more_lines: 0,
    };
    Some(if parameter.output.send_mode.sends() {
        line
    } else {
        line.unsent()
    })
}

/// The line of one entry of a Surface on `track`: what its pad, or a move of its control, sends
/// with the values its controls show. `in_force` gives a control's value where something besides
/// the Surface's stored one is in force (an envelope, a drag held until its release), by entry and
/// argument, a variable's under `TARGET_PATH`. None for an entry the Surface lacks.
pub(crate) fn of_entry(
    project: &Project,
    track: TrackId,
    surface: SurfaceView<'_>,
    entry: &EntryKey,
    in_force: impl Fn(&EntryKey, &FieldKey) -> Option<f64>,
) -> Option<Line> {
    let event = surface.event(entry);
    let parameter = surface.parameters().iter().find(|p| p.key == *entry);
    let (label, path, fields, trigger) = match (event, parameter) {
        (Some(e), _) => ("Event", &e.path, &e.fields, e.trigger_encoding.letter()),
        (None, Some(p)) => ("Param", &p.path, &p.fields, None),
        (None, None) => return None,
    };
    let own_path = EntryKey(TARGET_PATH.into());
    let pins: PathValues = surface
        .entry_variables(path, fields)
        .into_iter()
        .filter_map(|variable| {
            let number = in_force(&own_path, &variable.field_key())?;
            Some((variable.key.clone(), variable.values.quantise(number)))
        })
        .collect();
    let mut sent: Vec<Option<OscArgument>> = if event.is_some() {
        let current = |field| Some(surface.current_argument(entry, field));
        fields.iter().map(current).collect()
    } else {
        let owner = project.track(track)?;
        let host = owner.host(&project.definitions, DeviceRef::Chain(surface.id()))?;
        let info = host.parameter(&ParameterKey(entry.0.clone()))?;
        (info.fields.iter())
            .map(|field| {
                let value = in_force(entry, &field.key).unwrap_or(field.value);
                info.sent_argument(field, value)
            })
            .collect()
    };
    for (position, value) in surface.variable_arguments(fields, &pins) {
        if let Some(argument) = sent.get_mut(position) {
            *argument = Some(value);
        }
    }
    let arguments = fields
        .iter()
        .zip(sent)
        .enumerate()
        .map(|(position, (field, sent))| {
            let shown = sent.as_ref().and_then(|sent| as_shown(field, sent));
            Argument {
                name: field.display_name(position).into_owned(),
                tag: sent
                    .as_ref()
                    .map_or(field.default.type_tag(), OscArgument::type_tag)
                    .into(),
                value: sent.map_or(Value::Unset, Value::Sent),
                ink: ArgumentInk::Text,
                variable: field.variable.clone(),
                shown,
                room: match &field.variable {
                    Some(name) => (surface.variables().iter())
                        .find(|variable| variable.name == *name)
                        .map_or(Room::Own, |variable| {
                            Room::of_variable(&variable.values, Some(field.value_type))
                        }),
                    None => Room::of_field(field),
                },
            }
        })
        .collect();
    let (piece, absolute) = own(label, path);
    let line = Line {
        destinations: relative(absolute, || {
            let level = PathLevel::Device(surface.id());
            let path = surface.resolved_path(&pins);
            let mut destinations = destinations(project, track, level, Some(&path));
            if let Some(widest) = widest_path(surface) {
                let last = destinations.iter_mut().filter_map(|d| d.prefix.last_mut());
                for segment in last.filter(|segment| segment.path == path) {
                    segment.widest = Some(widest.clone());
                }
            }
            destinations
        }),
        piece: Some(piece),
        absolute,
        arguments,
        trigger,
        editable: false,
        subject: Some(Subject::SurfaceEntry(EntryRef::surface(
            event.is_none(),
            track,
            surface.id(),
            entry,
        ))),
        more_lines: 0,
    };
    Some(if parameter.is_some_and(|p| !p.send_mode.sends()) {
        line.unsent()
    } else {
        line
    })
}

/// The Target Path as wide as its variables' values make it; None where it holds none.
fn widest_path(surface: SurfaceView<'_>) -> Option<String> {
    let placed = surface.placed_variables();
    let mut path = surface.path().as_str().to_owned();
    for variable in &placed {
        let longest = steady::longest(&Room::of_variable(&variable.values, None), value_face())?;
        path = path.replace(&format!("{{{}}}", variable.name), &longest);
    }
    (!placed.is_empty()).then_some(path)
}

fn value_face() -> Face {
    Face::value(iced::Pixels(crate::style::detail::TEXT_SIZE as f32))
}

/// The message of a device's template at `address`, with `arguments` as the device's face reads them.
pub(crate) fn of_template(
    project: &Project,
    track: TrackId,
    address: &OscAddress,
    arguments: Vec<Argument>,
) -> Line {
    let (piece, absolute) = own("Message", address);
    Line {
        destinations: relative(absolute, || {
            destinations(project, track, PathLevel::Under, None)
        }),
        piece: Some(piece),
        absolute,
        arguments,
        trigger: None,
        editable: false,
        subject: None,
        more_lines: 0,
    }
}

/// The line of a Triggers row fired now: its block's first message, and whether it sends one. A value that
/// only the Control Surface settles reads as sent now, after the name of what it reads; one an expression
/// draws at the fire keeps its expression, as does a read that a setter before it in the block changes. A row
/// with no message, or whose expression has no value here, sends nothing. None for a row that has gone.
pub(crate) fn of_row(
    project: &Project,
    automation: &[qtable_engine::scheduler::AutomationValue],
    track: TrackId,
    event: &EventRef,
) -> Option<(Line, bool)> {
    use qtable_engine::model::{Draw, MessageLine};
    let (device, info) = project.event(track, event)?;
    let block = info.block?;
    let subject = Subject::Trigger(track, event.clone());
    let at = (block.lines.iter()).position(|line| matches!(line, MessageLine::Message(_)));
    let Some(MessageLine::Message(message)) = at.and_then(|at| block.lines.get(at)) else {
        return Some((no_message(subject, block, false)?, false));
    };
    let set_before = (block.lines.iter())
        .take_while(|line| !matches!(line, MessageLine::Message(_)))
        .any(|line| matches!(line, MessageLine::Setter(_)));
    let here = crate::info::Here::of(project, track, automation)?;
    let read = |reference: &Reference| here.read(reference);
    let settled = |expression: &Expression| expression.only_reads() && !set_before;
    let mut sends = !(message.expressions()).any(|expression| here.strands(expression));

    let typed = message.path.address();
    let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = typed;
    let (mut address, mut widest, mut rest) = (String::new(), String::new(), text.as_str());
    for expression in message.path.expressions() {
        let braced = format!("{{{}}}", expression.text());
        let (before, after) = rest.split_once(&braced)?;
        address.push_str(before);
        widest.push_str(before);
        let mut value = String::new();
        let mut longest = None;
        if !settled(expression) {
            value = braced;
        } else if (expression.write_to(&mut value, &Draw::default(), &read)).is_some() {
            let room = here.room_in_address(expression);
            // No address holds a number below 0.
            longest = room
                .and_then(|room| steady::longest(&room, value_face()))
                .map(|longest| longest.trim_start_matches('-').to_owned());
        } else {
            sends = false;
            value = braced;
        }
        address.push_str(&value);
        widest.push_str(longest.as_ref().unwrap_or(&value));
        rest = after;
    }
    address.push_str(rest);
    widest.push_str(rest);
    let changes = widest != address;
    let (mut piece, absolute) = own(
        "Event",
        &match typed {
            OscAddress::Absolute(_) => OscAddress::Absolute(address),
            OscAddress::Relative(_) => OscAddress::Relative(address),
        },
    );
    piece.widest = changes.then_some(widest);

    let mut arguments = Vec::new();
    for argument in &message.arguments {
        let (value, variable, shown, room) = match argument {
            MessageArgument::Expr(expression) => {
                let now = (settled(expression) && !here.strands(expression))
                    .then(|| expression.evaluate_with(&Draw::default(), &read));
                match now.flatten() {
                    Some(value) => {
                        let (from, shown, room) = here.reads(expression, &value);
                        (Value::Sent(value), Some(from), shown, room)
                    }
                    None => {
                        sends &= !settled(expression);
                        let drawn = Value::Drawn(expression.text().to_owned());
                        (drawn, None, None, Room::Own)
                    }
                }
            }
            constant => (Value::Sent(constant.value()?), None, None, Room::Own),
        };
        let tag = match &value {
            Value::Sent(value) => value.type_tag(),
            _ => "",
        };
        arguments.push(Argument {
            name: String::new(),
            tag: tag.into(),
            value,
            ink: ArgumentInk::Text,
            variable,
            shown,
            room,
        });
    }
    let level = PathLevel::Device(device.id);
    let line = Line {
        destinations: relative(absolute, || destinations(project, track, level, None)),
        piece: Some(piece),
        absolute,
        arguments,
        trigger: info.trigger.letter(),
        editable: false,
        subject: Some(subject),
        more_lines: block.lines.len() - 1,
    };
    Some((line, sends))
}

/// A Float as the slider, dial or number box of `field` writes it; None for a value that no control
/// writes as a number of its own.
pub(crate) fn as_shown(field: &FieldDef, sent: &OscArgument) -> Option<String> {
    use qtable_engine::model::Control;
    let numeric = matches!(
        field.control,
        Control::Slider | Control::Dial | Control::NumberBox
    );
    match sent {
        OscArgument::Float(value) if numeric && field.has_control() => {
            let format = crate::control::ValueFormat::field(field);
            Some(format.display(f64::from(*value)))
        }
        _ => None,
    }
}

/// The lane's own piece, bright, and whether it is absolute.
fn own(label: &'static str, path: &OscAddress) -> (Segment, bool) {
    let (OscAddress::Absolute(text) | OscAddress::Relative(text)) = path;
    (
        Segment::new(label, text.as_str(), Ownership::Own),
        matches!(path, OscAddress::Absolute(_)),
    )
}

/// No destinations for an absolute piece, which ignores every Path.
fn relative(absolute: bool, destinations: impl FnOnce() -> Vec<Destination>) -> Vec<Destination> {
    if absolute { Vec::new() } else { destinations() }
}

/// The Paths before a piece at `level`, per destination; `target_path` replaces the Surface's
/// Path where one hit resolves its variables.
fn destinations(
    project: &Project,
    track: TrackId,
    level: PathLevel,
    target_path: Option<&str>,
) -> Vec<Destination> {
    crate::path_context::paths(project, track, level)
        .into_iter()
        .map(|(destination, mut prefix)| {
            if let (Some(path), PathLevel::Device(_)) = (target_path, level)
                && let Some(last) = prefix
                    .last_mut()
                    .filter(|s| s.label == qtable_engine::model::SURFACE_NAME)
            {
                last.path = path.to_owned();
            }
            Destination {
                name: destination.name.clone(),
                active: destination.mixer.active,
                prefix,
            }
        })
        .collect()
}

/// An argument as the "Sends" line lists it, as message lanes list theirs: a String bare.
fn plain(argument: &OscArgument) -> String {
    match argument {
        OscArgument::String(value) => super::lane_model::shown(value).into_owned(),
        other => canonical_argument(other),
    }
}

#[cfg(test)]
pub(crate) mod tests;
