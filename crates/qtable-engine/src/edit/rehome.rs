//! Content that crosses tracks brings the definitions it plays (the design for Surface devices,
//! decision 10). An unresolved ref is adopted: it goes to the first event on the new track
//! with the same path and signature, or to a copy added to that track's first Surface. A ref
//! that resolves to an event with another path than the one it carries is adopted too: ids
//! are reused and every set numbers its devices from 1, so a ref alone can name another event.
//! Before either, a ref whose source Surface's definition a Surface on the new track also uses
//! re-points to that Surface, adding nothing (decided 2026-12-06): a clip copied between two
//! tracks that share a definition plays the same entry on the other track.
//!
//! An event a device answers for itself, with no Surface definition (`EventHost`), carries no
//! definition to adopt. Its lane stays wherever a device on the new track answers its ref with
//! the carried message (path, values and trigger: an owner that holds the whole message may
//! answer the same ref and path with other values); elsewhere its kind says what becomes of the lane (`EventHost::carry`), and by
//! default the lane and its hits go, counted in the report, as a Device On lane goes (decided
//! 2026-12-15). A kind whose event is a whole message (Triggers) answers instead that the lane
//! becomes one of the clip's own message lanes, holding the message the event sent from its old
//! track (its piece under the device's Path, and its values), and its hits that lane's; the report
//! counts each such lane as adopted.
use super::EditReport;
use crate::model::*;
use std::collections::BTreeMap;

/// A definition that travels with content from another track, keyed by its ref there, with the
/// current values its Surface held for it there.
#[derive(Clone, Debug, PartialEq)]
pub enum Carried {
    Event {
        from: EventRef,
        definition: EventDef,
        values: BTreeMap<FieldKey, CurrentValue>,
        /// The definition the source Surface used. It is trusted only with the entry: a Surface
        /// on the new track that uses a definition of this id must hold this entry under the same
        /// key, path and signature, since a copy may be pasted into another set, whose ids
        /// name other definitions.
        source: Option<DefinitionId>,
    },
    Parameter {
        from: ArgumentRef,
        definition: ParameterDef,
        values: BTreeMap<FieldKey, CurrentValue>,
        /// As for an event.
        source: Option<DefinitionId>,
    },
    /// A message lane as its clip held it, under that clip's key, for hits pasted without
    /// their lane. The clip they land in reuses a lane with the same message, or gains a copy
    /// under a fresh key: a key alone names a lane only in its own clip. A whole clip, or a
    /// pasted lane, carries its message lanes itself and needs none.
    Message(MessageLane),
    /// An event a device answers for itself, with no Surface definition (`EventHost`), keyed by
    /// its ref there: what it sends, which a device on the new track must answer the ref with
    /// for the lane to stay, and what its kind says the lane and its hits become on a track
    /// without that device (`EventHost::carry`).
    Own {
        from: EventRef,
        message: EventMessage,
        /// The event's address piece under its device's own Path, before the track's: where a
        /// message lane it becomes sends (`EventCarry::Message`).
        piece: OscAddress,
        device_path: Path,
        carry: EventCarry,
    },
}

impl Carried {
    /// The definitions `clip` plays on `track`, with their current values, to carry with a copy
    /// of it. An entry adopted as a new copy on another track keeps these values; one that
    /// reuses a matching entry there keeps that entry's own.
    pub fn from_clip(definitions: &Definitions, track: &Track, clip: &Clip) -> Vec<Carried> {
        let held = |device: &Device, key: &EntryKey| {
            device
                .surface_view(definitions)
                .and_then(|t| t.instance.values.entry(key))
                .unwrap_or_default()
        };
        clip.lane_refs()
            .into_iter()
            .filter_map(|from| {
                if let Some((device, definition)) = track.event_def(definitions, &from) {
                    return Some(Carried::Event {
                        definition: definition.clone(),
                        values: held(device, &from.key),
                        source: device.definition_id(),
                        from,
                    });
                }
                let (device, event) = track.event(definitions, &from)?;
                let host = DeviceHost::new(device, definitions);
                let carry = host.event_carry(&from.key)?;
                Some(Carried::Own {
                    message: event.message(),
                    device_path: host.path().unwrap_or(Path::EMPTY).clone(),
                    piece: host.event_piece(&from.key)?,
                    carry,
                    from,
                })
            })
            .chain(
                clip.lanes
                    .iter()
                    .filter_map(Lane::envelope)
                    .filter_map(|e| {
                        let (device, definition) =
                            track.argument_parameter(definitions, &e.target)?;
                        Some(Carried::Parameter {
                            from: e.target.clone(),
                            definition: definition.clone(),
                            values: held(device, &definition.key),
                            source: device.definition_id(),
                        })
                    }),
            )
            .chain(
                clip.lanes
                    .iter()
                    .filter_map(Lane::message)
                    .cloned()
                    .map(Carried::Message),
            )
            .collect()
    }

    /// The message lane carried under `key`, if any.
    pub(super) fn message<'a>(carried: &'a [Carried], key: &MessageKey) -> Option<&'a MessageLane> {
        carried.iter().find_map(|c| match c {
            Carried::Message(lane) if lane.key == *key => Some(lane),
            _ => None,
        })
    }
}

/// The key `lane`'s message plays under in `clip`: a lane there that holds the same message, or
/// else a copy of `lane` added under a fresh key. Nothing on any track is adopted for it.
pub(super) fn adopt_message(clip: &mut Clip, lane: &MessageLane) -> MessageKey {
    if let Some(found) = clip
        .lanes
        .iter()
        .filter_map(Lane::message)
        .find(|l| l.same_message(lane))
    {
        return found.key.clone();
    }
    let key = clip.fresh_message_key();
    let at = super::lane_list::message_insertion(clip);
    clip.lanes.insert(
        at,
        Lane::Message(MessageLane {
            key: key.clone(),
            ..lane.clone()
        }),
    );
    key
}

/// The message lane an event carried as `message` becomes, sending to `piece` (its address under
/// its old device's Path): a message lane holds its own values and sends bare when it has none,
/// so an event whose hits hold the values, or that sends a Nil or Impulse trigger, has none. Its
/// key is a stand-in: `adopt_message` gives it one of the clip's.
fn message_lane(
    message: &EventMessage,
    piece: &OscAddress,
    device_path: &Path,
) -> Option<MessageLane> {
    if let Some(block) = &message.block {
        return Some(MessageLane {
            key: MessageKey(String::new()),
            block: {
                let mut block = block.clone();
                for line in &mut block.lines {
                    if let MessageLine::Message(m) = line {
                        let address = match m.path.address() {
                            OscAddress::Absolute(address) => OscAddress::Absolute(address.clone()),
                            address => {
                                OscAddress::Relative(resolve_address(device_path.as_str(), address))
                            }
                        };
                        m.path = MessagePath::parse(address).ok()?;
                    }
                }
                block
            },
        });
    }
    let arguments: Vec<MessageArgument> = match &message.values {
        EventValues::OnHit(_) => return None,
        EventValues::OnEvent(arguments) => arguments.iter().cloned().map(Into::into).collect(),
        EventValues::OnLane(arguments) => arguments.clone(),
    };
    if arguments.is_empty() && message.trigger != TriggerEncoding::Bare {
        return None;
    }
    Some(MessageLane {
        key: MessageKey(String::new()),
        block: MessageBlock::single(MessagePath::parse(piece.clone()).ok()?, arguments),
    })
}

/// Hold `values` for the new entry `key` of Surface `device`, over the defaults it was seeded
/// with: an adopted copy keeps the values its source held.
fn keep_values(
    track: &mut Track,
    device: DeviceId,
    key: &EntryKey,
    values: &BTreeMap<FieldKey, CurrentValue>,
) {
    let Some(surface) = track.device_mut(device).and_then(Device::surface_mut) else {
        return;
    };
    for (field, value) in values {
        surface.values.set(key, field, value.clone());
    }
}

/// Rewrite every ref in `clip` that doesn't resolve on `track`, or resolves to another path
/// than its carried one, using the carried definitions. Hits of the refs kept conform to their
/// event's current signature, and the report counts those it converted. An unresolved ref
/// with no carried definition rejects the edit.
pub(crate) fn rehome_clip(
    project: &mut Project,
    track: TrackId,
    clip: &mut Clip,
    carried: &[Carried],
) -> Result<EditReport, ModelError> {
    let device = project.next_device_id();
    let (track, definitions) = project
        .track_and_definitions_mut(track)
        .ok_or_else(|| ModelError("unknown track".into()))?;
    let mut report = EditReport::default();
    let mut adopted: Vec<(EventRef, EventRef)> = Vec::new();
    let mut kept: Vec<(EventRef, Vec<FieldType>)> = Vec::new();
    let mut dropped: Vec<EventRef> = Vec::new();
    // Refs whose lane becomes a message lane of the clip's own, with the message it holds.
    let mut messaged: Vec<(EventRef, MessageLane)> = Vec::new();
    for reference in clip.lane_refs() {
        let carried_event = carried.iter().find_map(|c| match c {
            Carried::Event {
                from,
                definition,
                values,
                source,
            } if *from == reference => Some((definition, values, *source)),
            _ => None,
        });
        let own = carried.iter().find_map(|c| match c {
            Carried::Own {
                from,
                message,
                piece,
                carry,
                device_path,
            } if *from == reference => Some((message, piece, *carry, device_path)),
            _ => None,
        });
        // A ref carried as another kind's event is that event, whatever a Surface here holds
        // under the same ids (they repeat across sets).
        if own.is_none()
            && let Some((_, current)) = track.event_def(definitions, &reference)
            && carried_event.is_none_or(|(c, ..)| {
                c.path == current.path && c.trigger_encoding == current.trigger_encoding
            })
        {
            kept.push((reference, current.signature().collect()));
            continue;
        }
        // An event a device on this track answers for itself stays, if it is the one carried.
        // Its hits hold nothing of their own (`HitValues`), so they have nothing to conform.
        if carried_event.is_none()
            && track.event_def(definitions, &reference).is_none()
            && let Some((_, event)) = track.event(definitions, &reference)
            && own.is_none_or(|(message, ..)| message.is_sent_by(&event))
        {
            continue;
        }
        // Its device isn't here: its kind said what the lane becomes (decided 2026-12-15).
        if let Some((message, piece, carry, device_path)) = own {
            match carry {
                EventCarry::Drop => dropped.push(reference),
                EventCarry::Message => match message_lane(message, piece, device_path) {
                    Some(lane) => messaged.push((reference, lane)),
                    None => dropped.push(reference),
                },
            }
            continue;
        }
        let carried = carried_event;
        let (definition, values, source) = carried
            .ok_or_else(|| ModelError("the clip plays an event this track doesn't have".into()))?;
        if let Some((new, signature)) = shared_event(track, definitions, source, definition) {
            // Its hits conform to the entry as it stands, as on the track they came from.
            kept.push((reference.clone(), signature));
            adopted.push((reference, new));
            continue;
        }
        let new = match track.find_event_like(definitions, definition) {
            Some(new) => new,
            None => {
                let new = track.add_event(definitions, definition.clone(), || device);
                keep_values(track, new.device, &new.key, values);
                new
            }
        };
        adopted.push((reference, new));
    }
    if !dropped.is_empty() {
        let hits = clip.events.len();
        clip.lanes.retain(|lane| {
            lane.event()
                .is_none_or(|l| !dropped.contains(&l.definition))
        });
        clip.events
            .retain(|hit| hit.definition.event().is_none_or(|r| !dropped.contains(r)));
        report.removed(dropped.len(), hits - clip.events.len());
    }
    for (reference, lane) in &messaged {
        let key = adopt_message(clip, lane);
        clip.lanes
            .retain(|lane| lane.event().is_none_or(|l| l.definition != *reference));
        for hit in clip
            .events
            .iter_mut()
            .filter(|hit| hit.definition.event() == Some(reference))
        {
            hit.definition = HitRef::Message(key.clone());
        }
    }
    report.adopted_lanes += messaged.len();
    let renew = |reference: &mut EventRef| {
        if let Some((_, new)) = adopted.iter().find(|(old, _)| old == reference) {
            *reference = new.clone();
        }
    };
    clip.lanes
        .iter_mut()
        .filter_map(crate::model::Lane::event_mut)
        .for_each(|l| renew(&mut l.definition));
    report.adopted_lanes += adopted.len();
    for event in &mut clip.events {
        if let Some((_, signature)) = kept.iter().find(|(kept, _)| *kept == event.definition) {
            report.converted(usize::from(event.conform(signature)), signature);
        }
        if let Some(reference) = event.definition.event_mut() {
            renew(reference);
        }
    }
    // A pinned path-variable value stays only where the hit's Surface here declares the same key
    // and the value fits; elsewhere the hit follows that Surface.
    for event in clip.events.iter_mut().filter(|e| !e.variables.is_empty()) {
        let Some(reference) = event.definition.event() else {
            continue;
        };
        let dropped = match track.device(reference.device).and_then(Device::surface) {
            Some(surface) => surface.conform_pins(&mut event.variables),
            None => {
                event.variables.clear();
                true
            }
        };
        report.unpinned_hits += usize::from(dropped);
    }
    // A lane on a path variable stays only where its Surface is on this track and declares the
    // variable; its points then fit that variable's set. Elsewhere it goes, as a pin does: the
    // variable belongs to the Surface instance, which no definition carries. A Device On lane
    // likewise stays only where its device is on this track: the switch belongs to the device.
    let lanes = clip.lanes.len();
    clip.lanes.retain_mut(|lane| {
        let Lane::Envelope(envelope) = lane else {
            return true;
        };
        if envelope.target.parameter.0 == DEVICE_ON {
            let DeviceRef::Chain(device) = envelope.target.device;
            return track.device(device).is_some();
        }
        if envelope.target.parameter.0 != TARGET_PATH {
            return true;
        }
        let DeviceRef::Chain(device) = envelope.target.device;
        let key = VariableKey(envelope.target.field.0.clone());
        let Some(variable) = track
            .device(device)
            .and_then(Device::surface)
            .and_then(|t| t.variable(&key))
        else {
            return false;
        };
        super::envelopes::conform_variable_points(envelope, None, &variable.values, &mut report);
        true
    });
    report.removed_lanes += lanes - clip.lanes.len();
    for envelope in clip.lanes.iter_mut().filter_map(|l| match l {
        Lane::Envelope(e) => Some(e),
        _ => None,
    }) {
        // An argument a device answers for without holding a Surface definition (a parameter of a
        // kind with no definition) needs nothing carried: it resolves through the seam wherever
        // its device exists. Moved to a track without that device, the lane finds no source and
        // the edit is refused below, as an unresolved Surface lane is.
        if track
            .argument_parameter(definitions, &envelope.target)
            .is_none()
            && track.argument_info(definitions, &envelope.target).is_some()
        {
            continue;
        }
        let (source, values, shared) = match carried.iter().find_map(|c| match c {
            Carried::Parameter {
                from,
                definition,
                values,
                source,
            } if *from == envelope.target => Some((definition, values, *source)),
            _ => None,
        }) {
            Some((source, values, shared)) => (Some(source), Some(values), shared),
            None => (None, None, None),
        };
        if source.is_some_and(|p| p.field(&envelope.target.field).is_none()) {
            return Err(ModelError(
                "carried parameter is missing the automated argument".into(),
            ));
        }
        let current = parameter_definition(track, definitions, &envelope.target);
        if current.is_some_and(|p| source.is_none_or(|s| s.path == p.path))
            && track.argument_spec(definitions, &envelope.target).is_some()
        {
            let new = current.unwrap().field(&envelope.target.field).unwrap();
            let old = source.and_then(|p| p.field(&envelope.target.field));
            super::envelopes::conform_points(envelope, old, new, &mut report);
            continue;
        }
        let source = source.ok_or_else(|| {
            ModelError("the clip automates an argument this track doesn't have".into())
        })?;
        let found = shared_parameter(track, definitions, shared, source, &envelope.target.field)
            .or_else(|| {
                track.surfaces(definitions).find_map(|t| {
                    t.parameters()
                        .iter()
                        .find(|p| {
                            p.path == source.path && p.field(&envelope.target.field).is_some()
                        })
                        .map(|p| (t.id(), p.key.clone()))
                })
            });
        let (id, key) = found.unwrap_or_else(|| {
            let surface = track.first_surface_mut_or_insert(definitions, || device);
            let id = surface.id();
            let (instance, entries) = surface.into_split();
            let key = entries.fresh_key(&source.path);
            for field in &source.fields {
                instance.values.seed(&key, field);
            }
            entries.parameters.push(ParameterDef {
                key: key.clone(),
                ..source.clone()
            });
            if let Some(values) = values {
                keep_values(track, id, &key, values);
            }
            (id, key)
        });
        report.adopted_lanes += 1;
        let old = source.field(&envelope.target.field);
        envelope.target.device = DeviceRef::Chain(id);
        envelope.target.parameter = ParameterKey(key.0);
        let new = parameter_definition(track, definitions, &envelope.target)
            .unwrap()
            .field(&envelope.target.field)
            .unwrap();
        super::envelopes::conform_points(envelope, old, new, &mut report);
    }
    retain_unique_lanes(clip, &[], &[], &mut report);
    Ok(report)
}

/// The entry `carried` names on a Surface of `track` that uses definition `source`, the one its
/// source Surface used: the two tracks share that definition, so the ref re-points there and
/// nothing is added. The id alone isn't trusted: the entry there must have the carried key, path
/// and trigger encoding. Its arguments may have changed since the copy (as they may on the track
/// the clip came from), so it returns the entry's signature too, for the hits to conform to.
fn shared_event(
    track: &Track,
    definitions: &Definitions,
    source: Option<DefinitionId>,
    carried: &EventDef,
) -> Option<(EventRef, Vec<FieldType>)> {
    let source = source?;
    track
        .surfaces(definitions)
        .filter(|t| t.instance.definition == source)
        .find_map(|t| {
            let event = t.event(&carried.key)?;
            (event.path == carried.path && event.trigger_encoding == carried.trigger_encoding).then(
                || {
                    let reference = EventRef {
                        device: t.id(),
                        key: event.key.clone(),
                    };
                    (reference, event.signature().collect())
                },
            )
        })
}

/// `shared_event` for an automated parameter argument: the Surface that uses definition `source`
/// and holds the carried parameter under its key and path, with the automated argument.
fn shared_parameter(
    track: &Track,
    definitions: &Definitions,
    source: Option<DefinitionId>,
    carried: &ParameterDef,
    field: &FieldKey,
) -> Option<(DeviceId, EntryKey)> {
    let source = source?;
    track
        .surfaces(definitions)
        .filter(|t| t.instance.definition == source)
        .find_map(|t| {
            let parameter = t
                .definition
                .parameters
                .iter()
                .find(|p| p.key == carried.key)?;
            (parameter.path == carried.path && parameter.field(field).is_some())
                .then(|| (t.id(), parameter.key.clone()))
        })
}

/// One lane per event, message or argument. Coalesced event and message lanes retain distinct
/// hits; the first envelope wins. Existing destination content takes priority. A message lane
/// coalesces with one that holds the same message, whatever their keys; one whose key is
/// already taken by another message takes a fresh key, and its hits follow it.
pub(super) fn retain_unique_lanes(
    clip: &mut Clip,
    existing: &[Lane],
    existing_hits: &[Event],
    report: &mut EditReport,
) {
    let mut messages: Vec<MessageLane> =
        existing.iter().filter_map(Lane::message).cloned().collect();
    let mut keys: Vec<MessageKey> = messages
        .iter()
        .chain(clip.lanes.iter().filter_map(Lane::message))
        .map(|l| l.key.clone())
        .collect();
    // Each copied key's key in the result, where it changed.
    let mut renamed: Vec<(MessageKey, MessageKey)> = Vec::new();
    let mut coalesced_messages = Vec::new();
    let mut events: Vec<_> = existing
        .iter()
        .filter_map(Lane::event)
        .map(|l| l.definition.clone())
        .collect();
    let mut arguments: Vec<_> = existing
        .iter()
        .filter_map(Lane::envelope)
        .map(|e| e.target.clone())
        .collect();
    let mut coalesced_events = Vec::new();
    clip.lanes.retain_mut(|lane| {
        let duplicate = match lane {
            Lane::Events(l) => {
                let duplicate = events.contains(&l.definition);
                events.push(l.definition.clone());
                if duplicate {
                    coalesced_events.push(l.definition.clone());
                }
                duplicate
            }
            Lane::Message(l) => {
                if let Some(found) = messages.iter().find(|m| m.same_message(l)) {
                    renamed.push((l.key.clone(), found.key.clone()));
                    coalesced_messages.push(found.key.clone());
                    true
                } else {
                    if messages.iter().any(|m| m.key == l.key) {
                        let fresh = MessageKey::fresh(&keys);
                        keys.push(fresh.clone());
                        renamed.push((l.key.clone(), fresh.clone()));
                        l.key = fresh;
                    }
                    messages.push(l.clone());
                    false
                }
            }
            Lane::Envelope(e) => {
                let duplicate = arguments.contains(&e.target);
                arguments.push(e.target.clone());
                if duplicate {
                    report.removed_points += e.points.len();
                }
                duplicate
            }
        };
        report.removed_lanes += usize::from(duplicate);
        !duplicate
    });
    for hit in &mut clip.events {
        if let HitRef::Message(key) = &mut hit.definition
            && let Some((_, new)) = renamed.iter().find(|(old, _)| old == key)
        {
            *key = new.clone();
        }
    }
    // Compare after adoption/conformance, when distinct source refs may name the
    // same destination event. Preserve existing hits, even deliberate repeats.
    if !coalesced_events.is_empty() || !coalesced_messages.is_empty() {
        let mut kept = existing_hits.to_vec();
        clip.events.retain(|hit| {
            let coalesced = match &hit.definition {
                HitRef::Event(r) => coalesced_events.contains(r),
                HitRef::Message(key) => coalesced_messages.contains(key),
            };
            if !coalesced {
                return true;
            }
            if kept.contains(hit) {
                report.removed_hits += 1;
                false
            } else {
                kept.push(hit.clone());
                true
            }
        });
    }
    if report.removed_lanes + report.removed_hits > 0 {
        report.removed_in_clips = 1;
    }
}

fn parameter_definition<'a>(
    track: &'a Track,
    definitions: &'a Definitions,
    target: &ArgumentRef,
) -> Option<&'a ParameterDef> {
    Some(track.argument_parameter(definitions, target)?.1)
}
