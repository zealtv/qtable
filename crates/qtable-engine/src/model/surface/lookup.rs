//! Track and project access to Surface events.
use super::*;

impl Track {
    pub fn event_def<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
    ) -> Option<(&'a Device, &'a EventDef)> {
        let device = self.device(reference.device)?;
        device
            .surface_view(definitions)?
            .event(&reference.key)
            .map(|event| (device, event))
    }

    /// The event's definition, for writing. It is the definition's, so a change shows on every
    /// Surface that uses it; only the definition is copied, never the track.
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
        self.surfaces(definitions).find_map(|surface| {
            surface
                .events()
                .iter()
                .find(|event| &event.path == path)
                .map(|event| EventRef {
                    device: surface.id(),
                    key: event.key.clone(),
                })
        })
    }

    pub fn find_event_like(
        &self,
        definitions: &Definitions,
        definition: &EventDef,
    ) -> Option<EventRef> {
        self.surfaces(definitions).find_map(|surface| {
            surface
                .events()
                .iter()
                .find(|event| {
                    event.path == definition.path
                        && event.signature().eq(definition.signature())
                        && event.trigger_encoding == definition.trigger_encoding
                })
                .map(|event| EventRef {
                    device: surface.id(),
                    key: event.key.clone(),
                })
        })
    }

    /// The chain's first Surface, adding one with a fresh, empty definition of its own when the
    /// chain has none.
    pub fn first_surface_mut_or_insert<'a>(
        &'a mut self,
        definitions: &'a mut Definitions,
        id: impl FnOnce() -> DeviceId,
    ) -> SurfaceViewMut<'a> {
        let index = match self.devices.iter().position(Device::is_surface) {
            Some(index) => index,
            None => {
                let index = self.default_index(DeviceRole::Source);
                let device = NewDevice::Surface.build(id(), definitions);
                self.devices.insert(index, device);
                index
            }
        };
        self.devices[index]
            .surface_view_mut(definitions)
            .expect("a Surface whose definition is in the registry")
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

    /// Copy a definition under a fresh key in the first Surface, creating it when needed, and seed
    /// that Surface's current values for it. Always adds an event, even when a matching path and
    /// signature already exist.
    pub fn add_event(
        &mut self,
        definitions: &mut Definitions,
        definition: EventDef,
        id: impl FnOnce() -> DeviceId,
    ) -> EventRef {
        let surface = self.first_surface_mut_or_insert(definitions, id);
        let device = surface.id();
        let (instance, entries) = surface.into_split();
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
            chance: Chance::ALWAYS,
        }
    }
}

impl Project {
    /// A track (of any kind) for writing, beside the registry, for an edit that adds a Surface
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

    /// `event_def`, for writing the entry (in the definition, so every Surface that uses it sees
    /// the change).
    pub fn event_def_mut(&mut self, track: TrackId, reference: &EventRef) -> Option<&mut EventDef> {
        let (track, definitions) = self.track_and_definitions_mut(track)?;
        track.event_def_mut(definitions, reference)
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

    /// `event_send` for a hit: its path variables at the values it pins, else the Surface's.
    pub fn hit_send(&self, track: TrackId, hit: &Event) -> Option<(OscAddress, TriggerEncoding)> {
        self.event_send_pinned(track, hit.definition.event()?, &hit.variables)
    }

    /// `event_send` with each path variable at the value `pins` holds, else the Surface's: the
    /// piece and trigger of `Track::event_message`, the one answer playback sends by.
    pub fn event_send_pinned(
        &self,
        track: TrackId,
        reference: &EventRef,
        pins: &PathValues,
    ) -> Option<(OscAddress, TriggerEncoding)> {
        let send = self.track(track)?.event_message(
            &self.definitions,
            reference,
            pins,
            Draw::default,
            &no_references,
        )?;
        Some((send.piece.into_owned(), send.trigger))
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
        let second = track.add_event(defs, definition.clone(), || {
            panic!("Surface already exists")
        });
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
