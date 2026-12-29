use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

fn entry() -> EntryKey {
    EntryKey("point".into())
}
fn field(s: &str) -> FieldKey {
    FieldKey(s.into())
}
fn fixture() -> (Project, DeviceId, ParameterRef) {
    let mut p = Project::default();
    edit::apply(&mut p, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    p.tracks[0] = p.tracks[0].clone().with_probe();
    let track = p.tracks[0].id;
    edit::apply(
        &mut p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    )
    .unwrap();
    let device = p.tracks[0].devices[0].id;
    change(
        &mut p,
        device,
        DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/point".into()),
            name: "Point".into(),
        },
    );
    (
        p,
        device,
        ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey("point".into()),
        },
    )
}
fn change(p: &mut Project, device: DeviceId, edit: DefinitionEdit) {
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    edit::apply(p, edit).unwrap();
}
fn instance(p: &mut Project, device: DeviceId, edit: SurfaceEdit) {
    edit::apply(p, ProjectEdit::EditSurface { device, edit }).unwrap();
}
/// The value the Surface holds for `entry`'s argument `key`, if any.
fn held(p: &Project, device: DeviceId, entry: &EntryKey, key: &FieldKey) -> Option<f64> {
    p.surface_view(device)?
        .current(entry, key)
        .and_then(CurrentValue::number)
}
fn rejected(p: &mut Project, device: DeviceId, edit: DefinitionEdit) {
    let before = p.clone();
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    assert!(edit::apply(p, edit).is_err());
    assert_eq!(*p, before);
}

fn float_range_fixture(range: [f64; 2], parameter: bool) -> (Project, DeviceId) {
    let (mut p, device, _) = fixture();
    let surface = p.definition_of_mut(device).unwrap();
    let f = &mut surface.parameters[0].fields[0];
    f.range = Some(range);
    f.default = OscArgument::Float(range[0] as f32);
    if !parameter {
        let definition = surface.parameters.remove(0);
        surface.events.push(EventDef {
            key: definition.key,
            name: definition.name,
            path: definition.path,
            fields: definition.fields,
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
    }
    let values = &mut p.tracks[0].devices[0].surface_mut().unwrap().values;
    values.remove_entry(&entry());
    values.set_number(&entry(), &field("f1"), range[1]);
    p.validate().unwrap();
    (p, device)
}

#[test]
fn float_to_int_refuses_outside_and_single_value_ranges_atomically() {
    let min = f64::from(i32::MIN);
    let max = f64::from(i32::MAX);
    for parameter in [true, false] {
        for range in [
            [1e12, 2e12],
            [-2e12, -1e12],
            [max, max + 1.0],
            [min - 1.0, min],
        ] {
            let (mut p, device) = float_range_fixture(range, parameter);
            rejected(
                &mut p,
                device,
                DefinitionEdit::SetFieldType {
                    entry: entry(),
                    field: field("f1"),
                    value_type: FieldType::Int,
                },
            );
        }
    }
}

#[test]
fn float_to_int_clips_boundary_ranges_and_rounds_fractional_bounds_outward() {
    let min = f64::from(i32::MIN);
    let max = f64::from(i32::MAX);
    for parameter in [true, false] {
        for (range, expected, default, value) in [
            (
                [min - 1.0, min + 1.0],
                [min, min + 1.0],
                i32::MIN,
                min + 1.0,
            ),
            ([max - 1.0, max + 1.0], [max - 1.0, max], i32::MAX, max),
            ([-0.25, 0.25], [-1.0, 1.0], 0, 0.0),
        ] {
            let (mut p, device) = float_range_fixture(range, parameter);
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldType {
                    entry: entry(),
                    field: field("f1"),
                    value_type: FieldType::Int,
                },
            );
            let surface = p.definition_of(device).unwrap();
            let f = if parameter {
                &surface.parameters[0].fields[0]
            } else {
                &surface.events[0].fields[0]
            };
            assert_eq!(f.range, Some(expected));
            assert_eq!(f.value_type, FieldType::Int);
            assert_eq!(f.default, OscArgument::Int(default));
            assert_eq!(held(&p, device, &entry(), &field("f1")), Some(value));
            p.validate().unwrap();
        }
    }
}

#[test]
fn fields_have_frozen_keys_ordered_views_and_atomic_value_edits() {
    let (mut p, device, target) = fixture();
    for value_type in [FieldType::Int, FieldType::Bool] {
        change(
            &mut p,
            device,
            DefinitionEdit::AddField {
                entry: entry(),
                value_type,
            },
        );
    }
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldName {
            entry: entry(),
            field: field("f1"),
            name: "X".into(),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::MoveField {
            entry: entry(),
            field: field("f3"),
            to: 0,
        },
    );
    edit::apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: target.clone(),
            values: vec![(field("f1"), 0.75), (field("f2"), 0.8)],
        },
    )
    .unwrap();
    let values = p
        .parameter(&target)
        .unwrap()
        .fields
        .into_iter()
        .map(|f| (f.key.into_owned(), f.value))
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        vec![(field("f3"), 0.0), (field("f1"), 0.75), (field("f2"), 1.0)]
    );
    let fields = p
        .track(target.track)
        .unwrap()
        .fields(&p.definitions)
        .filter(|f| f.parameter.key.0 != DEVICE_ON)
        .collect::<Vec<_>>();
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[0].field, field("f3"));
    assert_eq!(fields[3].field, field("value"));
    assert_eq!(p.field(&fields[1]).unwrap().spec.name, "X");
    assert_eq!(p.field(&fields[1]).unwrap().value, 0.75);
    assert!(
        p.field(&FieldRef {
            parameter: target.clone(),
            field: field("unknown")
        })
        .is_none()
    );
    for values in [
        vec![],
        vec![(field("f1"), 0.2), (field("f1"), 0.3)],
        vec![(field("f1"), 0.2), (field("missing"), 0.0)],
        vec![(field("f1"), 0.2), (field("f2"), f64::NAN)],
    ] {
        let before = p.clone();
        assert!(
            edit::apply(
                &mut p,
                ProjectEdit::SetParameter {
                    target: target.clone(),
                    values
                }
            )
            .is_err()
        );
        assert_eq!(p, before);
    }
    change(
        &mut p,
        device,
        DefinitionEdit::RemoveField {
            entry: entry(),
            field: field("f2"),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::RemoveField {
            entry: entry(),
            field: field("f3"),
        },
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::RemoveField {
            entry: entry(),
            field: field("f1"),
        },
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::MoveField {
            entry: entry(),
            field: field("f1"),
            to: 1,
        },
    );
}

#[test]
fn type_control_matrix_and_bounds_apply_to_events_and_parameters() {
    let types = [
        FieldType::Float,
        FieldType::Int,
        FieldType::Bool,
        FieldType::String,
        FieldType::Colour,
    ];
    let controls = [
        Control::Slider,
        Control::Dial,
        Control::NumberBox,
        Control::Toggle,
        Control::Enum,
        Control::Text,
        Control::Colour,
    ];
    for parameter in [false, true] {
        for kind in types {
            for control in controls {
                let mut f = FieldDef::new(field("f1"), kind, parameter);
                f.control = control;
                if control == Control::Enum {
                    f.options = match kind {
                        FieldType::String => ["0", "1"]
                            .into_iter()
                            .map(|s| EnumOption {
                                label: s.into(),
                                value: OscArgument::String(s.into()),
                            })
                            .collect(),
                        FieldType::Float => vec![
                            EnumOption {
                                label: "Off".into(),
                                value: OscArgument::Float(0.0),
                            },
                            EnumOption {
                                label: "On".into(),
                                value: OscArgument::Float(1.0),
                            },
                        ],
                        FieldType::Int => vec![
                            EnumOption {
                                label: "Off".into(),
                                value: OscArgument::Int(0),
                            },
                            EnumOption {
                                label: "On".into(),
                                value: OscArgument::Int(1),
                            },
                        ],
                        FieldType::Colour => vec![EnumOption {
                            label: "Black".into(),
                            value: OscArgument::Colour(Rgba::BLACK),
                        }],
                        FieldType::Bool => vec![
                            EnumOption {
                                label: "Off".into(),
                                value: OscArgument::Bool(false),
                            },
                            EnumOption {
                                label: "On".into(),
                                value: OscArgument::Bool(true),
                            },
                        ],
                    };
                    f.default = f.options[0].value.clone();
                } else {
                    f.options.clear();
                }
                if control == Control::Colour && kind == FieldType::String {
                    f.default = OscArgument::String("#FF8800".into());
                    f.joint = parameter.then(|| JointControl::offered(&[f.clone()], 0).remove(0));
                }
                assert_eq!(
                    f.validate(parameter).is_ok(),
                    kind.controls(parameter, f.range.is_some())
                        .contains(&control),
                    "{kind:?} {control:?} parameter={parameter}"
                );
            }
        }
    }
    let mut f = FieldDef::new(field("f1"), FieldType::String, true);
    f.options.truncate(1);
    // One option suits a parameter as well as an event (format 18); none suits neither.
    f.validate(true).unwrap();
    f.validate(false).unwrap();
    let mut empty = f.clone();
    empty.options.clear();
    assert!(empty.validate(true).is_err());
    assert!(empty.validate(false).is_err());
    f.options[0].label = "different".into();
    assert!(f.validate(false).is_err());
    f = FieldDef::new(field("f1"), FieldType::Float, true);
    f.range = Some([0.0, f64::MAX]);
    assert!(f.validate(true).is_err());
    f.range = Some([0.0, 1.0]);
    f.default = OscArgument::Float(f32::INFINITY);
    assert!(f.validate(true).is_err());
    f.default = OscArgument::Int(0);
    assert!(f.validate(true).is_err());
}

#[test]
fn definition_edits_cover_controls_defaults_options_ranges_and_thresholds() {
    let (mut p, device, target) = fixture();
    let key = field("f1");
    edit::apply(&mut p, ProjectEdit::set_value(target.clone(), 0.123456789)).unwrap();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldControl {
            entry: entry(),
            field: key.clone(),
            control: Control::Dial,
        },
    );
    assert_eq!(p.parameter(&target).unwrap().fields[0].value, 0.123456789);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: key.clone(),
            range: Some([-2.0, 3.0]),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: key.clone(),
            default: OscArgument::Float(2.0),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldThreshold {
            entry: entry(),
            field: key.clone(),
            threshold: 0.5,
        },
    );
    assert_eq!(
        p.field(&FieldRef {
            parameter: target.clone(),
            field: key.clone()
        })
        .unwrap()
        .threshold,
        0.5
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::SetFieldThreshold {
            entry: entry(),
            field: key.clone(),
            threshold: -1.0,
        },
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: key.clone(),
            range: None,
        },
    );
    // A Default past the range lands, and Max moves out to it (the range was -2 to 3).
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: key.clone(),
            default: OscArgument::Float(4.0),
        },
    );
    let spec = p.parameter(&target).unwrap().fields[0].spec.clone();
    assert_eq!((spec.min, spec.max), (-2.0, 4.0));
    for edit in [
        DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: key.clone(),
            default: OscArgument::Float(2.0),
        },
        DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: key.clone(),
            range: Some([-2.0, 3.0]),
        },
    ] {
        change(&mut p, device, edit);
    }
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldControl {
            entry: entry(),
            field: key.clone(),
            control: Control::Enum,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldOptions {
            entry: entry(),
            field: key.clone(),
            options: vec![
                EnumOption {
                    label: "Low".into(),
                    value: OscArgument::Float(-2.0),
                },
                EnumOption {
                    label: "High".into(),
                    value: OscArgument::Float(3.0),
                },
            ],
        },
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::SetFieldOptions {
            entry: entry(),
            field: key.clone(),
            options: vec![],
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: key.clone(),
            value_type: FieldType::String,
        },
    );
    let t = p.definition_of(device).unwrap();
    let f = &t.parameters[0].fields[0];
    assert_eq!(f.key, key);
    assert_eq!(f.control, Control::Enum);
    assert_eq!(f.options[0].value, OscArgument::String("-2.00".into()));
    assert_eq!(f.options[0].label, "-2.00");
    rejected(
        &mut p,
        device,
        DefinitionEdit::SetFieldControl {
            entry: entry(),
            field: key.clone(),
            control: Control::Toggle,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: key.clone(),
            value_type: FieldType::Bool,
        },
    );
    let t = p.definition_of(device).unwrap();
    assert_eq!(t.parameters[0].fields[0].control, Control::Toggle);
}

#[test]
fn new_events_can_grow_to_sixteen_fields_but_no_further() {
    let (mut p, device, _) = fixture();
    let entry = EntryKey("cue".into());
    change(
        &mut p,
        device,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: String::new(),
        },
    );
    for _ in 0..16 {
        change(
            &mut p,
            device,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Int,
            },
        );
    }
    rejected(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Int,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::RemoveField {
            entry: entry.clone(),
            field: field("f16"),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry,
            value_type: FieldType::Int,
        },
    );
}

#[test]
fn enum_option_edits_preserve_the_wire_value_or_fall_back_to_the_default() {
    for kind in [FieldType::Float, FieldType::Int, FieldType::String] {
        let option = |name: &str, value: i32| EnumOption {
            label: name.into(),
            value: match kind {
                FieldType::Float => OscArgument::Float(value as f32),
                FieldType::Int => OscArgument::Int(value),
                FieldType::String => OscArgument::String(name.into()),
                FieldType::Bool | FieldType::Colour => unreachable!(),
            },
        };
        let wide = option("Wide", 10);
        let mid = option("Mid", 20);
        let narrow = option("Narrow", 30);
        let extra = option("Extra", 40);
        for (options, default, expected) in [
            // Removing, reordering or inserting before Mid keeps its wire value.
            (
                vec![mid.clone(), narrow.clone()],
                narrow.clone(),
                mid.clone(),
            ),
            (
                vec![narrow.clone(), wide.clone(), mid.clone()],
                narrow.clone(),
                mid.clone(),
            ),
            (
                vec![extra.clone(), wide.clone(), mid.clone(), narrow.clone()],
                narrow.clone(),
                mid.clone(),
            ),
            // Removing Mid selects the retained default, even away from index zero.
            (
                vec![wide.clone(), narrow.clone()],
                narrow.clone(),
                narrow.clone(),
            ),
            // Removing both Mid and the default resolves the default to the first option.
            (
                vec![extra.clone(), wide.clone()],
                narrow.clone(),
                extra.clone(),
            ),
            // Removing only the default still preserves Mid.
            (
                vec![extra.clone(), mid.clone()],
                narrow.clone(),
                mid.clone(),
            ),
        ] {
            let (mut p, device, target) = fixture();
            let t = p.definition_of_mut(device).unwrap();
            let f = &mut t.parameters[0].fields[0];
            f.value_type = kind;
            f.control = Control::Enum;
            f.range = if kind == FieldType::String {
                None
            } else {
                Some([0.0, 100.0])
            };
            f.options = vec![wide.clone(), mid.clone(), narrow.clone()];
            f.default = default.value.clone();
            let values = &mut p.tracks[0].devices[0].surface_mut().unwrap().values;
            values.set_number(&entry(), &field("f1"), 1.0);
            p.validate().unwrap();
            let expected_index = options.iter().position(|o| *o == expected).unwrap() as f64;
            let expected_default = if options.contains(&default) {
                default.value
            } else {
                options[0].value.clone()
            };
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldOptions {
                    entry: entry(),
                    field: field("f1"),
                    options,
                },
            );
            let view = p.parameter(&target).unwrap();
            assert_eq!(view.fields[0].value, expected_index);
            assert_eq!(
                view.fields[0].argument(view.fields[0].value),
                Some(expected.value)
            );
            let t = p.definition_of(device).unwrap();
            assert_eq!(t.parameters[0].fields[0].default, expected_default);
        }
    }
}

#[test]
fn field_limits_keys_and_format_seven_round_trip() {
    let (mut p, device, _) = fixture();
    for _ in 1..16 {
        change(
            &mut p,
            device,
            DefinitionEdit::AddField {
                entry: entry(),
                value_type: FieldType::Float,
            },
        );
    }
    rejected(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry: entry(),
            value_type: FieldType::Float,
        },
    );
    let t = p.definition_of(device).unwrap();
    assert_eq!(t.parameters[0].fresh_field_key(""), field("f17"));
    assert_eq!(
        t.parameters[0].fresh_field_key("Name Here"),
        field("name-here")
    );
    let mut fields = t.parameters[0].fields.clone();
    fields[0].name = "Renamed".into();
    assert_eq!(fields[0].display_name(2), "Renamed");
    assert_eq!(fields[1].display_name(1), "Arg 2");
    fields[1].key = fields[0].key.clone();
    assert!(FieldDef::validate_fields(&fields, true).is_err());
    for key in ["", "Upper", "a.b", "é"] {
        assert!(field(key).validate().is_err());
    }
    assert!(FieldDef::validate_fields(&[], true).is_err());
    FieldDef::validate_fields(&[], false).unwrap();
    let path = std::env::temp_dir().join(format!(
        "qtable-target-fields-{}.qtable",
        std::process::id()
    ));
    qtable_engine::file::save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let loaded = qtable_engine::file::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(p, loaded);
    assert!(text.contains("fields:"));
}

#[test]
fn event_field_moves_and_retypes_follow_keys_without_rewriting_hit_defaults() {
    let mut p = qtable_engine::file::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v6-lanes.ron"
    ))
    .unwrap();
    let track = TrackId(1);
    let reference = p
        .track(track)
        .unwrap()
        .slots
        .iter()
        .filter_map(|s| s.clip.as_ref())
        .flat_map(|c| &c.events)
        .find(|e| !e.arguments.is_empty())
        .unwrap()
        .definition
        .clone();
    let (device, entry) = (
        reference.event().unwrap().device,
        reference.event().unwrap().key.clone(),
    );
    change(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Int,
        },
    );
    let before: Vec<_> = p
        .track(track)
        .unwrap()
        .slots
        .iter()
        .filter_map(|s| s.clip.as_ref())
        .flat_map(|c| &c.events)
        .filter(|e| e.definition == reference)
        .map(|e| e.arguments.clone())
        .collect();
    change(
        &mut p,
        device,
        DefinitionEdit::MoveField {
            entry: entry.clone(),
            field: field("f1"),
            to: 1,
        },
    );
    let after: Vec<_> = p
        .track(track)
        .unwrap()
        .slots
        .iter()
        .filter_map(|s| s.clip.as_ref())
        .flat_map(|c| &c.events)
        .filter(|e| e.definition == reference)
        .map(|e| e.arguments.clone())
        .collect();
    for (before, after) in before.iter().zip(&after) {
        assert_eq!(after[0], before[1]);
        assert_eq!(after[1], before[0]);
    }
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldType {
            entry: entry.clone(),
            field: field("f1"),
            value_type: FieldType::String,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry: entry.clone(),
            field: field("f1"),
            default: OscArgument::String("future hits".into()),
        },
    );
    for (before, hit) in before.iter().zip(
        p.track(track)
            .unwrap()
            .slots
            .iter()
            .filter_map(|s| s.clip.as_ref())
            .flat_map(|c| &c.events)
            .filter(|e| e.definition == reference),
    ) {
        assert_eq!(
            hit.arguments[1],
            before[0].clone().convert(FieldType::String)
        );
    }
    assert_eq!(
        p.event_def(track, reference.event().unwrap())
            .unwrap()
            .1
            .fields[1]
            .default,
        OscArgument::String("future hits".into())
    );
    rejected(
        &mut p,
        device,
        DefinitionEdit::SetFieldThreshold {
            entry: entry.clone(),
            field: field("f1"),
            threshold: 0.1,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::RemoveField {
            entry,
            field: field("f1"),
        },
    );
    p.validate().unwrap();
}

#[test]
fn entering_string_enum_seeds_named_options() {
    let (mut p, device, target) = fixture();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: field("f1"),
            default: OscArgument::Float(0.25),
        },
    );
    edit::apply(&mut p, ProjectEdit::set_value(target.clone(), 0.75)).unwrap();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: field("f1"),
            value_type: FieldType::String,
        },
    );
    let view = p.parameter(&target).unwrap();
    assert_eq!(view.fields[0].control, Control::Enum);
    assert_eq!(
        view.fields[0].options[0].value,
        OscArgument::String("One".into())
    );
    assert_eq!(
        view.fields[0].options[1].value,
        OscArgument::String("Two".into())
    );
    assert_eq!(view.fields[0].value, 0.0);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldOptions {
            entry: entry(),
            field: field("f1"),
            options: vec![
                EnumOption {
                    label: "off".into(),
                    value: OscArgument::String("off".into()),
                },
                EnumOption {
                    label: "on".into(),
                    value: OscArgument::String("on".into()),
                },
            ],
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: field("f1"),
            value_type: FieldType::Bool,
        },
    );
    let view = p.parameter(&target).unwrap();
    assert_eq!(view.fields[0].control, Control::Toggle);
    assert_eq!(view.fields[0].value, 0.0);
    assert_eq!(view.fields[0].spec.default, 0.0);
}

#[test]
fn enum_values_must_be_unique_in_models_and_edits() {
    for parameter in [false, true] {
        for kind in [FieldType::Float, FieldType::Int, FieldType::String] {
            let (mut p, device, _) = fixture();
            let t = p.definition_of_mut(device).unwrap();
            let mut f = FieldDef::new(field("f1"), kind, parameter);
            f.control = Control::Enum;
            if !parameter && kind != FieldType::String {
                f.range = Some([0.0, 1.0]);
            }
            let value = kind.default_argument();
            f.default = value.clone();
            f.options = vec![
                EnumOption {
                    label: "".into(),
                    value: value.clone(),
                },
                EnumOption {
                    label: "".into(),
                    value,
                },
            ];
            assert_eq!(
                f.validate(parameter).unwrap_err().0,
                "Enum option values must be unique"
            );
            let options = f.options.clone();
            f.options[1] = EnumOption {
                label: "1".into(),
                value: match kind {
                    FieldType::Float => OscArgument::Float(1.0),
                    FieldType::Int => OscArgument::Int(1),
                    FieldType::String => OscArgument::String("1".into()),
                    FieldType::Bool | FieldType::Colour => unreachable!(),
                },
            };
            if parameter {
                t.parameters[0].fields[0] = f;
            } else {
                t.parameters.clear();
                t.events.push(EventDef {
                    key: entry(),
                    name: String::new(),
                    path: OscAddress::Relative("/point".into()),
                    fields: vec![f],
                    description: String::new(),
                    source: None,
                    trigger_encoding: Default::default(),
                });
            }
            let values = &mut p.tracks[0].devices[0].surface_mut().unwrap().values;
            values.remove_entry(&entry());
            p.seed_values();
            p.validate().unwrap();
            let before = p.clone();
            let edit = DefinitionEdit::SetFieldOptions {
                entry: entry(),
                field: field("f1"),
                options,
            };
            let edit = ProjectEdit::edit_definition_of(&p, device, edit).unwrap();
            let error = edit::apply(&mut p, edit).unwrap_err();
            assert_eq!(error.0, "Enum option values must be unique");
            assert_eq!(p, before);
        }
    }
}

#[test]
fn retyping_non_enums_to_string_uses_fresh_defaults() {
    for (kind, default, expected) in [
        (FieldType::Float, OscArgument::Float(0.0), "Two"),
        (FieldType::Int, OscArgument::Int(1), "Two"),
    ] {
        let (mut p, device, target) = fixture();
        change(
            &mut p,
            device,
            DefinitionEdit::SetFieldType {
                entry: entry(),
                field: field("f1"),
                value_type: kind,
            },
        );
        change(
            &mut p,
            device,
            DefinitionEdit::SetFieldDefault {
                entry: entry(),
                field: field("f1"),
                default,
            },
        );
        edit::apply(&mut p, ProjectEdit::set_value(target.clone(), 1.0)).unwrap();
        if kind == FieldType::Float {
            edit::apply(&mut p, ProjectEdit::set_value(target.clone(), 0.0)).unwrap();
        }
        change(
            &mut p,
            device,
            DefinitionEdit::SetFieldType {
                entry: entry(),
                field: field("f1"),
                value_type: FieldType::String,
            },
        );
        let view = p.parameter(&target).unwrap();
        assert_eq!(view.fields[0].options.len(), 2);
        assert_eq!(view.fields[0].options[1].label, expected);
        assert_eq!(
            view.fields[0].options[1].value,
            OscArgument::String(expected.into())
        );
        assert_eq!(view.fields[0].value, 0.0);
        p.validate().unwrap();
    }
}

#[test]
fn new_enums_use_spelled_labels_and_one_based_typed_values() {
    for parameter in [true, false] {
        for kind in [FieldType::Float, FieldType::Int, FieldType::String] {
            let (mut p, device) = float_range_fixture([0.0, 127.0], parameter);
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldType {
                    entry: entry(),
                    field: field("f1"),
                    value_type: kind,
                },
            );
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldControl {
                    entry: entry(),
                    field: field("f1"),
                    control: Control::Enum,
                },
            );
            let t = p.definition_of(device).unwrap();
            let f = if parameter {
                &t.parameters[0].fields[0]
            } else {
                &t.events[0].fields[0]
            };
            let expected = match kind {
                FieldType::Float => [OscArgument::Float(1.0), OscArgument::Float(2.0)],
                FieldType::Int => [OscArgument::Int(1), OscArgument::Int(2)],
                FieldType::String => [
                    OscArgument::String("One".into()),
                    OscArgument::String("Two".into()),
                ],
                FieldType::Bool | FieldType::Colour => unreachable!(),
            };
            assert_eq!(
                f.options
                    .iter()
                    .map(|o| o.label.as_str())
                    .collect::<Vec<_>>(),
                ["One", "Two"]
            );
            assert_eq!(
                f.options
                    .iter()
                    .map(|o| o.value.clone())
                    .collect::<Vec<_>>(),
                expected
            );
            assert_eq!(f.default, expected[0]);
            let view = p.surface_view(device).unwrap();
            assert_eq!(view.current_argument(&entry(), f), expected[0]);
            p.validate().unwrap();
        }
    }
    let f = FieldDef::new(field("f1"), FieldType::String, true);
    assert_eq!(f.options[0].label, "One");
    assert_eq!(f.options[1].label, "Two");
    f.validate(true).unwrap();
}

#[test]
fn generated_enum_options_spell_through_twenty_then_use_digits() {
    let labels = [
        "One",
        "Two",
        "Three",
        "Four",
        "Five",
        "Six",
        "Seven",
        "Eight",
        "Nine",
        "Ten",
        "Eleven",
        "Twelve",
        "Thirteen",
        "Fourteen",
        "Fifteen",
        "Sixteen",
        "Seventeen",
        "Eighteen",
        "Nineteen",
        "Twenty",
        "21",
        "22",
    ];
    for kind in [FieldType::Float, FieldType::Int, FieldType::String] {
        let mut options = Vec::new();
        for (index, label) in labels.iter().enumerate() {
            let option = EnumOption::next_unused(kind, &options).unwrap();
            assert_eq!(option.label, *label);
            assert_eq!(
                option.value,
                match kind {
                    FieldType::Float => OscArgument::Float((index + 1) as f32),
                    FieldType::Int => OscArgument::Int((index + 1) as i32),
                    FieldType::String => OscArgument::String((*label).into()),
                    FieldType::Bool | FieldType::Colour => unreachable!(),
                }
            );
            options.push(option);
        }
        let removed = options.remove(9);
        options.reverse();
        assert_eq!(EnumOption::next_unused(kind, &options).unwrap(), removed);
        options.push(removed);
        assert_eq!(EnumOption::next_unused(kind, &options).unwrap().label, "23");
    }
    assert_eq!(EnumOption::next_unused(FieldType::Bool, &[]), None);
}

#[test]
fn slider_and_dial_on_an_unranged_event_number_switch_on_a_range_and_clamp() {
    for (kind, range, default, current, clamped) in [
        (
            FieldType::Float,
            // The first range stretches to hold the Default: 0 to 1 became 0 to 2.5.
            [0.0, 2.5],
            OscArgument::Float(2.5),
            OscArgument::Float(-3.0),
            (OscArgument::Float(2.5), OscArgument::Float(0.0)),
        ),
        (
            FieldType::Int,
            [0.0, 500.0],
            OscArgument::Int(500),
            OscArgument::Int(60),
            (OscArgument::Int(500), OscArgument::Int(60)),
        ),
    ] {
        for control in [Control::Slider, Control::Dial] {
            let (mut p, device, _) = fixture();
            let entry = EntryKey("cue".into());
            change(
                &mut p,
                device,
                DefinitionEdit::AddEvent {
                    path: OscAddress::Relative("/cue".into()),
                    name: String::new(),
                },
            );
            change(
                &mut p,
                device,
                DefinitionEdit::AddField {
                    entry: entry.clone(),
                    value_type: kind,
                },
            );
            let t = p.definition_of(device).unwrap();
            let f = &t.events[0].fields[0];
            assert_eq!((f.control, f.range), (Control::NumberBox, None));
            assert_eq!(
                kind.controls(false, false),
                [
                    Control::Slider,
                    Control::Dial,
                    Control::NumberBox,
                    Control::Toggle,
                    Control::Enum
                ]
            );
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldDefault {
                    entry: entry.clone(),
                    field: field("f1"),
                    default: default.clone(),
                },
            );
            instance(
                &mut p,
                device,
                SurfaceEdit::SetFieldValue {
                    entry: entry.clone(),
                    field: field("f1"),
                    value: current.clone(),
                },
            );
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldControl {
                    entry: entry.clone(),
                    field: field("f1"),
                    control,
                },
            );
            let t = p.definition_of(device).unwrap();
            let f = &t.events[0].fields[0];
            assert_eq!((f.control, f.range), (control, Some(range)));
            let view = p.surface_view(device).unwrap();
            assert_eq!(
                (f.default.clone(), view.current_argument(&entry, f)),
                clamped
            );
            // Turning the range off falls back to a Number box.
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldRange {
                    entry,
                    field: field("f1"),
                    range: None,
                },
            );
            let t = p.definition_of(device).unwrap();
            let f = &t.events[0].fields[0];
            assert_eq!((f.control, f.range), (Control::NumberBox, None));
            p.validate().unwrap();
        }
    }
}

#[test]
fn a_parameter_keeps_its_range_when_the_control_changes_to_slider_or_dial() {
    let (mut p, device, target) = fixture();
    for control in [Control::Dial, Control::Slider] {
        change(
            &mut p,
            device,
            DefinitionEdit::SetFieldControl {
                entry: entry(),
                field: field("f1"),
                control,
            },
        );
        let f = &p.parameter(&target).unwrap().fields[0];
        assert_eq!((f.control, f.spec.min, f.spec.max), (control, 0.0, 1.0));
    }
}

#[test]
fn parameter_edits_preserve_reports_snapshots_and_revision_on_rejection() {
    use qtable_engine::{
        edit::EditReport,
        engine::{Command, Engine},
    };
    let (mut project, device, target) = fixture();
    change(
        &mut project,
        device,
        DefinitionEdit::AddField {
            entry: entry(),
            value_type: FieldType::Bool,
        },
    );
    let mut engine = Engine::new(project).unwrap();
    let before = engine.project().clone();
    for values in [
        vec![],
        vec![(field("f1"), 0.2), (field("f1"), 0.3)],
        vec![(field("f1"), 0.2), (field("missing"), 0.0)],
        vec![(field("f1"), 0.2), (field("f2"), f64::NAN)],
        vec![(field("f1"), 0.2), (field("f2"), f64::INFINITY)],
    ] {
        assert!(
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target: target.clone(),
                    values,
                }))
                .is_err()
        );
        assert_eq!(engine.project(), &before);
        assert_eq!(engine.project_revision(), 0);
    }
    for target in [
        ParameterRef {
            key: ParameterKey("missing".into()),
            ..target.clone()
        },
        ParameterRef {
            track: TrackId(999),
            ..target.clone()
        },
        ParameterRef {
            device: DeviceRef::Chain(DeviceId(999)),
            ..target.clone()
        },
    ] {
        assert!(
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target,
                    values: vec![(field("f1"), 0.2)],
                }))
                .is_err()
        );
        assert_eq!(engine.project(), &before);
        assert_eq!(engine.project_revision(), 0);
    }
    // Both accepted changes and unchanged resets count once for unsaved tracking.
    for revision in 1..=2 {
        let report = engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: target.clone(),
                values: vec![(field("f1"), 0.75), (field("f2"), 0.8)],
            }))
            .unwrap();
        assert_eq!(report, EditReport::default());
        assert_eq!(engine.project_revision(), revision);
        let mut expected = before.clone();
        let values = &mut expected.tracks[0].devices[0].surface_mut().unwrap().values;
        values.set_number(&entry(), &field("f1"), 0.75);
        values.set_number(&entry(), &field("f2"), 1.0);
        assert_eq!(engine.project(), &expected);
        // A client's saved snapshot must remain suitable for restoring the old values.
        assert_eq!(before.parameter(&target).unwrap().fields[0].value, 0.0);
    }
    let volume = ParameterRef::probe_level(target.track);
    let before_volume = engine.project().clone();
    assert!(
        engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: volume.clone(),
                values: vec![(field("value"), f64::NAN)],
            }))
            .is_err()
    );
    assert_eq!(engine.project(), &before_volume);
    assert_eq!(engine.project_revision(), 2);
    assert_eq!(
        engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: volume,
                values: vec![(field("value"), 0.4)],
            }))
            .unwrap(),
        EditReport::default()
    );
    assert_eq!(engine.project_revision(), 3);
    assert_eq!(engine.project().tracks[0].probe().level, 0.4);
    engine
        .execute(Command::LoadProject(before.clone()))
        .unwrap();
    assert_eq!(engine.project(), &before);
    assert_eq!(engine.project_revision(), 4);
}

/// A String parameter on the Enum control, holding `labels` as its options.
fn string_enum(labels: &[&str]) -> (Project, DeviceId, ParameterRef) {
    let (mut p, device, target) = fixture();
    let options = labels
        .iter()
        .map(|label| EnumOption {
            label: (*label).into(),
            value: OscArgument::String((*label).into()),
        })
        .collect();
    for edit in [
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: field("f1"),
            value_type: FieldType::String,
        },
        DefinitionEdit::SetFieldOptions {
            entry: entry(),
            field: field("f1"),
            options,
        },
    ] {
        change(&mut p, device, edit);
    }
    (p, device, target)
}

/// Retype the String Enum's argument to `kind` through the engine, so one undo step covers it:
/// the project after, and whether one undo restored the project before.
fn retype_through_engine(p: Project, device: DeviceId, kind: FieldType) -> (Project, bool) {
    let mut engine = Engine::new(p.clone()).unwrap();
    let edit = DefinitionEdit::SetFieldType {
        entry: entry(),
        field: field("f1"),
        value_type: kind,
    };
    let edit = ProjectEdit::edit_definition_of(&p, device, edit).unwrap();
    engine
        .execute(Command::Edit(edit))
        .expect("a type change is never refused");
    let after = engine.project().clone();
    after.validate().unwrap();
    engine.execute(Command::Undo).unwrap();
    (after, engine.project() == &p && !engine.can_undo())
}

fn default_of(p: &Project, device: DeviceId) -> OscArgument {
    p.definition_of(device).unwrap().parameters[0].fields[0]
        .default
        .clone()
}

fn options_of(p: &Project, target: &ParameterRef) -> Vec<(String, OscArgument)> {
    p.parameter(target).unwrap().fields[0]
        .options
        .iter()
        .map(|o| (o.label.clone(), o.value.clone()))
        .collect()
}

#[test]
fn a_string_enum_retyped_to_a_number_keeps_its_labels_and_numbers_them() {
    for (kind, one, two) in [
        (FieldType::Int, OscArgument::Int(1), OscArgument::Int(2)),
        (
            FieldType::Float,
            OscArgument::Float(1.0),
            OscArgument::Float(2.0),
        ),
    ] {
        // The seeded options, One and Two, parse as no number: they take 1 and 2.
        let (p, device, target) = string_enum(&["One", "Two"]);
        let (after, undone) = retype_through_engine(p, device, kind);
        assert_eq!(
            options_of(&after, &target),
            [("One".to_string(), one.clone()), ("Two".to_string(), two)]
        );
        assert_eq!(
            after.parameter(&target).unwrap().fields[0].control,
            Control::Enum
        );
        assert_eq!(default_of(&after, device), one);
        assert!(undone, "one undo restores the String Enum");
    }
}

#[test]
fn a_string_enum_whose_labels_are_numbers_keeps_those_numbers() {
    for kind in [FieldType::Int, FieldType::Float] {
        let (p, device, target) = string_enum(&["10", "20"]);
        let (after, undone) = retype_through_engine(p, device, kind);
        let number = |n: i32| match kind {
            FieldType::Int => OscArgument::Int(n),
            _ => OscArgument::Float(n as f32),
        };
        assert_eq!(
            options_of(&after, &target),
            [
                ("10".to_string(), number(10)),
                ("20".to_string(), number(20))
            ]
        );
        assert!(undone);
    }
}

#[test]
fn a_string_enum_with_labels_that_are_not_all_distinct_numbers_is_numbered_from_one() {
    for labels in [
        // One label that is no number.
        vec!["1", "x"],
        // Two labels that parse to one number.
        vec!["1", "1.0"],
        // Fractions cannot stay Int values, and 2 appears twice once rounded.
        vec!["1.6", "2"],
    ] {
        let (p, device, target) = string_enum(&labels);
        let (after, undone) = retype_through_engine(p, device, FieldType::Int);
        let expected = labels
            .iter()
            .zip(1..)
            .map(|(label, n)| ((*label).to_string(), OscArgument::Int(n)))
            .collect::<Vec<_>>();
        assert_eq!(options_of(&after, &target), expected, "{labels:?}");
        assert!(undone);
    }
}

#[test]
fn a_float_enum_retyped_to_int_never_collapses_two_options_into_one() {
    let (mut p, device, target) = fixture();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldControl {
            entry: entry(),
            field: field("f1"),
            control: Control::Enum,
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldOptions {
            entry: entry(),
            field: field("f1"),
            options: [("low", 1.2), ("high", 1.4)]
                .map(|(label, v)| EnumOption {
                    label: label.into(),
                    value: OscArgument::Float(v),
                })
                .to_vec(),
        },
    );
    let (after, undone) = retype_through_engine(p, device, FieldType::Int);
    assert_eq!(
        options_of(&after, &target),
        [
            ("low".to_string(), OscArgument::Int(1)),
            ("high".to_string(), OscArgument::Int(2))
        ]
    );
    assert!(undone);
}

#[test]
fn the_chosen_option_and_the_default_follow_their_label_through_a_retype() {
    let (mut p, device, target) = string_enum(&["10", "20", "30"]);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: field("f1"),
            default: OscArgument::String("20".into()),
        },
    );
    edit::apply(&mut p, ProjectEdit::set_value(target.clone(), 1.0)).unwrap();
    let (after, _) = retype_through_engine(p, device, FieldType::Float);
    assert_eq!(default_of(&after, device), OscArgument::Float(20.0));
    assert_eq!(after.parameter(&target).unwrap().fields[0].value, 1.0);
}

/// The envelopes fixture: Surface `DeviceId(1)` on track 1, whose event `cue` and parameter
/// `values` each have a String Enum argument `choice` with options One and Two. Clip 0 holds a
/// `cue` hit choosing One and an envelope on `values`' `choice`.
fn enum_content_fixture() -> Project {
    qtable_engine::file::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v8-envelopes.ron"
    ))
    .unwrap()
}

fn retype_choice(p: &mut Project, entry: &str, kind: FieldType) {
    change(
        p,
        DeviceId(1),
        DefinitionEdit::SetFieldType {
            entry: EntryKey(entry.into()),
            field: field("choice"),
            value_type: kind,
        },
    );
    p.validate().unwrap();
}

#[test]
fn an_enum_retype_keeps_the_option_each_clip_hit_chose() {
    let number = |kind: FieldType, n: i32| match kind {
        FieldType::Int => OscArgument::Int(n),
        _ => OscArgument::Float(n as f32),
    };
    // Word labels number from 1; labels that are not all distinct numbers number by position,
    // so the option labelled "1" takes 2.
    for (labels, kind, expected) in [
        (vec!["One", "Two"], FieldType::Int, vec![1, 2]),
        (vec!["One", "Two"], FieldType::Float, vec![1, 2]),
        (vec!["loud", "1", "2"], FieldType::Int, vec![1, 2, 3]),
    ] {
        let mut p = enum_content_fixture();
        change(
            &mut p,
            DeviceId(1),
            DefinitionEdit::SetFieldOptions {
                entry: EntryKey("cue".into()),
                field: field("choice"),
                options: labels
                    .iter()
                    .map(|label| EnumOption {
                        label: (*label).into(),
                        value: OscArgument::String((*label).into()),
                    })
                    .collect(),
            },
        );
        // One hit on each option, in order.
        let clip = p.tracks[1].slots[0].clip.as_mut().unwrap();
        let hit = clip.events[0].clone();
        clip.events.retain(|e| e.definition != hit.definition);
        for (i, label) in labels.iter().enumerate() {
            let mut hit = hit.clone();
            hit.position = BeatTime::from_beats(i as u64).unwrap();
            hit.arguments[3] = OscArgument::String((*label).into());
            clip.events.push(hit);
        }
        retype_choice(&mut p, "cue", kind);
        let chosen: Vec<_> = p.tracks[1].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .events
            .iter()
            .filter(|e| e.definition == hit.definition)
            .map(|e| e.arguments[3].clone())
            .collect();
        let expected: Vec<_> = expected.into_iter().map(|n| number(kind, n)).collect();
        assert_eq!(chosen, expected, "{labels:?} to {kind:?}");
    }
}

#[test]
fn an_enum_retype_keeps_the_option_each_envelope_point_chose() {
    for kind in [FieldType::Int, FieldType::Float] {
        let mut p = enum_content_fixture();
        let choice = |p: &Project| -> Vec<f64> {
            p.tracks[1].slots[0]
                .clip
                .as_ref()
                .unwrap()
                .lanes
                .iter()
                .filter_map(Lane::envelope)
                .find(|e| e.target.field == field("choice"))
                .unwrap()
                .points
                .iter()
                .map(|point| point.value)
                .collect()
        };
        let before = choice(&p);
        assert!(before.contains(&1.0), "the fixture's envelope reaches Two");
        retype_choice(&mut p, "values", kind);
        assert_eq!(choice(&p), before, "to {kind:?}");
    }
}

#[test]
fn a_typed_bound_slides_the_other_and_arrows_stop_a_step_short() {
    // From 0 to 1: Min 10 gives 10 to 11, then Max 20 gives 10 to 20.
    assert_eq!(slide_range([0.0, 1.0], RangeEnd::Min, 10.0), [10.0, 11.0]);
    assert_eq!(slide_range([10.0, 11.0], RangeEnd::Max, 20.0), [10.0, 20.0]);
    // The other order: Max -5 slides Min down, and Min -10 then fits.
    assert_eq!(slide_range([0.0, 1.0], RangeEnd::Max, -5.0), [-6.0, -5.0]);
    assert_eq!(
        slide_range([-6.0, -5.0], RangeEnd::Min, -10.0),
        [-10.0, -5.0]
    );
    // Meeting the other bound counts as passing it; a bound that fits moves nothing else.
    assert_eq!(slide_range([0.0, 4.0], RangeEnd::Min, 4.0), [4.0, 8.0]);
    assert_eq!(slide_range([0.0, 4.0], RangeEnd::Min, -2.0), [-2.0, 4.0]);
    // A pair with no usable width slides by 1, and a non-finite number stays non-finite.
    assert_eq!(slide_range([3.0, 3.0], RangeEnd::Max, 1.0), [0.0, 1.0]);
    assert!(!slide_range([0.0, 1.0], RangeEnd::Min, f64::NAN)[0].is_finite());
    // Arrows: a hundredth of the span, or 1 for whole numbers, stopping one step short.
    assert_eq!(
        bound_arrow_limits([0.0, 1.0], RangeEnd::Min, false),
        (-f64::MAX, 0.99, 0.01)
    );
    assert_eq!(
        bound_arrow_limits([0.0, 200.0], RangeEnd::Max, false),
        (2.0, f64::MAX, 2.0)
    );
    assert_eq!(
        bound_arrow_limits([0.0, 127.0], RangeEnd::Max, true),
        (1.0, f64::from(i32::MAX), 1.0)
    );
}

#[test]
fn a_range_pair_with_min_above_max_is_still_refused() {
    let (mut p, device) = float_range_fixture([0.0, 1.0], true);
    for range in [[5.0, 2.0], [3.0, 3.0]] {
        rejected(
            &mut p,
            device,
            DefinitionEdit::SetFieldRange {
                entry: entry(),
                field: field("f1"),
                range: Some(range),
            },
        );
    }
}

#[test]
fn a_default_outside_the_range_moves_the_nearer_bound_in_one_edit() {
    for (default, expected) in [(64.0, [0.0, 64.0]), (-5.0, [-5.0, 1.0]), (0.5, [0.0, 1.0])] {
        let (mut p, device) = float_range_fixture([0.0, 1.0], true);
        let edit = DefinitionEdit::SetFieldDefault {
            entry: entry(),
            field: field("f1"),
            default: OscArgument::Float(default as f32),
        };
        let edit = ProjectEdit::edit_definition_of(&p, device, edit).unwrap();
        let report = edit::apply(&mut p, edit).unwrap();
        let f = &p.definition_of(device).unwrap().parameters[0].fields[0];
        assert_eq!(f.range, Some(expected), "{default}");
        assert_eq!(f.default, OscArgument::Float(default as f32));
        assert_eq!(
            report.default_moved_to, None,
            "typing a Default moves nothing else"
        );
        p.validate().unwrap();
    }
}

#[test]
fn narrowing_a_range_reports_the_default_and_the_values_it_moved() {
    let (mut p, device) = float_range_fixture([0.0, 1.0], true);
    let target = ParameterRef {
        track: p.tracks[0].id,
        device: DeviceRef::Chain(device),
        key: ParameterKey("point".into()),
    };
    edit::apply(&mut p, ProjectEdit::set_value(target, 0.2)).unwrap();
    let range = |p: &Project, range| {
        ProjectEdit::edit_definition_of(
            p,
            device,
            DefinitionEdit::SetFieldRange {
                entry: entry(),
                field: field("f1"),
                range: Some(range),
            },
        )
        .unwrap()
    };
    let report = edit::apply(&mut p.clone(), range(&p, [0.5, 1.0])).unwrap();
    assert_eq!(report.default_moved_to.as_deref(), Some("0.50"));
    assert_eq!(report.moved_values, 1);
    // A range that still holds both moves, and reports, nothing.
    let widened = range(&p, [0.0, 2.0]);
    let report = edit::apply(&mut p, widened).unwrap();
    assert_eq!(report.default_moved_to, None);
    assert_eq!(report.moved_values, 0);
}

#[test]
fn a_kept_range_brought_back_by_slider_dial_or_the_switch_reports_the_default_it_moved() {
    for on in [Some(Control::Slider), Some(Control::Dial), None] {
        // Range 0 to 127, Range off, then a Default of 500 outside the kept pair.
        let (mut p, device, entry, key) = event_with_field(FieldType::Float);
        let range = |range| DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range,
        };
        change(&mut p, device, range(Some([0.0, 127.0])));
        change(&mut p, device, range(None));
        change(
            &mut p,
            device,
            DefinitionEdit::SetFieldDefault {
                entry: entry.clone(),
                field: key.clone(),
                default: OscArgument::Float(500.0),
            },
        );
        let edit = match on {
            Some(control) => DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: key.clone(),
                control,
            },
            None => range(Some(event_field(&p, device).first_range())),
        };
        let report = run(&mut p, device, edit);
        assert_eq!(report.kept, ["Range 0 to 127 brought back"], "{on:?}");
        assert_eq!(report.default_moved_to.as_deref(), Some("127.00"), "{on:?}");
        assert_eq!(event_field(&p, device).default, OscArgument::Float(127.0));
    }
}

#[test]
fn an_unranged_event_number_takes_toggle_or_enum_in_one_step_and_stays_unranged() {
    for kind in [FieldType::Float, FieldType::Int] {
        for control in [Control::Toggle, Control::Enum] {
            let (mut p, device, _) = fixture();
            change(
                &mut p,
                device,
                DefinitionEdit::AddEvent {
                    path: OscAddress::Relative("/cue".into()),
                    name: String::new(),
                },
            );
            let cue = p.definition_of(device).unwrap().events[0].key.clone();
            change(
                &mut p,
                device,
                DefinitionEdit::AddField {
                    entry: cue.clone(),
                    value_type: kind,
                },
            );
            let key = p.definition_of(device).unwrap().events[0].fields[0]
                .key
                .clone();
            assert!(kind.controls(false, false).contains(&control));
            change(
                &mut p,
                device,
                DefinitionEdit::SetFieldControl {
                    entry: cue,
                    field: key,
                    control,
                },
            );
            let f = &p.definition_of(device).unwrap().events[0].fields[0];
            assert_eq!(
                (f.control, f.range),
                (control, None),
                "{kind:?} {control:?}"
            );
            assert_eq!(
                f.options.len(),
                if control == Control::Enum { 2 } else { 0 }
            );
            p.validate().unwrap();
        }
    }
}

/// An event with one unranged argument of `kind`: the project, its device, and the entry and
/// argument keys.
fn event_with_field(kind: FieldType) -> (Project, DeviceId, EntryKey, FieldKey) {
    let (mut p, device, _) = fixture();
    change(
        &mut p,
        device,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: String::new(),
        },
    );
    let cue = p.definition_of(device).unwrap().events[0].key.clone();
    change(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry: cue.clone(),
            value_type: kind,
        },
    );
    let key = p.definition_of(device).unwrap().events[0].fields[0]
        .key
        .clone();
    (p, device, cue, key)
}

/// Apply `edit` to the event's argument, and return the report.
fn run(p: &mut Project, device: DeviceId, edit: DefinitionEdit) -> edit::EditReport {
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    edit::apply(p, edit).unwrap()
}

fn event_field(p: &Project, device: DeviceId) -> &FieldDef {
    &p.definition_of(device).unwrap().events[0].fields[0]
}

#[test]
fn a_range_and_slider_survive_a_trip_through_bool_and_say_so_once_each_way() {
    let (mut p, device, entry, key) = event_with_field(FieldType::Float);
    for edit in [
        DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range: Some([0.0, 127.0]),
        },
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: Control::Slider,
        },
    ] {
        change(&mut p, device, edit);
    }
    let retype = |kind| DefinitionEdit::SetFieldType {
        entry: entry.clone(),
        field: key.clone(),
        value_type: kind,
    };
    let away = run(&mut p, device, retype(FieldType::Bool));
    assert_eq!(away.kept, ["Range 0 to 127 set aside"]);
    let f = event_field(&p, device);
    assert_eq!((f.control, f.range), (Control::Toggle, None));
    let back = run(&mut p, device, retype(FieldType::Float));
    assert_eq!(back.kept, ["Range 0 to 127 brought back"]);
    let f = event_field(&p, device);
    assert_eq!((f.control, f.range), (Control::Slider, Some([0.0, 127.0])));
    p.validate().unwrap();
}

#[test]
fn range_off_keeps_the_pair_and_range_on_brings_it_back() {
    let (mut p, device, entry, key) = event_with_field(FieldType::Int);
    // A first range reads 0 to 127 on an Int, from the switch and from Slider alike.
    assert_eq!(event_field(&p, device).first_range(), [0.0, 127.0]);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: Control::Slider,
        },
    );
    assert_eq!(event_field(&p, device).range, Some([0.0, 127.0]));
    let set = |range| DefinitionEdit::SetFieldRange {
        entry: entry.clone(),
        field: key.clone(),
        range,
    };
    change(&mut p, device, set(Some([10.0, 20.0])));
    let off = run(&mut p, device, set(None));
    assert_eq!(off.kept, ["Range 10 to 20 set aside"]);
    // Dimmed Min and Max show the kept pair, and the switch proposes it.
    assert_eq!(event_field(&p, device).first_range(), [10.0, 20.0]);
    let proposed = event_field(&p, device).first_range();
    let on = run(&mut p, device, set(Some(proposed)));
    assert_eq!(on.kept, ["Range 10 to 20 brought back"]);
    assert_eq!(event_field(&p, device).range, Some([10.0, 20.0]));
    // With nothing kept, a first range stretches to hold the Default.
    let (mut p, device, entry, key) = event_with_field(FieldType::Float);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldDefault {
            entry,
            field: key,
            default: OscArgument::Float(5.0),
        },
    );
    assert_eq!(event_field(&p, device).first_range(), [0.0, 5.0]);
}

#[test]
fn a_kept_range_wider_than_an_int_holds_comes_back_clamped_to_an_int() {
    let whole = [0.0, f64::from(i32::MAX)];
    let wide = |p: &mut Project, device, entry: &EntryKey, key: &FieldKey| {
        change(
            p,
            device,
            DefinitionEdit::SetFieldRange {
                entry: entry.clone(),
                field: key.clone(),
                range: Some([0.0, 3e9]),
            },
        );
    };
    let retype = |entry: &EntryKey, key: &FieldKey, kind| DefinitionEdit::SetFieldType {
        entry: entry.clone(),
        field: key.clone(),
        value_type: kind,
    };
    // Through Bool: the range set aside comes back with Int, clamped.
    let (mut p, device, entry, key) = event_with_field(FieldType::Float);
    wide(&mut p, device, &entry, &key);
    run(&mut p, device, retype(&entry, &key, FieldType::Bool));
    run(&mut p, device, retype(&entry, &key, FieldType::Int));
    assert_eq!(event_field(&p, device).range, Some(whole));
    p.validate().unwrap();
    // Range off, then Int: the switch proposes the clamped pair, and it and Slider both land.
    for on in ["switch", "slider"] {
        let (mut p, device, entry, key) = event_with_field(FieldType::Float);
        wide(&mut p, device, &entry, &key);
        let off = DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range: None,
        };
        run(&mut p, device, off);
        run(&mut p, device, retype(&entry, &key, FieldType::Int));
        assert_eq!(event_field(&p, device).first_range(), whole);
        let edit = match on {
            "switch" => DefinitionEdit::SetFieldRange {
                entry,
                field: key,
                range: Some(event_field(&p, device).first_range()),
            },
            _ => DefinitionEdit::SetFieldControl {
                entry,
                field: key,
                control: Control::Slider,
            },
        };
        run(&mut p, device, edit);
        assert_eq!(event_field(&p, device).range, Some(whole), "{on}");
        p.validate().unwrap();
    }
}

#[test]
fn typed_options_survive_enum_number_enum() {
    let (mut p, device, entry, key) = event_with_field(FieldType::Float);
    let control = |control| DefinitionEdit::SetFieldControl {
        entry: entry.clone(),
        field: key.clone(),
        control,
    };
    change(&mut p, device, control(Control::Enum));
    let typed: Vec<_> = [("Low", -2.0), ("High", 5.0), ("Mid", 1.5)]
        .into_iter()
        .map(|(label, v)| EnumOption {
            label: label.into(),
            value: OscArgument::Float(v),
        })
        .collect();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldOptions {
            entry: entry.clone(),
            field: key.clone(),
            options: typed.clone(),
        },
    );
    let away = run(&mut p, device, control(Control::NumberBox));
    assert_eq!(away.kept, ["Options set aside"]);
    assert!(event_field(&p, device).options.is_empty());
    let back = run(&mut p, device, control(Control::Enum));
    assert_eq!(back.kept, ["Options brought back"]);
    assert_eq!(event_field(&p, device).options, typed);
    p.validate().unwrap();
    // Through a type with no Enum: Float Enum, Bool, Float.
    let retype = |kind| DefinitionEdit::SetFieldType {
        entry: entry.clone(),
        field: key.clone(),
        value_type: kind,
    };
    run(&mut p, device, retype(FieldType::Bool));
    assert!(event_field(&p, device).options.is_empty());
    run(&mut p, device, retype(FieldType::Float));
    let f = event_field(&p, device);
    assert_eq!((f.control, &f.options), (Control::Enum, &typed));
    p.validate().unwrap();
}

#[test]
fn what_is_set_aside_is_never_stored_nor_part_of_equality() {
    let (mut p, device, entry, key) = event_with_field(FieldType::Float);
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range: Some([0.0, 127.0]),
        },
    );
    let before = event_field(&p, device).clone();
    change(
        &mut p,
        device,
        DefinitionEdit::SetFieldRange {
            entry,
            field: key,
            range: None,
        },
    );
    let f = event_field(&p, device).clone();
    assert_eq!(f.set_aside.range, Some([0.0, 127.0]));
    let text = ron::to_string(&f).unwrap();
    assert!(
        !text.contains("set_aside") && !text.contains("127"),
        "{text}"
    );
    let loaded: FieldDef = ron::from_str(&text).unwrap();
    assert_eq!(loaded, f, "a reloaded argument equals the one with memory");
    assert_ne!(before, f);
}
