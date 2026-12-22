use super::*;

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn parameter(value_type: FieldType) -> ParameterDef {
    ParameterDef {
        key: EntryKey("level".into()),
        name: "Level".into(),
        path: relative("/level"),
        fields: vec![FieldDef {
            name: "Level".into(),
            ..FieldDef::new(FieldKey("f1".into()), value_type, true)
        }],
        send_mode: SendMode::EveryFrame,
        description: String::new(),
        source: None,
    }
}

fn event(key: &str, path: &str) -> EventDef {
    EventDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path: relative(path),
        fields: Vec::new(),
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    }
}

#[test]
fn ids_and_lookups_cover_every_track_kind() {
    let mut project = Project::default();
    assert_eq!(project.next_device_id(), DeviceId(1));
    project
        .tracks
        .push(Track::new_group(TrackId(1), "Group", 0));
    project.tracks.push(Track::new(TrackId(2), "Track", 0));
    project.tracks[1].group = Some(TrackId(1));
    project
        .outputs
        .push(Track::new_output(TrackId(3), "Output", "localhost", 9000));
    let target = |project: &mut Project, id| {
        NewDevice::Surface.build(DeviceId(id), &mut project.definitions)
    };
    let device = target(&mut project, 4);
    project.tracks[0].devices.push(device);
    let device = target(&mut project, 5);
    project.tracks[1].devices.push(device);
    let device = target(&mut project, 6);
    project.outputs[0].devices.push(device);
    let device = target(&mut project, 7);
    project.main.devices.push(device);
    // Lookup and id allocation still cover raw data before validation rejects placement.
    assert!(project.validate().is_err());
    for (id, owner) in [(4, 1), (5, 2), (6, 3), (7, 0)] {
        assert_eq!(project.device(DeviceId(id)).unwrap().0.id, TrackId(owner));
        assert!(
            project
                .track(TrackId(owner))
                .unwrap()
                .capabilities()
                .device_chain
        );
        project.device_mut(DeviceId(id)).unwrap().active = false;
        assert!(!project.device(DeviceId(id)).unwrap().1.active);
    }
    assert_eq!(project.next_device_id(), DeviceId(8));
    assert!(project.device(DeviceId(99)).is_none());
    assert!(project.device_mut(DeviceId(99)).is_none());
    project.main.devices[0].id = DeviceId(4);
    assert!(
        project
            .validate()
            .unwrap_err()
            .0
            .contains("duplicate device ID")
    );
}

/// A clip track's chain of `kinds`, with device ids from 1 in order.
fn chain_of(kinds: &[NewDevice]) -> (Track, Definitions) {
    let mut track = Track::new(TrackId(1), "", 0);
    let mut definitions = Definitions::default();
    for (id, kind) in (1..).zip(kinds) {
        track
            .devices
            .push(kind.build(DeviceId(id), &mut definitions));
    }
    (track, definitions)
}

#[test]
fn a_chosen_gap_is_taken_as_given_for_every_role() {
    // Surface, Monitor, Particles: an order the category rule refused.
    let (track, _) = chain_of(&[NewDevice::Surface, NewDevice::Monitor, NewDevice::Particles]);
    for role in DeviceRole::ALL.iter().copied() {
        for (gap, index) in [
            (ChainGap::Before(DeviceId(1)), 0),
            (ChainGap::Before(DeviceId(2)), 1),
            (ChainGap::Before(DeviceId(3)), 2),
            (ChainGap::End, 3),
            // Edits refuse a gap before a device on another chain first; read alone it's the end.
            (ChainGap::Before(DeviceId(99)), 3),
        ] {
            assert_eq!(
                track.insert_index(role, Some(gap)),
                index,
                "{role:?} {gap:?}"
            );
        }
    }
    assert_eq!(ChainGap::before(None), ChainGap::End);
    assert_eq!(
        ChainGap::before(Some(DeviceId(2))),
        ChainGap::Before(DeviceId(2))
    );
    assert_eq!(ChainGap::Before(DeviceId(2)).device(), Some(DeviceId(2)));
    assert_eq!(ChainGap::End.device(), None);
}

#[test]
fn with_no_gap_a_source_lands_after_the_last_source_and_a_processor_at_the_end() {
    let unplaced = |kinds: &[NewDevice]| {
        let (track, _) = chain_of(kinds);
        (
            track.insert_index(DeviceRole::Source, None),
            track.insert_index(DeviceRole::Processor, None),
        )
    };
    assert_eq!(unplaced(&[]), (0, 0));
    // No source yet: a source leads, so a Monitor already there keeps it in sight.
    assert_eq!(unplaced(&[NewDevice::Monitor]), (0, 1));
    assert_eq!(
        unplaced(&[NewDevice::Particles, NewDevice::Surface, NewDevice::Monitor]),
        (2, 3)
    );
    // The last source counts, wherever the chain put it: here after a Monitor.
    assert_eq!(
        unplaced(&[
            NewDevice::Surface,
            NewDevice::Monitor,
            NewDevice::Triggers,
            NewDevice::Monitor
        ]),
        (3, 4)
    );
    let (track, _) = chain_of(&[NewDevice::Monitor, NewDevice::Surface]);
    assert_eq!(track.default_index(DeviceRole::Source), 2);
    assert_eq!(track.default_index(DeviceRole::Processor), 2);
}

#[test]
fn a_chain_validates_in_any_order_and_placement_still_refuses() {
    let kinds = [
        NewDevice::Monitor,
        NewDevice::Surface,
        NewDevice::Monitor,
        NewDevice::Particles,
        NewDevice::Triggers,
    ];
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    for (id, kind) in (1..).zip(kinds) {
        let device = kind.build(DeviceId(id), &mut project.definitions);
        project.tracks[0].devices.push(device);
    }
    project.validate().unwrap();
    project.tracks[0].devices.reverse();
    project.validate().unwrap();
    project.tracks[0].devices.rotate_left(2);
    project.validate().unwrap();
    // A kind that needs clips is refused on a Group, an Output and Main, in its own name; a
    // Monitor is taken on each.
    for kind in [
        NewDevice::Surface,
        NewDevice::Triggers,
        NewDevice::Particles,
    ] {
        for host in 0..3 {
            let mut other = project.clone();
            let place = match host {
                0 => {
                    other.insert_group(Track::new_group(TrackId(9), "Group", 0), &[TrackId(1)]);
                    other.track_mut(TrackId(9)).unwrap()
                }
                1 => {
                    other
                        .outputs
                        .push(Track::new_output(TrackId(8), "Out", "localhost", 9000));
                    &mut other.outputs[0]
                }
                _ => &mut other.main,
            };
            place
                .devices
                .push(NewDevice::Monitor.build(DeviceId(20), &mut Definitions::default()));
            if let Err(e) = other.clone().validate() {
                panic!("{kind:?} {host}: {e}")
            }
            let device = kind.build(DeviceId(21), &mut other.definitions);
            other
                .tracks
                .iter_mut()
                .chain(&mut other.outputs)
                .chain([&mut other.main])
                .find(|t| t.device(DeviceId(20)).is_some())
                .unwrap()
                .devices
                .insert(0, device);
            assert_eq!(
                other.validate().unwrap_err().0,
                format!("{} needs a track with clips", kind.name()),
                "host {host}"
            );
        }
    }
}

#[test]
fn placement_is_the_kinds_fact_and_its_refusal_names_the_kind() {
    for (kind, role, needs_clips) in [
        (NewDevice::Surface, DeviceRole::Source, true),
        (NewDevice::Triggers, DeviceRole::Source, true),
        (NewDevice::Particles, DeviceRole::Source, true),
        (NewDevice::Monitor, DeviceRole::Processor, false),
    ] {
        let capabilities = kind.kind().capabilities();
        assert_eq!(
            (capabilities.role, capabilities.needs_clips),
            (role, needs_clips)
        );
        for track in [
            TrackKind::Track,
            TrackKind::Group,
            TrackKind::Output,
            TrackKind::Main,
        ] {
            assert_eq!(
                track.capabilities().accepts_device(&kind.kind()),
                track == TrackKind::Track || !needs_clips,
                "{kind:?} on {track:?}"
            );
        }
    }
    assert_eq!(
        device_refusal(&NewDevice::Particles.kind()),
        "Particles needs a track with clips"
    );
    assert_eq!(
        device_refusal(&NewDevice::Triggers.kind()),
        "Triggers needs a track with clips"
    );
}

#[test]
fn fresh_keys_use_last_part_and_both_lists_and_reserve_device_on() {
    let mut surface = DefinitionData::new(DefinitionId(1), "Target");
    assert_eq!(
        surface.fresh_key(&relative("/layer/Opacity")),
        EntryKey("opacity".into())
    );
    assert_eq!(surface.fresh_key(&relative("/A.B")), EntryKey("a-b".into()));
    assert_eq!(surface.fresh_key(&relative("/")), EntryKey("event".into()));
    assert_eq!(
        surface.fresh_key(&relative("/device_on")),
        EntryKey("device_on-2".into())
    );
    surface.events.push(event("opacity", "/other"));
    let mut p = parameter(FieldType::Float);
    p.key = EntryKey("opacity-2".into());
    surface.parameters.push(p);
    assert_eq!(
        surface.fresh_key(&OscAddress::Absolute("/Opacity".into())),
        EntryKey("opacity-3".into())
    );
}

#[test]
fn parameter_specs_share_type_rules_and_display_names() {
    for (kind, expected) in [
        (FieldType::Float, ParameterKind::Continuous),
        (FieldType::Int, ParameterKind::Quantised { step: 1.0 }),
        (FieldType::Bool, ParameterKind::Enum(&["Off", "On"])),
    ] {
        let mut p = parameter(kind);
        p.validate().unwrap();
        let f = &mut p.fields[0];
        let spec = f.spec();
        assert_eq!(spec.name, "Level");
        assert_eq!(spec.kind, expected);
        assert_eq!(spec.unit, Unit::None);
        assert_eq!((spec.min, spec.max, spec.default), (0.0, 1.0, 0.0));
        assert_eq!(spec.check(1.0).unwrap(), 1.0);
        f.name.clear();
        assert_eq!(f.display_name(0), "Arg 1");
        p.name.clear();
        assert_eq!(p.display_name(), "/level");
    }
    assert_eq!(
        parameter(FieldType::Bool).fields[0]
            .spec()
            .parse("On")
            .unwrap(),
        1.0
    );
    assert_eq!(event("bang", "/bang").display_name(), "/bang");
}

#[test]
fn surface_validation_rejects_bad_keys_and_shared_duplicates() {
    for key in ["", "Upper", "white space", "a.b", "device_on", "é"] {
        let surface = DefinitionData {
            events: vec![event(key, "/bang")],
            ..DefinitionData::new(DefinitionId(1), "Target")
        };
        assert!(surface.validate().is_err(), "{key}");
    }
    let mut surface = DefinitionData {
        events: vec![event("level", "/bang")],
        parameters: vec![parameter(FieldType::Float)],
        ..DefinitionData::new(DefinitionId(1), "Target")
    };
    assert!(surface.validate().unwrap_err().0.contains("duplicate"));
    surface.parameters.clear();
    surface.events.push(event("level-2", "/bang"));
    surface.validate().unwrap(); // Overloaded paths are allowed.
    surface.events[1].path = relative("/bad path");
    assert!(surface.validate().is_err());
    surface.validate_with(validate_stored_address).unwrap();
    surface.events[1].path = relative("unled");
    assert!(surface.validate_with(validate_stored_address).is_err());
}

#[test]
fn parameter_validation_checks_all_numeric_fields() {
    let key = EntryKey("level".into());
    let f1 = FieldKey("f1".into());
    for kind in [FieldType::Float, FieldType::Int, FieldType::Bool] {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 2.0] {
            let definition = DefinitionData {
                parameters: vec![parameter(kind)],
                ..DefinitionData::new(DefinitionId(1), "Target")
            };
            let mut values = SurfaceValues::default();
            values.set_number(&key, &f1, bad);
            assert!(values.validate(&definition).is_err());
        }
    }
    for kind in [FieldType::Float, FieldType::Int] {
        for range in [
            [f64::NAN, 1.0],
            [0.0, f64::INFINITY],
            [1.0, 1.0],
            [2.0, 1.0],
        ] {
            let mut p = parameter(kind);
            p.fields[0].range = Some(range);
            assert!(p.validate().is_err());
        }
    }
    let mut p = parameter(FieldType::Int);
    p.fields[0].range = Some([-0.5, 1.0]);
    assert!(p.validate().is_err());
    p.fields[0].range = Some([-10.0, 10.0]);
    p.validate().unwrap();
    let definition = DefinitionData {
        parameters: vec![p],
        ..DefinitionData::new(DefinitionId(1), "Target")
    };
    let mut values = SurfaceValues::default();
    values.set_number(&key, &f1, 0.5);
    assert!(values.validate(&definition).is_err());
    values.set_number(&key, &f1, 1.0);
    values.validate(&definition).unwrap();
}

#[test]
fn ensure_event_reuses_signature_and_allocates_only_when_needed() {
    let mut track = Track::new(TrackId(1), "", 0);
    let defs = &mut Definitions::default();
    let a = track.ensure_event(defs, relative("/bang"), &[FieldType::Int], || DeviceId(1));
    assert_eq!(
        track.ensure_event(defs, relative("/bang"), &[FieldType::Int], || panic!(
            "unused id"
        )),
        a
    );
    let b = track.ensure_event(defs, relative("/bang"), &[FieldType::Float], || {
        panic!("unused id")
    });
    assert_ne!(a.key, b.key);
    assert_eq!(track.find_event(defs, &relative("/bang")), Some(a.clone()));
    track
        .devices
        .push(NewDevice::Surface.build(DeviceId(2), defs));
    let surface = track.devices[1].surface_view_mut(defs).unwrap();
    surface
        .into_definition()
        .events
        .push(event("later", "/later"));
    let c = track.ensure_event(defs, relative("/later"), &[], || panic!("unused id"));
    assert_eq!(c.device, DeviceId(2));
    assert_eq!(track.devices.len(), 2);
    assert_eq!(
        track
            .event_def(defs, &b)
            .unwrap()
            .1
            .signature()
            .collect::<Vec<_>>(),
        vec![FieldType::Float]
    );
    assert!(
        track
            .event_def(
                defs,
                &EventRef {
                    device: DeviceId(99),
                    key: a.key
                }
            )
            .is_none()
    );
    assert!(track.find_event(defs, &relative("/missing")).is_none());
}

#[test]
fn device_paths_compose_after_track_paths_and_gate_event_pieces() {
    let mut p = Project::default();
    p.tracks
        .push(Track::new_group(TrackId(1), "Group", 0).with_path("/group"));
    p.tracks
        .push(Track::new(TrackId(2), "Track", 0).with_path("/track"));
    p.tracks[1].group = Some(TrackId(1));
    p.outputs
        .push(Track::new_output(TrackId(3), "Output", "localhost", 9000).with_path("/receiver"));
    p.tracks[0].route = Route::single(TrackId(3));
    let r = p.ensure_event(TrackId(2), relative("/hit"), &[]).unwrap();
    let absolute = p
        .ensure_event(TrackId(2), OscAddress::Absolute("/global".into()), &[])
        .unwrap();
    assert_eq!(absolute.device, r.device);
    let surface = p.tracks[1].devices[0].surface_mut().unwrap();
    surface.path = Path::new("/layer").unwrap();
    p.validate().unwrap();
    assert_eq!(
        p.inherited_path(TrackId(2), TrackId(3), PathLevel::Device(r.device))
            .as_deref(),
        Some("/receiver/group/track/layer")
    );
    assert_eq!(p.event_path(TrackId(2), &r), Some(relative("/layer/hit")));
    assert_eq!(
        p.resolve_event_address(
            TrackId(2),
            TrackId(3),
            &p.event_path(TrackId(2), &r).unwrap()
        )
        .as_deref(),
        Some("/receiver/group/track/layer/hit")
    );
    assert_eq!(
        p.event_path(TrackId(2), &absolute),
        Some(OscAddress::Absolute("/global".into()))
    );
    assert!(p.event_path(TrackId(1), &r).is_none());
    assert!(
        p.inherited_path(TrackId(1), TrackId(3), PathLevel::Device(r.device))
            .is_none()
    );
    // Device On no longer hides the path: playback samples it when a hit is sent.
    p.device_mut(r.device).unwrap().active = false;
    assert!(p.event_path(TrackId(2), &r).is_some());
    assert!(p.event_path(TrackId(2), &absolute).is_some());
    // A field's prefix remains available for editing an inactive device.
    assert!(
        p.inherited_path(TrackId(2), TrackId(3), PathLevel::Device(r.device))
            .is_some()
    );
    let device = NewDevice::Surface.build(DeviceId(2), &mut p.definitions);
    p.outputs[0].devices.push(device);
    let surface = p.outputs[0].devices[0].surface_mut().unwrap();
    surface.path = Path::new("/self").unwrap();
    assert_eq!(
        p.inherited_path(TrackId(3), TrackId(3), PathLevel::Device(DeviceId(2)))
            .as_deref(),
        Some("/receiver/self")
    );
}

#[test]
fn serde_keeps_empty_chains_omitted_and_device_defaults() {
    let track = Track::new(TrackId(1), "", 0);
    let text = ron::to_string(&track).unwrap();
    assert!(!text.contains("devices"));
    assert_eq!(ron::from_str::<Track>(&text).unwrap(), track);
    let mut device = NewDevice::Surface.build(DeviceId(1), &mut Definitions::default());
    let text = ron::to_string(&device).unwrap();
    assert!(!text.contains("active"));
    assert_eq!(ron::from_str::<Device>(&text).unwrap(), device);
    device.active = false;
    let text = ron::to_string(&device).unwrap();
    assert!(text.contains("active:false"));
    assert_eq!(ron::from_str::<Device>(&text).unwrap(), device);
}

#[test]
fn surface_data_round_trips_and_project_validation_uses_the_address_policy() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    let reference = project
        .ensure_event(
            TrackId(1),
            relative("/hit"),
            &[
                FieldType::Int,
                FieldType::Float,
                FieldType::String,
                FieldType::Bool,
            ],
        )
        .unwrap();
    let mut surface = project.surface_view_mut(reference.device).unwrap();
    surface.instance_mut().path = Path::new("/target").unwrap();
    surface.definition_mut().parameters = vec![parameter(FieldType::Float)];
    project.seed_values();
    project.validate().unwrap();
    let text = ron::to_string(&project).unwrap();
    assert_eq!(ron::from_str::<Project>(&text).unwrap(), project);
    let (instance, surface) = project
        .surface_view_mut(reference.device)
        .unwrap()
        .into_split();
    surface.events[0].path = relative("/old path");
    surface.parameters[0].path = relative("/old parameter");
    instance.path = Path::unchecked("/old target".into());
    assert!(project.validate().is_err());
    project.validate_stored().unwrap();
    assert_eq!(
        project.event_path(TrackId(1), &reference),
        Some(relative("/old target/old path"))
    );
    let surface = project.tracks[0].devices[0].surface_mut().unwrap();
    surface
        .values
        .set_number(&EntryKey("level".into()), &FieldKey("f1".into()), f64::NAN);
    assert!(project.validate_stored().is_err());
}

#[test]
fn chain_parameter_refs_do_not_resolve_as_mixer_volume() {
    let project = Project::default();
    let reference = ParameterRef {
        track: project.main.id,
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey("level".into()),
    };
    assert!(project.parameter(&reference).is_none());
    let mut project = project;
    assert!(project.parameter_output_mut(&reference).is_none());
}

#[test]
fn conforming_converts_by_the_table_appends_defaults_and_drops_extras() {
    use OscArgument::*;
    let cases = [
        (Int(-3), FieldType::Float, Float(-3.0)),
        (Int(7), FieldType::String, String("7".into())),
        (Int(0), FieldType::Bool, Bool(false)),
        (Float(2.5), FieldType::Int, Int(3)),
        (Float(1e20), FieldType::Int, Int(i32::MAX)),
        (Float(0.25), FieldType::String, String("0.25".into())),
        (Float(0.5), FieldType::Bool, Bool(true)),
        (String(" 42 ".into()), FieldType::Int, Int(42)),
        (String("x".into()), FieldType::Float, Float(0.0)),
        (String("On".into()), FieldType::Bool, Bool(true)),
        (String("yes".into()), FieldType::Bool, Bool(false)),
        (Bool(true), FieldType::Int, Int(1)),
        (Bool(false), FieldType::Float, Float(0.0)),
        (Bool(true), FieldType::String, String("true".into())),
    ];
    for (from, kind, expected) in cases {
        assert_eq!(from.clone().convert(kind), expected, "{from:?} to {kind:?}");
    }
    let mut track = Track::new(TrackId(1), "t", 0);
    let mut hit = track.hit(
        &mut Definitions::default(),
        BeatTime::ZERO,
        OscAddress::Relative("/x".into()),
        vec![Int(1), Int(2)],
        || DeviceId(1),
    );
    assert!(hit.conform(&[FieldType::Float, FieldType::Int, FieldType::String]));
    assert_eq!(hit.arguments, vec![Float(1.0), Int(2), String("".into())]);
    assert!(hit.conform(&[FieldType::Float]));
    assert_eq!(hit.arguments, vec![Float(1.0)]);
    assert!(!hit.conform(&[FieldType::Float]));
    // Appending a default loses nothing.
    assert!(!hit.conform(&[FieldType::Float, FieldType::Bool]));
    assert_eq!(hit.arguments, vec![Float(1.0), Bool(false)]);
    assert_eq!(signature_text(&[FieldType::Int, FieldType::Float]), "i f");
    assert_eq!(signature_text(&[]), "no arguments");
}

#[test]
fn device_and_kind_answer_surface_and_new_devices_agree_with_the_catalogue() {
    let mut definitions = Definitions::default();
    let mut device = NewDevice::Surface.build(DeviceId(3), &mut definitions);
    assert_eq!(device.name, "Control Surface");
    assert!(device.active && device.expanded);
    assert_eq!(device.surface(), device.kind.surface());
    // A new Surface gets a fresh, empty definition of its own, named after the device.
    let id = device.definition_id().unwrap();
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions.get(id).unwrap().name, "Control Surface");
    assert_eq!(
        NewDevice::Surface
            .build(DeviceId(4), &mut definitions)
            .definition_id(),
        Some(DefinitionId(id.0 + 1))
    );
    device.surface_mut().unwrap().path = Path::new("/fx").unwrap();
    assert_eq!(device.kind.surface().unwrap().path.as_str(), "/fx");
    device
        .surface_view_mut(&mut definitions)
        .unwrap()
        .definition_mut()
        .events
        .push(event("a", "/a"));
    assert_eq!(device.surface_view(&definitions).unwrap().events().len(), 1);
}

#[test]
fn surfaces_lists_the_chains_surface_devices_in_order() {
    let mut track = Track::new(TrackId(1), "T", 0);
    let mut definitions = Definitions::default();
    assert!(track.surfaces(&definitions).next().is_none());
    for id in [4, 2, 9] {
        track
            .devices
            .push(NewDevice::Surface.build(DeviceId(id), &mut definitions));
    }
    let ids: Vec<_> = track
        .surfaces(&definitions)
        .map(|view| view.device.id.0)
        .collect();
    assert_eq!(ids, [4, 2, 9]);
    assert!(track.surfaces(&definitions).all(|view| {
        view.device.surface() == Some(view.instance)
            && view.definition.id == view.instance.definition
    }));
}

#[test]
fn argument_resolves_device_parameter_and_field_and_nothing_else() {
    let mut track = Track::new(TrackId(1), "T", 0);
    let defs = &mut Definitions::default();
    let mut device = NewDevice::Surface.build(DeviceId(5), defs);
    device
        .surface_view_mut(defs)
        .unwrap()
        .definition_mut()
        .parameters
        .push(parameter(FieldType::Float));
    track.devices.push(device);
    let defs = &*defs;
    let reference = |device, parameter: &str, field: &str| ArgumentRef {
        device,
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    };
    let found = reference(DeviceRef::Chain(DeviceId(5)), "level", "f1");
    let (device, parameter, field) = track.argument(defs, &found).unwrap();
    assert_eq!(device.id, DeviceId(5));
    assert_eq!(parameter.key.0, "level");
    assert_eq!(field.key.0, "f1");
    for missing in [
        reference(DeviceRef::Chain(DeviceId(6)), "level", "f1"),
        reference(DeviceRef::Chain(DeviceId(5)), "other", "f1"),
        reference(DeviceRef::Chain(DeviceId(5)), "level", "f2"),
        ArgumentRef::probe_level(TrackId(1)),
    ] {
        assert!(track.argument(defs, &missing).is_none(), "{missing:?}");
    }
    // Without the field check, a parameter whose field is gone still resolves.
    let stale = reference(DeviceRef::Chain(DeviceId(5)), "level", "f2");
    assert_eq!(
        track.argument_parameter(defs, &stale).unwrap().1.key.0,
        "level"
    );
    assert!(
        track
            .argument_parameter(defs, &ArgumentRef::probe_level(TrackId(1)))
            .is_none()
    );
}

#[test]
fn surface_parameter_lookup_compares_keys_across_types() {
    let mut surface = DefinitionData::new(DefinitionId(1), "Target");
    surface.parameters.push(parameter(FieldType::Float));
    let level = ParameterKey("level".into());
    assert_eq!(surface.parameter(&level).unwrap().name, "Level");
    surface.parameter_mut(&level).unwrap().name = "Gain".into();
    assert_eq!(surface.parameter(&level).unwrap().name, "Gain");
    assert!(surface.parameter(&ParameterKey("gone".into())).is_none());
}

#[test]
fn the_probe_level_has_one_spelling_in_each_reference_type() {
    let argument = ArgumentRef::probe_level(TrackId(7));
    assert_eq!(argument.device, DeviceRef::Chain(probe_id(TrackId(7))));
    assert_eq!(argument.on(TrackId(7)), FieldRef::probe_level(TrackId(7)));
    let field = FieldRef::probe_level(TrackId(7));
    assert_eq!(field.parameter, ParameterRef::probe_level(TrackId(7)));
    // Only the track that holds the Probe resolves it.
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(7), "T", 0));
    assert!(!project.contains_field(&field));
    project.tracks[0] = Track::new(TrackId(7), "T", 0).with_probe();
    assert!(project.contains_field(&field));
    assert!(project.field(&field).is_some());
    assert!(
        project
            .track(TrackId(7))
            .unwrap()
            .argument_axis(&project.definitions, &argument)
            .is_some()
    );
}

#[test]
fn new_device_list_gives_each_kind_its_role_and_name() {
    assert_eq!(NewDevice::ALL.first(), Some(&NewDevice::Surface));
    for (index, &item) in NewDevice::ALL.iter().enumerate() {
        let kind = item.kind();
        assert_eq!(item.role(), kind.capabilities().role);
        assert_eq!(item.name(), kind.default_name());
        assert!(!NewDevice::ALL[..index].contains(&item), "listed twice");
    }
    assert_eq!(NewDevice::Surface.role(), DeviceRole::Source);
    assert_eq!(NewDevice::Surface.name(), "Control Surface");
    assert_eq!(DeviceRole::Source.name(), "Sources");
    assert_eq!(DeviceRole::Processor.name(), "Processors");
}

mod monitor {
    use super::*;
    use crate::sent::SentScope;

    /// A group (10) holding tracks 1 and 2, a track (3) outside it, an output (1001) and Main.
    fn project() -> Project {
        let mut project = Project {
            tracks: vec![
                Track::new(TrackId(1), "one", 0),
                Track::new(TrackId(2), "two", 0),
                Track::new(TrackId(3), "three", 0),
            ],
            ..Project::default()
        };
        project.insert_group(
            Track::new_group(TrackId(10), "group", 0),
            &[TrackId(1), TrackId(2)],
        );
        project
            .outputs
            .push(Track::new_output(TrackId(1001), "out", "localhost", 9000));
        project
    }

    #[test]
    fn a_monitor_is_a_processor_with_no_parameters_events_or_address() {
        let monitor = NewDevice::Monitor.build(DeviceId(1), &mut Definitions::default());
        assert_eq!(monitor.name, "Monitor");
        assert_eq!(
            monitor.kind.capabilities(),
            DeviceCapabilities {
                role: DeviceRole::Processor,
                needs_clips: false,
                has_events: false,
                has_parameters: false,
                user_defined: false,
            }
        );
        assert!(monitor.surface().is_none());
        let definitions = Definitions::default();
        assert!(monitor.kind.events(&definitions).is_empty());
        // Through the seam: Device On is its one parameter (an address-less toggle), and there
        // is nothing else to list or set.
        let host = DeviceHost::new(&monitor, &definitions);
        let keys: Vec<_> = host.parameters().into_iter().map(|p| p.key.0).collect();
        assert_eq!(keys, [DEVICE_ON]);
        assert!(
            host.address_piece(&ParameterKey(DEVICE_ON.into()))
                .is_none()
        );
        let key = ParameterKey("anything".into());
        assert!(host.parameter(&key).is_none());
        assert!(host.address_piece(&key).is_none());
        assert_eq!(monitor.kind.default_name(), "Monitor");
    }

    #[test]
    fn the_browser_lists_a_monitor_under_processors_after_the_sources() {
        assert!(NewDevice::ALL.contains(&NewDevice::Monitor));
        assert_eq!(NewDevice::Monitor.role(), DeviceRole::Processor);
        assert_eq!(NewDevice::Monitor.role().name(), "Processors");
        assert_eq!(NewDevice::Monitor.name(), "Monitor");
    }

    #[test]
    fn every_track_kind_accepts_monitors_several_to_a_chain_in_any_order() {
        let mut project = project();
        let mut id = 100;
        let ids: Vec<_> = project
            .tracks
            .iter()
            .chain(&project.outputs)
            .chain([&project.main])
            .map(|t| t.id)
            .collect();
        for track in ids {
            for _ in 0..2 {
                id += 1;
                let device = NewDevice::Monitor.build(DeviceId(id), &mut Definitions::default());
                project.track_mut(track).unwrap().devices.push(device);
            }
        }
        project.validate().unwrap();
        assert!(project.has_monitor());
        // A Monitor may sit either side of a Surface on a Track.
        let surface = NewDevice::Surface.build(DeviceId(901), &mut project.definitions);
        let track = project.track_mut(TrackId(3)).unwrap();
        track.devices.insert(
            0,
            NewDevice::Monitor.build(DeviceId(900), &mut Definitions::default()),
        );
        track.devices.push(surface);
        project.validate().unwrap();
    }

    #[test]
    fn has_monitor_follows_the_chain() {
        let mut project = project();
        assert!(!project.has_monitor());
        project
            .main
            .devices
            .push(NewDevice::Monitor.build(DeviceId(1), &mut Definitions::default()));
        assert!(project.has_monitor());
        project.main.devices.clear();
        assert!(!project.has_monitor());
    }

    #[test]
    fn scope_by_track_kind() {
        let project = project();
        let main = project.main.id;
        assert_eq!(
            project.monitor_scope(TrackId(1)),
            Some(SentScope::Tracks(vec![TrackId(1)]))
        );
        assert_eq!(
            project.monitor_scope(TrackId(10)),
            Some(SentScope::Tracks(vec![TrackId(1), TrackId(2)]))
        );
        assert_eq!(
            project.monitor_scope(TrackId(1001)),
            Some(SentScope::Output(TrackId(1001)))
        );
        assert_eq!(project.monitor_scope(main), Some(SentScope::All));
        assert_eq!(project.monitor_scope(TrackId(999)), None);
    }

    #[test]
    fn a_group_scope_reaches_every_depth_and_skips_outsiders() {
        let mut project = project();
        // Group 11 inside group 10, holding track 2.
        project.insert_group(Track::new_group(TrackId(11), "inner", 0), &[TrackId(2)]);
        project.track_mut(TrackId(11)).unwrap().group = Some(TrackId(10));
        project.validate().unwrap();
        let SentScope::Tracks(mut below) = project.monitor_scope(TrackId(10)).unwrap() else {
            panic!("a group asks for tracks");
        };
        below.sort_by_key(|t| t.0);
        assert_eq!(below, [TrackId(1), TrackId(2)]);
        assert!(!below.contains(&TrackId(3)));
    }

    #[test]
    fn trackless_messages_reach_outputs_and_main_only() {
        let project = project();
        let out = TrackId(1001);
        for (track, expected) in [
            (TrackId(1), false),
            (TrackId(10), false),
            (out, true),
            (project.main.id, true),
        ] {
            let scope = project.monitor_scope(track).unwrap();
            assert_eq!(scope.admits(out, None, None), expected, "{track:?}");
        }
        // An output other than the one watched is not admitted either.
        assert!(
            !project
                .monitor_scope(out)
                .unwrap()
                .admits(TrackId(1002), None, None)
        );
    }

    #[test]
    fn a_track_monitor_leaves_out_the_devices_at_and_after_its_place() {
        // Monitor 1, Triggers 2, Monitor 3, Surface 4, Monitor 5 on track 3.
        let mut project = project();
        for (id, kind) in [
            (1, NewDevice::Monitor),
            (2, NewDevice::Triggers),
            (3, NewDevice::Monitor),
            (4, NewDevice::Surface),
            (5, NewDevice::Monitor),
        ] {
            let device = kind.build(DeviceId(id), &mut project.definitions);
            project.track_mut(TrackId(3)).unwrap().devices.push(device);
        }
        project.validate().unwrap();
        let leaves_out = |monitor: u64| match project.monitor(DeviceId(monitor)).unwrap().0 {
            SentScope::Upstream { track, leave_out } => {
                assert_eq!(track, TrackId(3));
                leave_out.into_iter().map(|d| d.0).collect::<Vec<_>>()
            }
            other => panic!("{other:?}"),
        };
        // Far left: every device; between: what sits at and after it; far right: only itself.
        assert_eq!(leaves_out(1), [1, 2, 3, 4, 5]);
        assert_eq!(leaves_out(3), [3, 4, 5]);
        assert_eq!(leaves_out(5), [5]);
        // A Monitor adds nothing, so two Monitors each see their own left alike.
        let scope = project.monitor_scope_of(DeviceId(3)).unwrap();
        assert!(scope.admits(TrackId(1001), Some(TrackId(3)), Some(DeviceId(2))));
        assert!(!scope.admits(TrackId(1001), Some(TrackId(3)), Some(DeviceId(4))));
        assert!(project.monitor_scope_of(DeviceId(99)).is_none());
    }

    #[test]
    fn a_monitor_on_a_group_an_output_or_main_sees_its_whole_scope_wherever_it_sits() {
        let mut project = project();
        let main = project.main.id;
        for (track, id) in [(TrackId(10), 1), (TrackId(1001), 3), (main, 5)] {
            for offset in 0..2 {
                let device =
                    NewDevice::Monitor.build(DeviceId(id + offset), &mut Definitions::default());
                project.track_mut(track).unwrap().devices.push(device);
            }
            for monitor in [id, id + 1] {
                assert_eq!(
                    project.monitor(DeviceId(monitor)).unwrap().0,
                    project.monitor_scope(track).unwrap(),
                    "{track:?}"
                );
            }
        }
    }

    #[test]
    fn monitor_lookup_names_the_scope_and_settings_of_a_monitor_only() {
        let mut project = project();
        let mut monitor = NewDevice::Monitor.build(DeviceId(1), &mut Definitions::default());
        monitor.kind = DeviceKind::Monitor(MonitorDevice {
            view: MonitorView::Log,
            filter: "/a".into(),
            paused: false,
        });
        project.tracks[2].devices.push(monitor);
        project.tracks[2].devices.insert(
            0,
            NewDevice::Surface.build(DeviceId(2), &mut Definitions::default()),
        );
        let (scope, settings) = project.monitor(DeviceId(1)).unwrap();
        // Last on its track, it leaves out only itself.
        assert_eq!(
            scope,
            SentScope::Upstream {
                track: project.tracks[2].id,
                leave_out: vec![DeviceId(1)]
            }
        );
        assert_eq!(settings.view, MonitorView::Log);
        assert!(settings.admits("/a/b") && !settings.admits("/b"));
        assert!(
            project.monitor(DeviceId(2)).is_none(),
            "a Target is not a Monitor"
        );
        assert!(project.monitor(DeviceId(9)).is_none());
        assert!(
            MonitorDevice::default().admits("/anything"),
            "empty admits all"
        );
    }
}
