//! The clip editor's message line (design of 2026-12-14): what the selected lane sends,
//! composed as playback composes it. One function from the editor's selection to a `Line`: the
//! address as path segments in their ink (older Paths dim, the parent piece mid, the lane's own
//! piece bright), then the arguments (name, type tag, value, mixed or enveloped), and whether the
//! line is the editable Message field or a read-out. `readout` draws a read-out line in any
//! row: the Message row on Events and Overview draws it in place of the field, and the end of
//! the Envelopes chooser row places the same piece for the chosen argument (`of_chosen`). The
//! Info View lists the line per destination with a "Sends" line.
//!
//! The composition reuses what playback and the path fields already use: `path_context::paths`
//! for the Paths, `TargetView::resolved_path` and `hit_path::sounding_pins` for one hit's path
//! variables, `ParameterInfo::sent_argument` for a parameter's values. A lane that holds hits has
//! one builder whichever owns its message, a clip's message lane or a device's event: the owner
//! says where the values live (`HitValues`), as playback asks it (`Track::hit_message`), and only
//! a Target adds path variables and current values. A parameter sends every
//! argument in its definition's order, the enveloped one among them (checked against the packet
//! in this module's tests, 2026-12-14).

use super::event_editor::{ClipKey, State, lanes::Identity};
use super::lane_view::{Choice, EditorTab};
use crate::control::SizeRole;
use crate::control::path_field::{Ownership, Segment};
use crate::control::path_readout::{Ink, PathReadout, Short};
use crate::control::widgets::ControlMessage;
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, Controls, DraftKey};
use crate::info::{Id, Subject};
use qtable_engine::model::{
    ArgumentRef, Clip, DeviceRef, Event, FieldDef, FieldType, HitRef, HitValues, MessageArgument,
    OscAddress, OscArgument, PathLevel, Project, TargetView, TrackId, TriggerEncoding,
    canonical_argument, resolve_address,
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
    /// Output, groups and track dim, then the parent piece mid (a Target's Path, or the track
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
}

/// How an argument reads beside the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgumentInk {
    /// A hit's own value, or a message lane's.
    Text,
    /// A header's argument name, or a parameter's argument at the Target's current value beside
    /// the one an envelope drives.
    Dim,
    /// The argument the envelope drives, at the selected points' value.
    Enveloped,
    /// The argument the envelope drives, by name while no point is selected: automation red.
    Automation,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Argument {
    /// As the hit row and the Target face name it; empty for a message lane's values.
    pub(crate) name: String,
    /// The OSC type tag it goes out with (`i`, `f`, `s`, `T`, `F`); differing tags of mixed
    /// values joined with `/`.
    pub(crate) tag: String,
    pub(crate) value: Value,
    pub(crate) ink: ArgumentInk,
}

/// What `Argument::text` shows for values that differ, as the Path group does.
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
        }
    }

    /// As the Info View's "Sends" line lists it: the name then the plain value, as message lanes
    /// list theirs (the tags already say the types).
    fn sends(&self) -> String {
        let value = match &self.value {
            Value::Sent(argument) => Some(plain(argument)),
            Value::Mixed => Some(MIXED.to_owned()),
            Value::Unset => None,
            Value::Drawn(text) => Some(super::lane_model::shown(text.trim()).into_owned()),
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
pub(crate) struct Address {
    /// The destination's name, or None for an absolute address, which ignores every Path.
    pub(crate) destination: Option<String>,
    pub(crate) active: bool,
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
}

impl Line {
    /// The address as the line draws it: the first destination's Paths, then the piece.
    pub(crate) fn segments(&self) -> Vec<Segment> {
        let prefix = self
            .destinations
            .first()
            .map(|d| d.prefix.clone())
            .unwrap_or_default();
        prefix.into_iter().chain(self.piece.clone()).collect()
    }

    /// The address at the first destination (the line's), resolved as playback resolves it.
    /// The tests check it against the entry's addresses; the drawn line uses `segments`.
    #[cfg(test)]
    pub(crate) fn address(&self) -> String {
        let prefix = self
            .destinations
            .first()
            .map_or(&[][..], |d| d.prefix.as_slice());
        self.resolve(prefix)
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
    pub(crate) fn addresses(&self) -> Vec<Address> {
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
                active: true,
                address: self.resolve(&[]),
                breakdown: format!("{} (Absolute)", breakdown(&piece)),
            }];
        }
        self.destinations
            .iter()
            .map(|d| {
                let segments: Vec<_> = d.prefix.iter().cloned().chain(self.piece.clone()).collect();
                Address {
                    destination: Some(d.name.clone()),
                    active: d.active,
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

    /// The whole line as text: the address at the first destination, then the arguments.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        let arguments = self.arguments_text();
        let address = self.address();
        if arguments.is_empty() {
            address
        } else {
            format!("{address} {arguments}")
        }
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
    let values = line
        .arguments
        .iter()
        .map(|argument| {
            let ink = match argument.ink {
                ArgumentInk::Text | ArgumentInk::Enveloped => Ink::Value,
                ArgumentInk::Dim => Ink::Dim,
                ArgumentInk::Automation => Ink::Automation,
            };
            (argument.text().into_owned(), ink)
        })
        .collect();
    controls.path_readout(
        Control::new(
            ControlId::action(
                View::Clip,
                "message line",
                ControlOwner::ClipSlot(track, slot),
            ),
            Id::MessageLine,
            PathReadout {
                address: line.segments(),
                values,
                more: line.more(),
                short,
                subject: line.subject.clone(),
            },
        )
        .role(match short {
            Short::Cut => SizeRole::Fill,
            Short::GiveWay => SizeRole::Content,
        }),
    )
}

/// What the editor's selection names, for the line.
#[derive(Debug, PartialEq)]
enum Selected {
    Nothing,
    One(Identity, Vec<usize>),
    Several,
}

/// The selection in the clip at `key`, as the Message field reads it (`State::message_for`): the
/// one picked hit's or point's lane, else the content selection's one lane with the items on it,
/// else the one selected header with its selected point; more than one lane is several.
fn selected(state: &State, key: ClipKey, clip: &Clip) -> Selected {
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
                    Identity::Envelope(target) => content
                        .points
                        .iter()
                        .filter(|(t, _)| t == target)
                        .map(|(_, i)| *i)
                        .collect(),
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
            let point = match lane {
                Identity::Envelope(target) => state
                    .point
                    .as_ref()
                    .filter(|p| p.lane.key == key && p.lane.target == *target)
                    .map(|p| p.index),
                _ => None,
            };
            Selected::One(lane.clone(), point.into_iter().collect())
        }
        Some(_) => Selected::Several,
    }
}

/// The message line for the editor's selection in the clip at `key`: the Message field while
/// nothing or a message lane is selected, a read-out for a Target event or envelope lane, its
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
        Selected::One(lane, items) => of_source(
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
    let items = match state.content.as_ref().filter(|s| s.key == key) {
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
    };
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
/// it, or for an envelope whose parameter sends nothing itself (Device On, a path variable, a
/// generator's shape).
pub(crate) fn of_source(project: &Project, source: &Source) -> Option<Line> {
    let clip = project.clip(source.track, source.slot)?;
    match &source.lane {
        Identity::Message(key) => hits(project, source, clip, &HitRef::Message(key.clone())),
        Identity::Event(reference) => {
            hits(project, source, clip, &HitRef::Event(reference.clone()))
        }
        Identity::Envelope(target) => envelope(project, source, clip, target),
    }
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
    /// The Target whose path variables one hit resolves and whose current values a header shows:
    /// the Target's own answer, which no other owner has.
    target: Option<TargetView<'a>>,
    /// A message lane is the Message field; a device's event reads out.
    editable: bool,
    subject: Subject,
}

/// The line of a lane that holds hits, whichever owns its message (a clip's message lane or a
/// device's event); None while its owner no longer answers for it.
fn hits(project: &Project, source: &Source, clip: &Clip, lane: &HitRef) -> Option<Line> {
    let track = source.track;
    let owner = match lane {
        HitRef::Message(key) => {
            let message = clip
                .lanes
                .iter()
                .filter_map(|l| l.message())
                .find(|m| m.key == *key)?;
            // What `MessageLane::hit_message` sends, as typed: an expression stays unevaluated.
            Owner {
                label: "Message",
                path: message.path.address(),
                values: HitValues::OnLane(&message.arguments),
                trigger: TriggerEncoding::Bare,
                level: PathLevel::Under,
                target: None,
                editable: true,
                subject: Subject::Message {
                    track,
                    slot: source.slot,
                    key: key.clone(),
                },
            }
        }
        HitRef::Event(event) => {
            let (device, info) = project.event(track, event)?;
            Owner {
                label: "Event",
                path: info.path,
                values: info.values,
                trigger: info.trigger,
                level: PathLevel::Device(device.id),
                target: device.target_view(&project.definitions),
                editable: false,
                subject: Subject::Line(source.clone()),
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
    let resolved = match (selected.as_slice(), &owner.target) {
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
                tag: tag(argument).into(),
                value: Value::Sent(argument.clone()),
                ink: ArgumentInk::Text,
            })
            .collect(),
        // A message lane's: constant values as sent, an expression as typed.
        HitValues::OnLane(arguments) => arguments
            .iter()
            .map(|argument| match argument {
                // An expression's value is drawn at each send: the line shows it as typed, with
                // the type it was fixed to when typed.
                MessageArgument::Expr(expression) => Argument {
                    name: String::new(),
                    tag: field_tag(expression.field_type()).into(),
                    value: Value::Drawn(expression.text().to_owned()),
                    ink: ArgumentInk::Text,
                },
                constant => {
                    let value = constant.value().expect("a value argument has a value");
                    Argument {
                        name: String::new(),
                        tag: tag(&value).into(),
                        value: Value::Sent(value),
                        ink: ArgumentInk::Text,
                    }
                }
            })
            .collect(),
        HitValues::OnHit(fields) if selected.is_empty() => fields
            .iter()
            .enumerate()
            .map(|(position, field)| Argument {
                name: field.display_name(position).into_owned(),
                tag: tag(&match (&owner.target, lane) {
                    (Some(target), HitRef::Event(event)) => {
                        target.current_argument(&event.key, field)
                    }
                    _ => field.default.clone(),
                })
                .into(),
                value: Value::Unset,
                ink: ArgumentInk::Dim,
            })
            .collect(),
        HitValues::OnHit(fields) => hit_arguments(fields, &selected),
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
        subject: Some(owner.subject),
    })
}

/// The hits' arguments by position: each hit's own values, `mixed` where they differ. Named as
/// the hit row names them.
fn hit_arguments(fields: &[FieldDef], hits: &[&Event]) -> Vec<Argument> {
    let count = hits.iter().map(|h| h.arguments.len()).max().unwrap_or(0);
    (0..count)
        .map(|position| {
            let values: Vec<Option<&OscArgument>> =
                hits.iter().map(|h| h.arguments.get(position)).collect();
            let value = match values.first() {
                Some(Some(first)) if values.iter().all(|v| *v == Some(*first)) => {
                    Value::Sent((*first).clone())
                }
                _ => Value::Mixed,
            };
            let mut tags: Vec<&str> = Vec::new();
            for found in values.into_iter().flatten() {
                if !tags.contains(&tag(found)) {
                    tags.push(tag(found));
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
    // A Target's parameter reads as its Paths, the Target Path (mid) and its own path; another
    // kind's piece comes whole, after the track's Paths.
    let (level, path) = match owner
        .device(device)
        .and_then(|d| d.target_view(&project.definitions))
        .and_then(|view| view.parameter(&target.parameter))
    {
        Some(definition) => (PathLevel::Device(device), definition.path.clone()),
        None => (PathLevel::Under, piece),
    };
    let (piece, absolute) = own("Param", &path);
    let points = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .find(|e| e.target == *target)
        .map_or(&[][..], |e| e.points.as_slice());
    let chosen: Vec<f64> = source
        .items
        .iter()
        .filter_map(|&i| points.get(i))
        .map(|p| p.value)
        .collect();
    let several = parameter.fields.len() > 1;
    let arguments = parameter
        .fields
        .iter()
        .map(|field| {
            // A one-argument parameter's argument goes by the parameter's name, as its lane does.
            let name = if several {
                field.name.to_string()
            } else {
                parameter.name.to_string()
            };
            let current = parameter.sent_argument(field, field.value);
            let fallback = || match &current {
                Some(argument) => tag(argument).to_owned(),
                None => field.value_type.letter().to_string(),
            };
            if *field.key != target.field {
                return Argument {
                    name,
                    tag: fallback(),
                    value: current.clone().map_or(Value::Unset, Value::Sent),
                    ink: ArgumentInk::Dim,
                };
            }
            let sent: Vec<Option<OscArgument>> = chosen
                .iter()
                .map(|&v| parameter.sent_argument(field, v))
                .collect();
            let (value, ink) = match sent.first() {
                None => (Value::Unset, ArgumentInk::Automation),
                Some(Some(first)) if sent.iter().all(|s| s.as_ref() == Some(first)) => {
                    (Value::Sent(first.clone()), ArgumentInk::Enveloped)
                }
                Some(_) => (Value::Mixed, ArgumentInk::Enveloped),
            };
            let tag = match &value {
                Value::Sent(argument) => tag(argument).to_owned(),
                _ => fallback(),
            };
            Argument {
                name,
                tag,
                value,
                ink,
            }
        })
        .collect();
    Some(Line {
        destinations: relative(absolute, || destinations(project, track, level, None)),
        piece: Some(piece),
        absolute,
        arguments,
        trigger: None,
        editable: false,
        subject: Some(Subject::Line(source.clone())),
    })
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

/// The Paths before a piece at `level`, per destination; `target_path` replaces the Target's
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
                && let Some(last) = prefix.last_mut().filter(|s| s.label == "Target")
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

/// The OSC type tag of a value of `field` (a Bool's is `T`).
fn field_tag(field: FieldType) -> &'static str {
    match field {
        FieldType::Int => "i",
        FieldType::Float => "f",
        FieldType::String => "s",
        FieldType::Bool => "T",
    }
}

/// An argument's OSC type tag.
fn tag(argument: &OscArgument) -> &'static str {
    match argument {
        OscArgument::Int(_) => "i",
        OscArgument::Float(_) => "f",
        OscArgument::String(_) => "s",
        OscArgument::Bool(true) => "T",
        OscArgument::Bool(false) => "F",
    }
}

/// An argument as the "Sends" line lists it, as message lanes list theirs.
fn plain(argument: &OscArgument) -> String {
    match argument {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => format!("{value:?}"),
        OscArgument::String(value) => super::lane_model::shown(value).into_owned(),
        OscArgument::Bool(value) => value.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
