//! Track and project access to Target events.
use super::*;
use std::borrow::Cow;

impl Track {
    pub fn event_def<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
    ) -> Option<(&'a Device, &'a EventDef)> {
        let device = self.device(reference.device)?;
        device
            .target_view(definitions)?
            .event(&reference.key)
            .map(|event| (device, event))
    }

    /// The event's definition, for writing. It is the definition's, so a change shows on every
    /// Target that uses it; only the definition is copied, never the track.
    pub fn event_def_mut<'a>(
        &self,
        definitions: &'a mut Definitions,
        reference: &EventRef,
    ) -> Option<&'a mut EventDef> {
        let id = self.device(reference.device)?.definition_id()?;
        definitions
            .get_mut(id)?
            .events
            .iter_mut()
            .find(|event| event.key == reference.key)
    }

    /// The event's label in lane labels, Info lines and the Target face: its display name,
    /// with `abs ` before an unnamed absolute path that another event also shows, then its
    /// signature (` (i f)`) when another event on the track still reads the same. Computed,
    /// never stored, so it follows every name and path edit. Empty for a ref that doesn't resolve.
    pub fn event_label<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
    ) -> Cow<'a, str> {
        let Some((_, event)) = self.event_def(definitions, reference) else {
            return Cow::Borrowed("");
        };
        let events: Vec<&EventDef> = self.targets(definitions).flat_map(|t| t.events()).collect();
        let shows_absolute =
            |e: &EventDef| e.name.is_empty() && matches!(e.path, OscAddress::Absolute(_));
        let marked = |e: &'a EventDef| -> Cow<'a, str> {
            let shown = e.display_name();
            if shows_absolute(e)
                && events
                    .iter()
                    .any(|o| !shows_absolute(o) && o.display_name() == shown)
            {
                Cow::Owned(format!("abs {shown}"))
            } else {
                Cow::Borrowed(shown)
            }
        };
        let label = marked(event);
        if events
            .iter()
            .any(|o| !std::ptr::eq(*o, event) && marked(o) == label)
        {
            Cow::Owned(format!("{label} ({})", event.signature_text()))
        } else {
            label
        }
    }

    /// How many lanes, declared or derived, play this event, and in how many clips.
    pub fn event_uses(&self, reference: &EventRef) -> (usize, usize) {
        self.slots
            .iter()
            .filter_map(|slot| slot.clip.as_ref())
            .map(|clip| clip.lane_refs().iter().filter(|r| *r == reference).count())
            .filter(|lanes| *lanes > 0)
            .fold((0, 0), |(lanes, clips), found| (lanes + found, clips + 1))
    }

    pub fn find_event(&self, definitions: &Definitions, path: &OscAddress) -> Option<EventRef> {
        self.targets(definitions).find_map(|target| {
            target
                .events()
                .iter()
                .find(|event| &event.path == path)
                .map(|event| EventRef {
                    device: target.id(),
                    key: event.key.clone(),
                })
        })
    }

    pub fn find_event_like(
        &self,
        definitions: &Definitions,
        definition: &EventDef,
    ) -> Option<EventRef> {
        self.targets(definitions).find_map(|target| {
            target
                .events()
                .iter()
                .find(|event| {
                    event.path == definition.path
                        && event.signature().eq(definition.signature())
                        && event.trigger_encoding == definition.trigger_encoding
                })
                .map(|event| EventRef {
                    device: target.id(),
                    key: event.key.clone(),
                })
        })
    }

    /// The chain's first Target, adding one with a fresh, empty definition of its own when the
    /// chain has none.
    pub fn first_target_mut_or_insert<'a>(
        &'a mut self,
        definitions: &'a mut Definitions,
        id: impl FnOnce() -> DeviceId,
    ) -> TargetViewMut<'a> {
        let index = match self.devices.iter().position(Device::is_target) {
            Some(index) => index,
            None => {
                let index = self.insert_index(DeviceCategory::Target, None);
                let device = NewDevice::Target.build(id(), definitions);
                self.devices.insert(index, device);
                index
            }
        };
        self.devices[index]
            .target_view_mut(definitions)
            .expect("a Target whose definition is in the registry")
    }

    pub fn ensure_event(
        &mut self,
        definitions: &mut Definitions,
        path: OscAddress,
        signature: &[FieldType],
        id: impl FnOnce() -> DeviceId,
    ) -> EventRef {
        let definition = EventDef {
            key: EntryKey(String::new()),
            name: String::new(),
            path,
            fields: signature
                .iter()
                .enumerate()
                .map(|(i, kind)| FieldDef::new(FieldKey(format!("f{}", i + 1)), *kind, false))
                .collect(),
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        };
        if let Some(reference) = self.find_event_like(definitions, &definition) {
            return reference;
        }
        self.add_event(definitions, definition, id)
    }

    /// Copy a definition under a fresh key in the first Target, creating it when needed, and seed
    /// that Target's current values for it. Always adds an event, even when a matching path and
    /// signature already exist.
    pub fn add_event(
        &mut self,
        definitions: &mut Definitions,
        definition: EventDef,
        id: impl FnOnce() -> DeviceId,
    ) -> EventRef {
        let target = self.first_target_mut_or_insert(definitions, id);
        let device = target.id();
        let (instance, entries) = target.into_split();
        let key = entries.fresh_key(&definition.path);
        let event = EventDef {
            key: key.clone(),
            ..definition
        };
        for field in &event.fields {
            instance.values.seed(&key, field);
        }
        entries.events.push(event);
        EventRef { device, key }
    }
}

impl Track {
    /// A hit of the event at `path` whose signature is the arguments' types, creating that
    /// event (`ensure_event`) when the chain has none. Fixtures and tools build clips this way.
    pub fn hit(
        &mut self,
        definitions: &mut Definitions,
        position: BeatTime,
        path: OscAddress,
        arguments: Vec<OscArgument>,
        id: impl FnOnce() -> DeviceId,
    ) -> Event {
        let signature: Vec<_> = arguments.iter().map(FieldType::of).collect();
        Event {
            position,
            definition: self.ensure_event(definitions, path, &signature, id).into(),
            arguments,
            variables: Default::default(),
        }
    }
}

impl Project {
    /// A track (of any kind) for writing, beside the registry, for an edit that adds a Target
    /// or an event. Takes mutable access to that one track only.
    pub fn track_and_definitions_mut(
        &mut self,
        id: TrackId,
    ) -> Option<(&mut Track, &mut Definitions)> {
        let Project {
            tracks,
            outputs,
            main,
            definitions,
            ..
        } = self;
        let track = tracks
            .iter_mut()
            .chain(outputs.iter_mut())
            .chain([main])
            .find(|track| track.id == id)?;
        Some((track, definitions))
    }

    /// The event a ref names on a track, with its device.
    pub fn event_def(&self, track: TrackId, reference: &EventRef) -> Option<(&Device, &EventDef)> {
        self.track(track)?.event_def(&self.definitions, reference)
    }

    /// `event_def`, for writing the entry (in the definition, so every Target that uses it sees
    /// the change).
    pub fn event_def_mut(&mut self, track: TrackId, reference: &EventRef) -> Option<&mut EventDef> {
        let (track, definitions) = self.track_and_definitions_mut(track)?;
        track.event_def_mut(definitions, reference)
    }

    /// How many lanes play the entry `reference` names through the other Targets that share its
    /// definition, on any track. Renaming that entry changes it for all of them, so a lane edit
    /// that would rename it in place counts these too.
    pub fn event_uses_elsewhere(&self, track: TrackId, reference: &EventRef) -> usize {
        let Some(id) = self
            .device(reference.device)
            .and_then(|(_, device)| device.definition_id())
        else {
            return 0;
        };
        self.users_of(id)
            .into_iter()
            .filter(|&(t, d)| (t, d) != (track, reference.device))
            .filter_map(|(t, device)| {
                let shared = EventRef {
                    device,
                    key: reference.key.clone(),
                };
                Some(self.track(t)?.event_uses(&shared).0)
            })
            .sum()
    }

    /// Device-relative path; packet routing adds the destination and track paths.
    pub fn event_path(&self, track: TrackId, reference: &EventRef) -> Option<OscAddress> {
        self.event_send(track, reference).map(|(path, _)| path)
    }

    /// `event_path`, with how a hit of the event goes on the wire when it holds no arguments.
    pub fn event_send(
        &self,
        track: TrackId,
        reference: &EventRef,
    ) -> Option<(OscAddress, TriggerEncoding)> {
        self.event_send_pinned(track, reference, &NO_PINS)
    }

    /// `event_send` for a hit: its path variables at the values it pins, else the Target's.
    pub fn hit_send(&self, track: TrackId, hit: &Event) -> Option<(OscAddress, TriggerEncoding)> {
        self.event_send_pinned(track, hit.definition.event()?, &hit.variables)
    }

    /// `event_send` with each path variable at the value `pins` holds, else the Target's.
    pub fn event_send_pinned(
        &self,
        track: TrackId,
        reference: &EventRef,
        pins: &PathValues,
    ) -> Option<(OscAddress, TriggerEncoding)> {
        self.event_send_following(track, reference, pins)
            .map(|(path, trigger, _)| (path, trigger))
    }

    /// `event_send_pinned`, and whether the send takes any path variable from the Target, so
    /// playback samples it when the hit is sent (`TargetView::follows`).
    pub(crate) fn event_send_following(
        &self,
        track: TrackId,
        reference: &EventRef,
        pins: &PathValues,
    ) -> Option<(OscAddress, TriggerEncoding, bool)> {
        // Device On is sampled when the hit is sent (`scheduler::switch`), not here: an envelope
        // may switch the device between planning and sending.
        let (device, definition) = self.event_def(track, reference)?;
        let target = device.target_view(&self.definitions)?;
        let path = target.piece_for(&definition.path, pins);
        let follows = target.follows(&definition.path, pins);
        Some((path, definition.trigger_encoding, follows))
    }

    /// `Track::hit` with a fresh project-wide device id; None for an unknown track.
    pub fn hit(
        &mut self,
        track: TrackId,
        position: BeatTime,
        path: OscAddress,
        arguments: Vec<OscArgument>,
    ) -> Option<Event> {
        let id = self.next_device_id();
        let (track, definitions) = self.track_and_definitions_mut(track)?;
        Some(track.hit(definitions, position, path, arguments, || id))
    }

    /// `Track::ensure_event` with a fresh project-wide device id; None for an unknown track.
    pub fn ensure_event(
        &mut self,
        track: TrackId,
        path: OscAddress,
        signature: &[FieldType],
    ) -> Option<EventRef> {
        let id = self.next_device_id();
        let (track, definitions) = self.track_and_definitions_mut(track)?;
        Some(track.ensure_event(definitions, path, signature, || id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_copies_metadata_under_fresh_keys_while_ensuring_reuses() {
        let mut track = Track::new(TrackId(1), "T", 0);
        let defs = &mut Definitions::default();
        let definition = EventDef {
            key: EntryKey("old-key".into()),
            name: "Cue".into(),
            path: OscAddress::Absolute("/cue".into()),
            fields: vec![FieldDef {
                name: "count".into(),
                ..FieldDef::new(FieldKey("f1".into()), FieldType::Int, false)
            }],
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        };
        let first = track.add_event(defs, definition.clone(), || DeviceId(7));
        let second = track.add_event(defs, definition.clone(), || panic!("Target already exists"));
        assert_eq!(first.key.0, "cue");
        assert_eq!(second.key.0, "cue-2");
        assert_eq!(first.device, DeviceId(7));
        assert_eq!(second.device, first.device);
        assert_eq!(track.devices.len(), 1);
        for reference in [&first, &second] {
            let (_, copied) = track.event_def(defs, reference).unwrap();
            assert_eq!(
                *copied,
                EventDef {
                    key: reference.key.clone(),
                    ..definition.clone()
                }
            );
        }
        assert_eq!(
            track.ensure_event(defs, definition.path, &[FieldType::Int], || panic!(
                "must reuse"
            )),
            first
        );
        track.event_def_mut(defs, &second).unwrap().name = "Other cue".into();
        assert_eq!(track.event_def(defs, &first).unwrap().1.name, "Cue");
        assert_eq!(track.event_def(defs, &second).unwrap().1.name, "Other cue");
        assert!(
            track
                .event_def_mut(
                    defs,
                    &EventRef {
                        device: DeviceId(8),
                        key: first.key.clone()
                    }
                )
                .is_none()
        );
        assert!(
            track
                .event_def_mut(
                    defs,
                    &EventRef {
                        device: first.device,
                        key: EntryKey("missing".into())
                    }
                )
                .is_none()
        );
    }
}
