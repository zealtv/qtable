//! Choosing a control that takes several numbers on one that lacks them: the edit adds what is missing.
use qtable_engine::edit::{self, DefinitionEdit, EditReport, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

const SHARED: DefinitionId = DefinitionId(1);
const DEVICES: [DeviceId; 2] = [DeviceId(101), DeviceId(102)];

fn key(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn entry() -> EntryKey {
    EntryKey("param".into())
}

fn number(name: &str, range: [f64; 2]) -> FieldDef {
    FieldDef {
        range: Some(range),
        ..FieldDef::new(key(name), FieldType::Float, true)
    }
}

fn text(name: &str) -> FieldDef {
    FieldDef::new(key(name), FieldType::String, true)
}

fn swatch() -> JointKind {
    JointKind::Colour(ColourControl::new(ColourSize::Swatch))
}

/// Two tracks whose Surfaces share a definition with the parameter `/param` of `fields`.
fn set(fields: Vec<FieldDef>) -> Project {
    let mut p = Project {
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    p.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: entry(),
            path: OscAddress::Relative("/param".into()),
            name: String::new(),
            description: String::new(),
            fields,
            send_mode: SendMode::Continuous,
            source: None,
        }],
        ..DefinitionData::new(SHARED, "Room")
    });
    for (n, device) in (1..).zip(DEVICES) {
        let mut instance = SurfaceDevice::new(SHARED);
        instance.values.seed_all(p.definitions.get(SHARED).unwrap());
        let mut track = Track::new(TrackId(n), format!("T{n}"), p.scenes.len());
        track.route = Route::single(p.main.id);
        track
            .devices
            .push(Device::new_surface(device, "Room", instance));
        p.tracks.push(track);
    }
    p.validate().unwrap();
    p
}

/// `set`, with a lane on the first number in the first track's clip.
fn with_lane(fields: Vec<FieldDef>) -> Project {
    let first = fields[0].key.clone();
    let mut p = set(fields);
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: DeviceRef::Chain(DEVICES[0]),
            parameter: ParameterKey("param".into()),
            field: first,
        },
        region: None,
        points: [(0, 0.0), (1920, 1.0), (3840, 0.25)]
            .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
            .into(),
    }));
    p.tracks.get_mut(0).unwrap().slots[0].clip = Some(clip);
    p.validate().unwrap();
    p
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn choose(on: &str, kind: JointKind) -> ProjectEdit {
    define(DefinitionEdit::MakeFieldJoint {
        entry: entry(),
        field: key(on),
        kind,
    })
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

fn fields(p: &Project) -> &[FieldDef] {
    let definition = p.definitions.get(SHARED).unwrap();
    definition.entry_fields(&entry()).unwrap().0
}

fn names(p: &Project) -> Vec<&str> {
    fields(p).iter().map(|field| field.name.as_str()).collect()
}

fn keys(p: &Project) -> Vec<&str> {
    let keys = fields(p).iter().map(|field| field.key.0.as_str());
    keys.collect()
}

#[test]
fn a_new_parameters_number_gets_what_each_control_lacks() {
    let picker = JointKind::Colour(ColourControl::new(ColourSize::Picker));
    for (kind, called, defaults) in [
        (JointKind::Xy, &["x", "y"][..], &[0.0, 0.0][..]),
        // Open, not a sliver at 0.
        (JointKind::Span, &["low", "high"], &[0.0, 1.0]),
        // White, not black.
        (swatch(), &["red", "green", "blue"], &[1.0; 3]),
        (picker, &["red", "green", "blue"], &[1.0; 3]),
    ] {
        let mut p = set(vec![number("f1", [0.0, 1.0])]);
        assert_eq!(kind.lacks(fields(&p), 0), Some(called.len() - 1));
        let report = apply(&mut p, choose("f1", kind));
        assert_eq!(report.shared_definition_users, 2);
        assert_eq!(names(&p), called);
        let made = fields(&p);
        let new = JointControl::new(kind, called.len());
        assert_eq!(made[0].joint.as_ref(), Some(&new));
        for (field, default) in made.iter().zip(defaults) {
            assert_eq!(field.value_type, FieldType::Float);
            assert_eq!(field.range, Some([0.0, 1.0]));
            assert_eq!(field.control, Control::Slider);
            assert_eq!(field.default_value(), *default, "{}", field.name);
        }
    }
}

/// What Surface `n` holds or sends for each of the parameter's numbers.
fn held(p: &Project, n: usize) -> Vec<f64> {
    let surface = p.device(DEVICES[n]).unwrap().1;
    let view = surface.surface_view(&p.definitions).unwrap();
    let value = |field: &FieldDef| {
        let held = view.instance.values.get(&entry(), &field.key);
        held.and_then(CurrentValue::number)
            .unwrap_or(field.default_value())
    };
    fields(p).iter().map(value).collect()
}

#[test]
fn a_new_colour_is_white_on_a_surface_where_nobody_moved_the_number() {
    let mut p = set(vec![number("f1", [0.0, 1.0])]);
    apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: ParameterRef {
                track: TrackId(2),
                device: DeviceRef::Chain(DEVICES[1]),
                key: ParameterKey("param".into()),
            },
            values: vec![(key("f1"), 0.25)],
        },
    );
    assert_eq!([held(&p, 0), held(&p, 1)], [[0.0], [0.25]]);
    apply(&mut p, choose("f1", swatch()));
    assert_eq!(held(&p, 0), [1.0, 1.0, 1.0]);
    assert_eq!(held(&p, 1), [0.25, 1.0, 1.0], "a value set by hand stays");
}

#[test]
fn an_added_value_is_like_the_first_and_a_typed_name_stays() {
    let mut first = FieldDef {
        name: "Pan".into(),
        control: Control::Dial,
        value_type: FieldType::Int,
        default: OscArgument::Int(7),
        ..number("f1", [-10.0, 20.0])
    };
    first.threshold = 2.0;
    let mut p = set(vec![first.clone()]);
    apply(&mut p, choose("f1", JointKind::Xy));
    assert_eq!(names(&p), ["Pan", "y"]);
    let added = &fields(&p)[1];
    assert_eq!(
        (added.value_type, added.control, added.range, &added.default),
        (first.value_type, first.control, first.range, &first.default)
    );
}

#[test]
fn the_numbers_that_follow_are_taken_first_and_what_does_not_fit_moves_along() {
    // A number after it is taken, and keeps its range.
    let mut p = set(vec![
        number("a", [0.0, 1.0]),
        number("b", [0.0, 4.0]),
        text("say"),
    ]);
    assert_eq!(JointKind::Xy.lacks(fields(&p), 0), Some(0));
    assert_eq!(swatch().lacks(fields(&p), 0), Some(1));
    let said = fields(&p)[2].clone();
    apply(&mut p, choose("a", swatch()));
    assert_eq!(keys(&p), ["a", "b", "f1", "say"]);
    assert_eq!(names(&p), ["red", "green", "blue", ""]);
    assert_eq!(fields(&p)[1].range, Some([0.0, 4.0]));
    assert_eq!(fields(&p)[3], said, "the text is as it was");

    // A Toggle, an Enum and a number that takes a variable are left alone.
    let toggle = FieldDef {
        control: Control::Toggle,
        ..number("on", [0.0, 1.0])
    };
    let mut p = set(vec![number("a", [0.0, 1.0]), toggle.clone()]);
    apply(&mut p, choose("a", JointKind::Xy));
    assert_eq!(keys(&p), ["a", "f1", "on"]);
    assert_eq!(fields(&p)[2], toggle);

    // A Span's two are of one type.
    let int = FieldDef::new(key("n"), FieldType::Int, true);
    let p = set(vec![number("a", [0.0, 1.0]), int]);
    assert_eq!(JointKind::Span.lacks(fields(&p), 0), Some(1));
    assert_eq!(JointKind::Xy.lacks(fields(&p), 0), Some(0));
}

#[test]
fn the_number_itself_may_have_any_control() {
    let toggle = FieldDef {
        control: Control::Toggle,
        ..number("a", [0.0, 1.0])
    };
    let mut p = set(vec![toggle]);
    apply(&mut p, choose("a", JointKind::Xy));
    let controls: Vec<_> = fields(&p).iter().map(|f| f.control).collect();
    assert_eq!(controls, [Control::Slider; 2]);
    let texts = set(vec![text("say"), number("a", [0.0, 1.0])]);
    assert_eq!(JointKind::Xy.lacks(fields(&texts), 0), None);
    assert!(edit::apply(&mut texts.clone(), choose("say", JointKind::Xy)).is_err());
}

#[test]
fn a_parameter_never_has_more_than_sixteen_values() {
    let full = |texts: usize| {
        let mut fields = vec![number("a", [0.0, 1.0])];
        fields.extend((0..texts).map(|n| text(&format!("t{n}"))));
        set(fields)
    };
    let mut p = full(14);
    let refused = edit::apply(&mut p.clone(), choose("a", swatch())).unwrap_err();
    assert!(refused.0.contains("at most 16"), "{}", refused.0);
    apply(&mut p, choose("a", JointKind::Xy));
    assert_eq!(fields(&p).len(), 16);
    let p = full(15);
    assert!(edit::apply(&mut p.clone(), choose("a", JointKind::Xy)).is_err());
}

#[test]
fn a_clips_lane_goes_as_it_does_when_the_control_is_chosen_over_two_numbers() {
    let one = vec![number("f1", [0.0, 1.0])];
    for kind in [JointKind::Xy, JointKind::Span] {
        let mut chosen = with_lane(one.clone());
        let report = apply(&mut chosen, choose("f1", kind));
        // The way it was: a second number added first.
        let mut before = with_lane(one.clone());
        for edit in [
            DefinitionEdit::AddField {
                entry: entry(),
                value_type: FieldType::Float,
            },
            DefinitionEdit::SetFieldDefault {
                entry: entry(),
                field: key("f2"),
                default: fields(&chosen)[1].default.clone(),
            },
        ] {
            apply(&mut before, define(edit));
        }
        let joint = Some(JointControl::new(kind, 2));
        let told = apply(
            &mut before,
            define(DefinitionEdit::SetFieldJoint {
                entry: entry(),
                field: key("f1"),
                joint,
            }),
        );
        let clip = |p: &Project| p.tracks[0].slots[0].clip.as_ref().unwrap().lanes.clone();
        assert_eq!(clip(&chosen).len(), 1);
        assert_eq!(report.converted_points, told.converted_points, "{kind:?}");
        if kind == JointKind::Xy {
            assert_eq!(clip(&chosen), clip(&before));
        }
    }
}

#[test]
fn one_undo_takes_the_control_and_its_values_and_ending_it_keeps_them() {
    let mut engine = Engine::new(set(vec![number("f1", [0.0, 1.0])])).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(choose("f1", swatch())))
        .unwrap();
    assert_eq!(fields(engine.project()).len(), 3);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), before);
    engine.execute(Command::Redo).unwrap();
    let slider = define(DefinitionEdit::SetFieldControl {
        entry: entry(),
        field: key("f1"),
        control: Control::Slider,
    });
    engine.execute(Command::Edit(slider)).unwrap();
    let made = fields(engine.project());
    assert_eq!(made.len(), 3, "the added values stay");
    assert!(made.iter().all(|field| field.joint.is_none()));
}
