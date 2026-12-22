use super::*;
use crate::edit::{ProjectEdit, apply};

#[test]
fn resolver_returns_the_spec_and_state_for_the_same_key() {
    let mut project = Project::default();
    project.main = project.main.clone().with_probe();
    project.main.set_probe_on(true);
    let target = ParameterRef::probe_level(project.main.id);
    project.main.probe_mut().level = 0.375;
    let stored = project.main.probe().level;
    let view = project.parameter(&target).unwrap();
    assert_eq!(&*view.fields[0].spec, &PROBE_UNIT_LEVEL);
    assert_eq!(view.fields[0].value, stored);
    assert_eq!(*view.output, project.main.probe().level_output);
    assert_eq!(PROBE_UNIT_LEVEL.parse("0.375").unwrap(), stored);
    let mut unknown = target;
    unknown.key = ParameterKey("unknown".into());
    assert!(project.parameter(&unknown).is_none());
    assert!(project.parameter_output_mut(&unknown).is_none());
    assert!(
        project
            .parameter(&ParameterRef::probe_level(TrackId(999)))
            .is_none()
    );
}

#[test]
fn every_track_kind_exposes_and_edits_its_device_parameters() {
    let mut track = Track::new(TrackId(1), "Track", 0).with_probe();
    track.group = Some(TrackId(2));
    track.route = Route::Group;
    let mut project = Project {
        tracks: vec![Track::new_group(TrackId(2), "Group", 0).with_probe(), track],
        outputs: vec![Track::new_output(TrackId(3), "Output", "127.0.0.1", 9000).with_probe()],
        ..Project::default()
    };
    project.main = project.main.clone().with_probe();
    for track in project
        .tracks
        .iter_mut()
        .chain(&mut project.outputs)
        .chain([&mut project.main])
    {
        track.set_probe_on(true);
    }
    for id in [TrackId(1), TrackId(2), TrackId(3), project.main.id] {
        let target = ParameterRef::probe_level(id);
        assert_eq!(
            project
                .track(id)
                .unwrap()
                .parameters(&project.definitions)
                .collect::<Vec<_>>(),
            vec![
                ParameterRef {
                    key: ParameterKey(DEVICE_ON.into()),
                    ..target.clone()
                },
                target.clone()
            ]
        );
        let view = project.parameter(&target).unwrap();
        assert_eq!(&*view.fields[0].spec, &PROBE_UNIT_LEVEL);
        assert_eq!(view.fields[0].value, PROBE_UNIT_LEVEL.default);
        assert!(view.enabled);
        apply(&mut project, ProjectEdit::set_level(id, 0.25)).unwrap();
        let output = ParameterOutput {
            enabled: true,
            address: "gain".into(),
            ..ParameterOutput::default()
        };
        apply(
            &mut project,
            ProjectEdit::SetParameterOutput {
                target: target.clone(),
                output,
            },
        )
        .unwrap();
        let view = project.parameter(&target).unwrap();
        assert_eq!(view.fields[0].value, 0.25);
        assert!(view.enabled);
        assert_eq!(view.output.address, "/gain");
        assert_eq!(ron::to_string(&target.key).unwrap(), "\"level\"");
        assert_eq!(
            ron::from_str::<ParameterRef>(&ron::to_string(&target).unwrap()).unwrap(),
            target
        );
    }
}

#[test]
fn missing_targets_do_not_edit_the_project() {
    let mut project = Project::default();
    project.main = project.main.clone().with_probe();
    let original = project.clone();
    let mut unknown_key = ParameterRef::probe_level(project.main.id);
    unknown_key.key = ParameterKey("unknown".into());
    for target in [unknown_key, ParameterRef::probe_level(TrackId(999))] {
        assert!(project.parameter(&target).is_none());
        assert!(project.parameter_recipients(&target).is_empty());
        assert!(
            project
                .parameter_address(&target, project.main.id)
                .is_none()
        );
        assert!(
            apply(
                &mut project,
                ProjectEdit::SetParameter {
                    target: target.clone(),
                    values: vec![(FieldKey("value".into()), 0.5)],
                }
            )
            .is_err()
        );
        assert!(
            apply(
                &mut project,
                ProjectEdit::SetParameterOutput {
                    target,
                    output: ParameterOutput::default()
                }
            )
            .is_err()
        );
        assert_eq!(project, original);
    }
}

#[test]
fn a_surface_parameter_resolves_by_key_whatever_its_position() {
    let mut track = Track::new(TrackId(1), "Track", 0);
    let mut definitions = Definitions::default();
    let target = track
        .first_surface_mut_or_insert(&mut definitions, || DeviceId(1))
        .into_definition();
    for key in ["a", "b"] {
        target.parameters.push(ParameterDef {
            key: EntryKey(key.into()),
            name: String::new(),
            path: OscAddress::Relative(format!("/{key}")),
            fields: vec![FieldDef::new(
                FieldKey("value".into()),
                FieldType::Float,
                true,
            )],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
    }
    let mut project = Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    };
    project.seed_values();
    let b = ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey("b".into()),
    };
    assert_eq!(project.parameter(&b).unwrap().output.address, "/b");
    let keys: Vec<_> = project
        .track(TrackId(1))
        .unwrap()
        .parameters(&project.definitions)
        .map(|p| p.key.0)
        .collect();
    assert_eq!(keys, [DEVICE_ON, "a", "b"]);
}

#[test]
fn field_existence_matches_resolution_for_probe_and_multi_argument_targets() {
    let mut track = Track::new(TrackId(1), "Track", 0);
    let mut definitions = Definitions::default();
    let target = track
        .first_surface_mut_or_insert(&mut definitions, || DeviceId(1))
        .into_definition();
    target.parameters.push(ParameterDef {
        key: EntryKey("position".into()),
        name: String::new(),
        path: OscAddress::Relative("/position".into()),
        fields: ["x", "y"]
            .map(|key| FieldDef::new(FieldKey(key.into()), FieldType::Float, true))
            .to_vec(),
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    let mut project = Project {
        tracks: vec![
            track.with_probe(),
            Track::new_group(TrackId(2), "Group", 0).with_probe(),
        ],
        outputs: vec![Track::new_output(TrackId(3), "Output", "127.0.0.1", 9000).with_probe()],
        definitions,
        ..Project::default()
    };
    project.seed_values();
    project.main = project.main.clone().with_probe();
    for track in [
        TrackId(1),
        TrackId(2),
        TrackId(3),
        project.main.id,
        TrackId(999),
    ] {
        for device in [
            DeviceRef::Chain(probe_id(track)),
            DeviceRef::Chain(DeviceId(1)),
            DeviceRef::Chain(DeviceId(999)),
        ] {
            for parameter in ["level", "position", "missing"] {
                for field in ["value", "x", "y", "missing"] {
                    let field = FieldRef {
                        parameter: ParameterRef {
                            track,
                            device,
                            key: ParameterKey(parameter.into()),
                        },
                        field: FieldKey(field.into()),
                    };
                    assert_eq!(
                        project.contains_field(&field),
                        project.field(&field).is_some(),
                        "{field:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_entry_key_resolves_to_the_argument_list_of_an_event_or_a_parameter() {
    let mut track = Track::new(TrackId(1), "Track", 0);
    let mut definitions = Definitions::default();
    let target = track
        .first_surface_mut_or_insert(&mut definitions, || DeviceId(1))
        .into_definition();
    target.events.push(EventDef {
        key: EntryKey("cue".into()),
        name: String::new(),
        path: OscAddress::Relative("/cue".into()),
        fields: vec![],
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    });
    target.parameters.push(ParameterDef {
        key: EntryKey("level".into()),
        name: String::new(),
        path: OscAddress::Relative("/level".into()),
        fields: vec![FieldDef::new(
            FieldKey("value".into()),
            FieldType::Float,
            true,
        )],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    let (fields, is_parameter) = target.entry_fields_mut(&EntryKey("cue".into())).unwrap();
    assert!(fields.is_empty() && !is_parameter);
    let (fields, is_parameter) = target.entry_fields_mut(&EntryKey("level".into())).unwrap();
    assert!(fields.len() == 1 && is_parameter);
    assert!(
        target
            .entry_fields_mut(&EntryKey("missing".into()))
            .is_none()
    );
}
