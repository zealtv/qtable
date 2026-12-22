//! The importer's model prerequisites (format 18): descriptions, source records, a Nil or
//! Impulse trigger encoding for an event without arguments, and a one-option parameter Enum.
//! No importer builds these yet, so each test builds them by hand and asks what the model, a
//! set file and the edit commands make of them. The packet bytes are in `trigger_wire.rs`.
use qtable_engine::edit::{self, Carried, DefinitionEdit, ProjectEdit};
use qtable_engine::file;
use qtable_engine::model::*;
use std::{fs, path::PathBuf};

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn key(text: &str) -> EntryKey {
    EntryKey(text.into())
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qtable-model-additions-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn imported_field(key: &str, value_type: FieldType) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(key.into()), value_type, true);
    field.range = Some([0.0, 360.0]);
    field.description = "Angle in degrees".into();
    field.source = Some(FieldSource {
        unit: Some("angle.degree".into()),
        extended_type: Some("position.spherical.t".into()),
        clipmode: Some("none".into()),
        synthetic_bounds: vec![RangeEnd::Max],
        seed_source: SeedSource::Observed,
    });
    field
}

/// What an importer would build from a receiver: a described definition with a Nil event, an
/// Impulse event, a bare one, an event with arguments, an imported parameter whose category
/// the user chose, and a parameter with a one-option Enum.
fn imported() -> Project {
    let origin = |path: &str, form: &str, category| EntrySource {
        origin: SourceOrigin {
            full_path: path.into(),
            form: form.into(),
        },
        source_type: form.into(),
        category,
    };
    let event = |name: &str, trigger, source| EventDef {
        key: key(name),
        name: name.into(),
        path: OscAddress::Absolute(format!("/{name}")),
        description: format!("Does {name}\nTwice"),
        fields: vec![],
        trigger_encoding: trigger,
        source,
    };
    let mut definition = DefinitionData::new(DefinitionId(1), "Receiver");
    definition.description = "Receiver geometry".into();
    definition.events = vec![
        event(
            "nil",
            TriggerEncoding::Nil,
            Some(origin("/nil", "N", CategorySource::Import)),
        ),
        event(
            "impulse",
            TriggerEncoding::Impulse,
            Some(origin("/impulse", "I", CategorySource::Import)),
        ),
        event("bare", TriggerEncoding::Bare, None),
    ];
    let mut single = FieldDef::new(FieldKey("arg_1".into()), FieldType::Int, true);
    single.range = Some([f64::from(i32::MIN), f64::from(i32::MAX)]);
    single.control = Control::Enum;
    single.options = vec![EnumOption {
        label: "7".into(),
        value: OscArgument::Int(7),
    }];
    single.default = OscArgument::Int(7);
    definition.parameters = vec![
        ParameterDef {
            key: key("position"),
            name: "position".into(),
            path: OscAddress::Absolute("/position".into()),
            description: "Position in spherical coordinates".into(),
            fields: vec![imported_field("arg_1", FieldType::Float)],
            send_mode: SendMode::Continuous,
            source: Some(origin("/position", "f", CategorySource::User)),
        },
        ParameterDef {
            key: key("mode"),
            name: "mode".into(),
            path: OscAddress::Absolute("/mode".into()),
            description: String::new(),
            fields: vec![single],
            send_mode: SendMode::Continuous,
            source: None,
        },
    ];
    let mut project = Project::default();
    let id = project.definitions.add(definition);
    let mut track = Track::new(TrackId(1), "Receiver", 0);
    track.devices.push(Device::new(
        DeviceId(1),
        DeviceKind::Surface(SurfaceDevice::new(id)),
    ));
    project.tracks.push(track);
    project.seed_values();
    project.validate().unwrap();
    project
}

#[test]
fn every_addition_round_trips_through_a_set_file() {
    let project = imported();
    let path = scratch("round-trip.ron");
    file::save(&path, &project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    for written in [
        "version: 29,",
        "description: \"Receiver geometry\"",
        "trigger_encoding: Nil",
        "trigger_encoding: Impulse",
        "full_path: \"/position\"",
        "category: User",
        "synthetic_bounds: [",
        "Max,",
        "seed_source: Observed",
        "unit: \"angle.degree\"",
    ] {
        assert!(text.contains(written), "{written}\n{text}");
    }
    // Defaults stay out of the file: Bare, an Import category and an empty description.
    assert_eq!(text.matches("trigger_encoding").count(), 2, "{text}");
    assert_eq!(text.matches("category:").count(), 1, "{text}");
    assert_eq!(file::load(&path).unwrap(), project);
    // A second save is byte-stable.
    let again = scratch("round-trip-again.ron");
    file::save(&again, &file::load(&path).unwrap()).unwrap();
    assert_eq!(fs::read_to_string(&again).unwrap(), text);
}

#[test]
fn the_committed_format_19_set_loads_as_the_set_built_here() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v19-imported.ron");
    if std::env::var_os("QTABLE_WRITE_FIXTURE").is_some() {
        file::save(&fixture, &imported()).unwrap();
    }
    assert_eq!(file::load(&fixture).unwrap(), imported());
}

#[test]
fn a_nil_or_impulse_event_must_have_no_arguments() {
    let mut project = imported();
    let id = project.tracks[0].devices[0].definition_id().unwrap();
    let definition = project.definitions.get_mut(id).unwrap();
    for trigger in [TriggerEncoding::Nil, TriggerEncoding::Impulse] {
        let event = &mut definition.events[2];
        event.trigger_encoding = trigger;
        event.fields.push(FieldDef::new(
            FieldKey("f1".into()),
            FieldType::Float,
            false,
        ));
        assert_eq!(
            definition.validate().unwrap_err().0,
            "a Nil or Impulse event takes no arguments"
        );
        definition.events[2].fields.clear();
        definition.validate().unwrap();
    }
}

#[test]
fn a_parameter_enum_may_hold_one_option_and_still_not_none_or_more_than_64() {
    let mut project = imported();
    let id = project.tracks[0].devices[0].definition_id().unwrap();
    let definition = project.definitions.get_mut(id).unwrap();
    definition.validate().unwrap();
    // A one-option String Enum, and one per numeric type with its wire domain as range.
    let mut field = FieldDef::new(FieldKey("s".into()), FieldType::String, true);
    assert_eq!(field.options.len(), 2);
    field.options.truncate(1);
    field.default = field.options[0].value.clone();
    definition.parameters[1].fields = vec![field.clone()];
    definition.validate().unwrap();
    let mut float = FieldDef::new(FieldKey("f".into()), FieldType::Float, true);
    float.control = Control::Enum;
    float.range = Some([-f64::from(f32::MAX), f64::from(f32::MAX)]);
    float.options = vec![EnumOption {
        label: "0.5".into(),
        value: OscArgument::Float(0.5),
    }];
    float.default = OscArgument::Float(0.5);
    definition.parameters[1].fields = vec![float];
    definition.validate().unwrap();
    for options in [0, 65] {
        let mut many = field.clone();
        many.options = (1..=options)
            .map(|n| {
                let label = format!("option {n}");
                EnumOption {
                    value: OscArgument::String(label.clone()),
                    label,
                }
            })
            .collect();
        many.default = many
            .options
            .first()
            .map_or(OscArgument::String(String::new()), |o| o.value.clone());
        definition.parameters[1].fields = vec![many];
        assert!(definition.validate().is_err(), "{options} options");
    }
}

#[test]
fn a_singleton_enum_parameter_sends_its_one_value_and_plays_in_an_envelope() {
    let project = imported();
    let track = &project.tracks[0];
    let surface = track.devices[0].surface_view(&project.definitions).unwrap();
    let parameter = surface
        .parameters()
        .iter()
        .find(|p| p.key.0 == "mode")
        .unwrap();
    let field = &parameter.fields[0];
    assert_eq!(field.argument_at(0.0), OscArgument::Int(7));
    let spec = parameter.field_spec(0).unwrap();
    assert_eq!((spec.min, spec.max, spec.default), (0.0, 0.0, 0.0));
    assert_eq!(spec.check(0.0), Ok(0.0));
    assert!(spec.check(1.0).is_err());
}

#[test]
fn adding_an_argument_to_a_nil_event_is_refused_and_leaves_the_set_alone() {
    let mut project = imported();
    let before = project.clone();
    let add = ProjectEdit::edit_definition_of(
        &project,
        DeviceId(1),
        DefinitionEdit::AddField {
            entry: key("nil"),
            value_type: FieldType::Float,
        },
    )
    .unwrap();
    let result = edit::apply(&mut project, add);
    assert_eq!(
        result.unwrap_err().to_string(),
        "a Nil or Impulse event takes no arguments"
    );
    assert_eq!(project, before);
    // The bare event still takes one.
    let add = ProjectEdit::edit_definition_of(
        &project,
        DeviceId(1),
        DefinitionEdit::AddField {
            entry: key("bare"),
            value_type: FieldType::Float,
        },
    )
    .unwrap();
    edit::apply(&mut project, add).unwrap();
}

#[test]
fn a_label_reads_a_trigger_by_its_tag() {
    let project = imported();
    let (_, nil) = project
        .event_def(
            TrackId(1),
            &EventRef {
                device: DeviceId(1),
                key: key("nil"),
            },
        )
        .unwrap();
    let (_, impulse) = project
        .event_def(
            TrackId(1),
            &EventRef {
                device: DeviceId(1),
                key: key("impulse"),
            },
        )
        .unwrap();
    let (_, bare) = project
        .event_def(
            TrackId(1),
            &EventRef {
                device: DeviceId(1),
                key: key("bare"),
            },
        )
        .unwrap();
    assert_eq!(nil.signature_text(), "N");
    assert_eq!(impulse.signature_text(), "I");
    assert_eq!(bare.signature_text(), "no arguments");
}

/// A set with a track holding a clip that hits `/go`, whose event is Nil, and a second track
/// holding a bare `/go`.
fn two_tracks() -> Project {
    let mut p = Project {
        scenes: vec![Scene {
            id: SceneId(1),
            name: String::new(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        tracks: vec![
            Track::new(TrackId(1), "Source", 1),
            Track::new(TrackId(3), "Other", 1),
        ],
        ..Project::default()
    };
    edit::apply(
        &mut p,
        ProjectEdit::CreateClip {
            track: TrackId(1),
            slot: 0,
            length: BeatTime::from_beats(4).unwrap(),
        },
    )
    .unwrap();
    let hit = p
        .hit(TrackId(1), BeatTime::ZERO, relative("/go"), vec![])
        .unwrap();
    let event = hit.definition.clone();
    p.event_def_mut(TrackId(1), event.event().unwrap())
        .unwrap()
        .trigger_encoding = TriggerEncoding::Nil;
    p.event_def_mut(TrackId(1), event.event().unwrap())
        .unwrap()
        .description = "Go now".into();
    edit::apply(
        &mut p,
        ProjectEdit::AddEvent {
            track: TrackId(1),
            slot: 0,
            event: hit,
            carried: None,
        },
    )
    .unwrap();
    p.ensure_event(TrackId(3), relative("/go"), &[]);
    p.validate().unwrap();
    p
}

#[test]
fn a_copied_clip_keeps_its_events_trigger_instead_of_joining_a_bare_one() {
    let mut p = two_tracks();
    let source = &p[TrackId(1)];
    let clip = source.slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, source, &clip);
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: TrackId(3),
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    let pasted = &p[TrackId(3)].slots[0].clip.as_ref().unwrap().events[0];
    let (_, event) = p
        .event_def(TrackId(3), pasted.definition.event().unwrap())
        .unwrap();
    assert_eq!(event.trigger_encoding, TriggerEncoding::Nil);
    // The copy keeps what the source said about itself, beside the trigger.
    assert_eq!(event.description, "Go now");
    // The other track's own bare `/go` stays, and is not the one the clip plays.
    let events: Vec<_> = p[TrackId(3)]
        .surfaces(&p.definitions)
        .flat_map(|t| t.events())
        .map(|e| e.trigger_encoding)
        .collect();
    assert_eq!(events, [TriggerEncoding::Bare, TriggerEncoding::Nil]);
}

#[test]
fn a_duplicated_surface_carries_descriptions_sources_and_triggers_unchanged() {
    let mut project = imported();
    edit::apply(
        &mut project,
        ProjectEdit::DuplicateDevices {
            devices: vec![DeviceId(1)],
        },
    )
    .unwrap();
    let ids: Vec<_> = project.tracks[0]
        .devices
        .iter()
        .filter_map(Device::definition_id)
        .collect();
    assert_eq!(ids.len(), 2);
    let (a, b) = (
        project.definitions.get(ids[0]).unwrap(),
        project.definitions.get(ids[1]).unwrap(),
    );
    // A copy gets its own definition, equal in everything but its id.
    assert_ne!(a.id, b.id);
    assert_eq!(
        DefinitionData {
            id: a.id,
            ..(**b).clone()
        },
        (**a).clone()
    );
    assert_eq!(b.events[0].trigger_encoding, TriggerEncoding::Nil);
    assert_eq!(b.description, "Receiver geometry");
}
