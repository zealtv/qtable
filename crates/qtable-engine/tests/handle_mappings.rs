//! Mappings to a handle of a control that plays several arguments (decided 2026-12-28): what each
//! handle of a colour is and holds, which edits take its mapping away and which don't, with undo, and
//! what a set file may say.
use qtable_engine::edit::{
    self, DefinitionEdit, EditReport, FieldVariable, MappingEdit, ProjectEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;

const TRACK: TrackId = TrackId(1);
const DEVICE: DeviceId = DeviceId(1);
const SHARED: DefinitionId = DefinitionId(1);

fn entry() -> EntryKey {
    EntryKey("glow".into())
}

fn field(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn at(key: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TRACK,
            device: DeviceRef::Chain(DEVICE),
            key: ParameterKey("glow".into()),
        },
        field: field(key),
    }
}

fn handle(first: &str, handle: Handle) -> ControlRef {
    ControlRef::Handle {
        control: at(first),
        handle,
    }
}

const HANDLES: [Handle; 5] = [
    Handle::Hue,
    Handle::Saturation,
    Handle::Brightness,
    Handle::Chip(0),
    Handle::Chip(7),
];

fn colour(model: ColourModel, count: usize) -> JointControl {
    let control = ColourControl {
        model,
        ..ColourControl::new(ColourSize::Swatch)
    };
    JointControl::new(JointKind::Colour(control), count)
}

/// A Surface with the parameter `glow`: `on`, then `r`, `g`, `b`, `a` and `z`, with a colour over the
/// first three numbers, at orange.
fn set() -> Project {
    let mut p = Project::default();
    let mut fields = vec![FieldDef {
        control: Control::Toggle,
        ..FieldDef::new(field("on"), FieldType::Int, true)
    }];
    fields.extend(["r", "g", "b", "a", "z"].map(|key| FieldDef {
        range: Some([0.0, 1.0]),
        ..FieldDef::new(field(key), FieldType::Float, true)
    }));
    fields[1].joint = Some(colour(ColourModel::Rgb, 3));
    p.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: entry(),
            name: "Glow".into(),
            path: OscAddress::Relative("/glow".into()),
            description: String::new(),
            fields,
            send_mode: SendMode::Continuous,
            source: None,
        }],
        ..DefinitionData::new(SHARED, "Lamp")
    });
    let mut instance = SurfaceDevice::new(SHARED);
    instance.values.seed_all(p.definitions.get(SHARED).unwrap());
    for (key, value) in [("r", 1.0), ("g", 0.5), ("b", 0.0)] {
        instance.values.set_number(&entry(), &field(key), value);
    }
    let mut track = Track::new(TRACK, "Lights", 0);
    track.route = Route::empty();
    track
        .devices
        .push(Device::new_surface(DEVICE, "Lamp", instance));
    p.tracks.push(track);
    // A set keeps a track when this one goes.
    p.tracks.push(Track::new(TrackId(2), "Other", 0));
    p.validate().unwrap();
    p
}

fn source(number: u8) -> Source {
    Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Note(number),
    })
}

fn map(control: ControlRef, number: u8) -> ProjectEdit {
    ProjectEdit::EditMapping(MappingEdit::Add {
        source: source(number),
        control,
        min: 0.0,
        max: 1.0,
    })
}

/// The set with a mapping to each handle, and one to the argument `z`.
fn mapped() -> Project {
    let mut p = set();
    for (number, control) in (0..).zip(HANDLES.map(|h| handle("r", h))) {
        edit::apply(&mut p, map(control, number)).unwrap();
    }
    edit::apply(&mut p, map(ControlRef::Argument(at("z")), 60)).unwrap();
    p
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn join(joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: entry(),
        field: field("r"),
        joint,
    })
}

fn retype(key: &str, value_type: FieldType) -> ProjectEdit {
    define(DefinitionEdit::SetFieldType {
        entry: entry(),
        field: field(key),
        value_type,
    })
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

fn saved(p: &Project, name: &str) -> String {
    let path = std::env::temp_dir().join(format!("qtable-{name}-{}.ron", std::process::id()));
    file::save(&path, p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}

#[test]
fn each_handle_says_what_it_is_and_holds() {
    let mut p = set();
    let described = |p: &Project, h| describe_control(p, &handle("r", h)).unwrap();
    for (h, label, range, value) in [
        (Handle::Hue, "Glow Hue", [0.0, 360.0], 30.0),
        (Handle::Saturation, "Glow Saturation", [0.0, 1.0], 1.0),
        (Handle::Brightness, "Glow Brightness", [0.0, 1.0], 1.0),
    ] {
        let shown = described(&p, h);
        assert_eq!((&*shown.label, &*shown.path), (label, "Lights / Lamp"));
        assert_eq!((shown.kind, shown.range), (ControlKind::Float, Some(range)));
        assert_eq!(shown.value, Some(value));
        let facts = ControlValue::from(&shown);
        assert_eq!(describe_value(&p, &handle("r", h)), Some(facts));
        assert_eq!(learn_range(&handle("r", h), &facts), (range[0], range[1]));
    }
    // The chips by their places, also one with no colour.
    apply(
        &mut p,
        join(Some(JointControl {
            palette: Palette::new(),
            ..colour(ColourModel::Rgb, 3)
        })),
    );
    for (place, label) in [(0, "Glow Chip 1"), (7, "Glow Chip 8")] {
        let shown = described(&p, Handle::Chip(place));
        assert_eq!((&*shown.label, shown.kind), (label, ControlKind::Trigger));
        assert_eq!((shown.range, shown.value), (None, None));
    }
    // What isn't there: a ninth chip, a handle of an argument that stores no control, of a pad, and
    // a hue of nothing.
    let none = |p: &Project, control| assert_eq!(describe_control(p, &control), None);
    none(&p, handle("r", Handle::Chip(8)));
    for key in ["g", "z", "on", "gone"] {
        none(&p, handle(key, Handle::Hue));
    }
    apply(&mut p, join(Some(JointControl::new(JointKind::Xy, 2))));
    for h in HANDLES {
        none(&p, handle("r", h));
    }
}

#[test]
fn two_colours_of_one_parameter_are_told_apart() {
    let mut p = set();
    let definition = p.definitions.get_mut(SHARED).unwrap();
    let mut second = definition.parameters[0].fields[1..4].to_vec();
    for (field, key) in second.iter_mut().zip(["r2", "g2", "b2"]) {
        field.key = FieldKey(key.into());
        field.name = key.into();
    }
    definition.parameters[0].fields.extend(second);
    let label = |key| {
        let shown = describe_control(&p, &handle(key, Handle::Hue));
        shown.unwrap().label
    };
    assert_ne!(label("r"), label("r2"));
    assert_eq!(label("r2"), "Glow r2 Hue");
}

#[test]
fn a_mapping_goes_with_its_control_and_undo_brings_it_back() {
    let remove = |key| {
        define(DefinitionEdit::RemoveField {
            entry: entry(),
            field: field(key),
        })
    };
    let take = |key, to| {
        define(DefinitionEdit::MoveField {
            entry: entry(),
            field: field(key),
            to,
        })
    };
    let control = |key, control| {
        define(DefinitionEdit::SetFieldControl {
            entry: entry(),
            field: field(key),
            control,
        })
    };
    let variable = define(DefinitionEdit::SetFieldVariable {
        entry: entry(),
        field: field("g"),
        variable: FieldVariable::New,
    });
    // Whether `z`'s own mapping goes too.
    for (edit, other) in [
        (remove("r"), false),
        (remove("b"), false),
        (take("r", 5), false),
        (take("z", 2), false),
        (retype("g", FieldType::Bool), false),
        (retype("b", FieldType::String), false),
        (control("g", Control::Slider), false),
        (variable, false),
        (join(None), false),
        (join(Some(JointControl::new(JointKind::Xy, 2))), false),
        (
            ProjectEdit::RemoveDevices {
                devices: vec![DEVICE],
            },
            true,
        ),
        (
            ProjectEdit::RemoveTracks {
                tracks: vec![TRACK],
            },
            true,
        ),
    ] {
        let before = mapped();
        let mut engine = Engine::new(before.clone()).unwrap();
        let done = engine.execute(Command::Edit(edit.clone()));
        done.unwrap_or_else(|error| panic!("{edit:?}: {error}"));
        engine.project().validate().unwrap();
        let left: Vec<_> = engine
            .project()
            .mappings
            .iter()
            .map(|m| &m.control)
            .collect();
        let z = ControlRef::Argument(at("z"));
        let stay = if other { vec![] } else { vec![&z] };
        assert_eq!(left, stay, "{edit:?}");
        engine.execute(Command::Undo).unwrap();
        assert_eq!(*engine.project(), before, "{edit:?}");
    }
}

#[test]
fn a_mapping_stays_while_its_control_does() {
    let sized = |size| {
        let mut joint = colour(ColourModel::Rgb, 3);
        joint.kind = JointKind::Colour(ColourControl::new(size));
        joint
    };
    let mut emptied = colour(ColourModel::Rgb, 3);
    emptied.palette = Palette::new();
    for edit in [
        join(Some(sized(ColourSize::Picker))),
        join(Some(colour(ColourModel::Hsv, 3))),
        join(Some(colour(ColourModel::Rgb, 4))),
        join(Some(emptied)),
        retype("r", FieldType::Int),
        define(DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: field("g"),
            range: Some([0.0, 255.0]),
        }),
        define(DefinitionEdit::RemoveField {
            entry: entry(),
            field: field("on"),
        }),
    ] {
        let mut p = mapped();
        let before = p.mappings.clone();
        let report = apply(&mut p, edit.clone());
        assert_eq!(report.removed_mappings, 0, "{edit:?}");
        assert_eq!(p.mappings, before, "{edit:?}");
    }
}

#[test]
fn a_set_keeps_its_mappings_to_handles() {
    let p = mapped();
    let text = saved(&p, "handles");
    assert_eq!(file::parse(&text).unwrap(), p);
    assert!(text.contains("handle: Hue,"), "{text}");
    assert!(text.contains("handle: Chip(7),"), "{text}");
}

/// A mapping that names a control that isn't there is refused like one that names an argument that
/// isn't: the set doesn't open, and says why.
#[test]
fn a_set_whose_mapping_names_no_control_is_refused_as_for_an_argument() {
    let text = saved(&mapped(), "handles-missing");
    let error = |from: &str, to: &str| {
        let changed = text.replacen(from, to, 1);
        assert_ne!(changed, text, "no {from}");
        file::parse(&changed).expect_err(to).to_string()
    };
    let last = "field: (\"z\"),";
    let argument = error(last, "field: (\"gone\"),");
    assert!(argument.contains("missing control"), "{argument}");
    for (from, to) in [
        ("field: (\"r\"),", "field: (\"gone\"),"),
        // `g` is there, and stores no control.
        ("field: (\"r\"),", "field: (\"g\"),"),
        ("handle: Chip(7),", "handle: Chip(8),"),
    ] {
        assert_eq!(error(from, to), argument, "{to}");
    }
    let unknown = error("handle: Hue,", "handle: Tint,");
    assert!(unknown.contains("Tint"), "{unknown}");
    let planted = error("handle: Hue,", "handle: Hue, zz: 1,");
    assert!(planted.contains("zz"), "{planted}");
}

#[test]
fn each_handle_has_an_address_that_reads_back() {
    for (h, leaf) in [
        (Handle::Hue, "hue/value"),
        (Handle::Saturation, "saturation/value"),
        (Handle::Brightness, "brightness/value"),
        (Handle::Chip(7), "chips/7/fire"),
        (Handle::Slide, "slide/value"),
    ] {
        let address = control_address(&handle("r", h));
        let control = "/qtable/tracks/by-id/1/devices/by-id/1/parameters/glow/arguments/r";
        assert_eq!(address, format!("{control}/handles/{leaf}"));
        assert_eq!(parse_control_address(&address), Some(handle("r", h)));
        for wrong in [
            format!("{address}/extra"),
            format!("{control}/handles"),
            format!("{control}/handles/tint/value"),
            format!("{control}/handles/chips/x/fire"),
        ] {
            assert_eq!(parse_control_address(&wrong), None, "{wrong}");
        }
    }
}
