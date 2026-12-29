//! A control that takes a run of neighbouring arguments of one parameter, such as an XY pad
//! (decided 2026-12-28): giving and ending one, every edit that ends one and those that don't, on
//! each Surface sharing the definition, with undo; and that what is sent stays as it was.
use qtable_engine::edit::{
    self, DefinitionEdit, EditReport, FieldVariable, MappingEdit, ProjectEdit, SurfaceEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::Duration;

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const OUT: TrackId = TrackId(9);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const B: DeviceId = DeviceId(2);
const ENDED: &str = "XY ended: its arguments have their own controls again";

fn entry(key: &str) -> EntryKey {
    EntryKey(key.into())
}

fn field(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn number(key: &str, control: Control, range: [f64; 2]) -> FieldDef {
    FieldDef {
        control,
        range: Some(range),
        ..FieldDef::new(field(key), FieldType::Float, true)
    }
}

/// An XY whose arguments keep a lane each.
fn xy() -> JointControl {
    JointControl {
        lane: JointLane::Each,
        ..JointControl::new(JointKind::Xy, 2)
    }
}

/// Tracks 1 and 2, a Surface each on one definition: the parameter `place` (`on`, a Toggle, then
/// `x`, `y`, `r` and `a`, numbers each with its own control and range), the parameter `gain` and the
/// event `go`. The Surfaces hold different values. Track 1's clip has a lane each for `x` and
/// `y`, bent, and a controller drives `y`.
fn set(port: u16) -> Project {
    let mut p = Project {
        tempo: Tempo::new(240.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Room", "127.0.0.1", port));
    let parameter = |key: &str, fields| ParameterDef {
        key: entry(key),
        name: key.into(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields,
        send_mode: SendMode::Continuous,
        source: None,
    };
    let on = FieldDef {
        control: Control::Toggle,
        ..FieldDef::new(field("on"), FieldType::Int, true)
    };
    p.definitions.add(DefinitionData {
        events: vec![EventDef {
            key: entry("go"),
            name: "go".into(),
            path: OscAddress::Relative("/go".into()),
            description: String::new(),
            fields: ["u", "v"]
                .map(|key| number(key, Control::Slider, [0.0, 1.0]))
                .into(),
            trigger_encoding: Default::default(),
            source: None,
        }],
        parameters: vec![
            parameter(
                "place",
                vec![
                    on,
                    number("x", Control::Slider, [0.0, 1.0]),
                    number("y", Control::Dial, [-1.0, 1.0]),
                    number("r", Control::NumberBox, [0.0, 10.0]),
                    number("a", Control::Slider, [0.0, 360.0]),
                ],
            ),
            parameter("gain", vec![number("f1", Control::Slider, [0.0, 1.0])]),
        ],
        ..DefinitionData::new(SHARED, "Room")
    });
    for (track, device, x, y) in [(ONE, A, 0.25, -0.5), (TWO, B, 0.75, 0.5)] {
        let mut instance = SurfaceDevice::new(SHARED);
        instance.path = Path::new(format!("/v{}", track.0)).unwrap();
        instance.values.seed_all(p.definitions.get(SHARED).unwrap());
        for (key, value) in [("x", x), ("y", y)] {
            let values = &mut instance.values;
            values.set_number(&entry("place"), &field(key), value);
        }
        let mut owner = Track::new(track, format!("T{}", track.0), 1);
        owner.route = Route::single(OUT);
        owner
            .devices
            .push(Device::new_surface(device, "Room", instance));
        p.tracks.push(owner);
    }
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(4 * 960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    for (key, points) in [
        ("x", [(0, 0.0, 0.4), (1920, 1.0, 0.0), (1920, 0.5, 0.0)]),
        ("y", [(0, -1.0, 0.0), (960, 0.5, -0.3), (2880, 0.0, 0.0)]),
    ] {
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: argument(key),
            region: None,
            points: points
                .map(|(time, value, curve)| Breakpoint::new(BeatTime(time), value).curved(curve))
                .into(),
        }));
    }
    p[ONE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    apply(
        &mut p,
        ProjectEdit::EditMapping(MappingEdit::Add {
            source: Source::Midi(MidiSource {
                channel: 1,
                message: MidiMessage::Cc(7),
            }),
            control: ControlRef::Argument(FieldRef {
                parameter: place(ONE, A),
                field: field("y"),
            }),
            min: 0.0,
            max: 1.0,
        }),
    );
    p
}

fn place(track: TrackId, device: DeviceId) -> ParameterRef {
    ParameterRef {
        track,
        device: DeviceRef::Chain(device),
        key: ParameterKey("place".into()),
    }
}

/// `place`'s argument on track 1's Surface.
fn argument(key: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(A),
        parameter: ParameterKey("place".into()),
        field: field(key),
    }
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn join(key: &str, joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: entry("place"),
        field: field(key),
        joint,
    })
}

fn move_to(key: &str, to: usize) -> ProjectEdit {
    define(DefinitionEdit::MoveField {
        entry: entry("place"),
        field: field(key),
        to,
    })
}

fn remove(key: &str) -> ProjectEdit {
    define(DefinitionEdit::RemoveField {
        entry: entry("place"),
        field: field(key),
    })
}

fn retype(key: &str, value_type: FieldType) -> ProjectEdit {
    define(DefinitionEdit::SetFieldType {
        entry: entry("place"),
        field: field(key),
        value_type,
    })
}

fn control(key: &str, control: Control) -> ProjectEdit {
    define(DefinitionEdit::SetFieldControl {
        entry: entry("place"),
        field: field(key),
        control,
    })
}

fn variable(key: &str, variable: FieldVariable) -> ProjectEdit {
    define(DefinitionEdit::SetFieldVariable {
        entry: entry("place"),
        field: field(key),
        variable,
    })
}

/// `edit` applied, and the set still whole.
fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

/// Why `edit` is refused; the set stays as it was.
fn refused(p: &Project, edit: ProjectEdit) -> String {
    let mut tried = p.clone();
    let why = edit::apply(&mut tried, edit).unwrap_err().0;
    assert_eq!(tried, *p, "a refused edit changed the set");
    why
}

fn fields(p: &Project) -> &[FieldDef] {
    let definition = p.definitions.get(SHARED).unwrap();
    definition.entry_fields(&entry("place")).unwrap().0
}

/// The key of each argument that stores an XY, in order.
fn joints(p: &Project) -> Vec<&str> {
    JointControl::all(fields(p))
        .map(|(first, joint)| {
            assert_eq!(*joint, xy());
            fields(p)[first].key.0.as_str()
        })
        .collect()
}

type Own<'a> = Vec<(&'a str, Control)>;

/// Each argument's key and own control.
fn own(p: &Project) -> Own<'_> {
    let own = fields(p).iter().map(|f| (f.key.0.as_str(), f.control));
    own.collect()
}

/// The set with an XY on `x` and `y`.
fn joined() -> Project {
    let mut p = set(9000);
    apply(&mut p, join("x", Some(xy())));
    p
}

#[test]
fn giving_and_ending_one_changes_nothing_else() {
    let before = set(9000);
    let mut p = before.clone();
    let report = apply(&mut p, join("x", Some(xy())));
    assert_eq!(joints(&p), ["x"]);
    assert_eq!(own(&p), own(&before), "each argument keeps its own");
    assert_eq!(report.shared_definition_users, 2, "both Surfaces have it");
    assert_eq!(
        (report.converted_points, report.moved_values, &report.kept),
        (0, 0, &vec![])
    );
    // Only the definition was written: no track, so no value, lane or hit.
    for (now, was) in p.tracks.iter().zip(&before.tracks) {
        assert!(now.ptr_eq(was), "{} was written", now.name);
    }
    assert_eq!(p.mappings, before.mappings);
    // None, on any argument it takes, ends it and says nothing: the user asked.
    for key in ["x", "y"] {
        let mut ended = p.clone();
        let report = apply(&mut ended, join(key, None));
        assert_eq!(ended, before, "{key}");
        assert_eq!(report.kept, [""; 0], "{key}");
    }
    // Where none takes the argument there is nothing to end.
    let mut same = p.clone();
    apply(&mut same, join("r", None));
    assert_eq!(same, p);
}

#[test]
fn an_edit_that_takes_an_argument_from_it_ends_it() {
    let all = [
        ("on", Control::Toggle),
        ("x", Control::Slider),
        ("y", Control::Dial),
        ("r", Control::NumberBox),
        ("a", Control::Slider),
    ];
    let without = |gone: &str| all.iter().copied().filter(|(k, _)| *k != gone).collect();
    let order = |keys: [&str; 5]| {
        let at = |key| *all.iter().find(|(k, _)| *k == key).unwrap();
        keys.map(at).to_vec()
    };
    let cases: Vec<(&str, ProjectEdit, Own)> = vec![
        ("the first deleted", remove("x"), without("x")),
        ("the second deleted", remove("y"), without("y")),
        (
            "swapped",
            move_to("y", 1),
            order(["on", "y", "x", "r", "a"]),
        ),
        (
            "the first moved away",
            move_to("x", 4),
            order(["on", "y", "r", "a", "x"]),
        ),
        (
            "the second moved away",
            move_to("y", 0),
            order(["y", "on", "x", "r", "a"]),
        ),
        (
            "another moved between",
            move_to("a", 2),
            order(["on", "x", "a", "y", "r"]),
        ),
        ("retyped to a String", retype("y", FieldType::String), {
            let mut now = all.to_vec();
            now[2].1 = Control::Enum;
            now
        }),
        ("retyped to a Bool", retype("x", FieldType::Bool), {
            let mut now = all.to_vec();
            now[1].1 = Control::Toggle;
            now
        }),
        (
            "the first given a variable",
            variable("x", FieldVariable::New),
            all.to_vec(),
        ),
        (
            "the second given a variable",
            variable("y", FieldVariable::New),
            all.to_vec(),
        ),
    ];
    for (case, edit, now) in cases {
        let mut p = joined();
        let report = apply(&mut p, edit.clone());
        assert_eq!(joints(&p), [""; 0], "{case}");
        assert_eq!(own(&p), now, "{case}");
        assert_eq!(
            report.kept.iter().filter(|line| *line == ENDED).count(),
            1,
            "{case}: {:?}",
            report.kept
        );
        // It left all it would have left with no XY there, on every Surface.
        let mut plain = set(9000);
        let mut expected = apply(&mut plain, edit);
        assert_eq!(p, plain, "{case}");
        expected
            .kept
            .extend(report.kept.iter().filter(|l| *l == ENDED).cloned());
        let sorted = |mut report: EditReport| {
            report.kept.sort();
            report
        };
        assert_eq!(sorted(report), sorted(expected), "{case}");
    }
}

#[test]
fn choosing_an_arguments_own_control_ends_it_without_a_word() {
    for (key, chosen) in [
        ("x", Control::Dial),
        // The one it has already: the way back to the plain controls.
        ("x", Control::Slider),
        ("y", Control::Dial),
        ("y", Control::Toggle),
    ] {
        let mut p = joined();
        let report = apply(&mut p, control(key, chosen));
        assert_eq!(joints(&p), [""; 0], "{key} {chosen:?}");
        assert_eq!(report.kept, [""; 0], "{key} {chosen:?}");
        let mut plain = set(9000);
        apply(&mut plain, control(key, chosen));
        assert_eq!(p, plain, "{key} {chosen:?}");
    }
}

#[test]
fn an_edit_that_leaves_its_arguments_together_leaves_it() {
    let edit =
        |edit: fn(EntryKey, FieldKey) -> DefinitionEdit| define(edit(entry("place"), field("y")));
    let mut seen = 0;
    for (case, edit) in [
        ("one before it deleted", remove("on")),
        ("one after it deleted", remove("r")),
        ("one moved over it", move_to("on", 2)),
        ("one moved back over it", move_to("a", 1)),
        ("moved to where it is", move_to("x", 1)),
        ("given the type it has", retype("x", FieldType::Float)),
        ("the first a whole number", retype("x", FieldType::Int)),
        ("the second a whole number", retype("y", FieldType::Int)),
        ("another retyped", retype("r", FieldType::Int)),
        ("another's control", control("r", Control::Dial)),
        ("another's variable", variable("r", FieldVariable::New)),
        ("no variable, as before", variable("x", FieldVariable::Off)),
        (
            "one added",
            define(DefinitionEdit::AddField {
                entry: entry("place"),
                value_type: FieldType::Float,
            }),
        ),
        (
            "a name",
            edit(|entry, field| DefinitionEdit::SetFieldName {
                entry,
                field,
                name: "Depth".into(),
            }),
        ),
        (
            "a range",
            edit(|entry, field| DefinitionEdit::SetFieldRange {
                entry,
                field,
                range: Some([0.0, 5.0]),
            }),
        ),
        (
            "a Default past the range",
            edit(|entry, field| DefinitionEdit::SetFieldDefault {
                entry,
                field,
                default: OscArgument::Float(3.0),
            }),
        ),
        (
            "a Threshold",
            edit(|entry, field| DefinitionEdit::SetFieldThreshold {
                entry,
                field,
                threshold: 0.1,
            }),
        ),
        (
            "the parameter moved",
            define(DefinitionEdit::MoveEntry {
                key: entry("place"),
                to: 1,
            }),
        ),
    ] {
        let mut p = joined();
        let report = apply(&mut p, edit);
        assert_eq!(joints(&p), ["x"], "{case}");
        assert!(!report.kept.iter().any(|line| line == ENDED), "{case}");
        seen += 1;
    }
    assert_eq!(seen, 18);
}

/// A colour of three Floats becomes one of three Ints a type at a time, and Floats again.
#[test]
fn a_control_stands_through_a_change_between_float_and_int() {
    let kind = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    let mut colour = JointControl::new(kind, 3);
    colour.palette = vec![None, Some(PickedColour::new(200.0, 0.5, 1.0))];
    colour.lane = JointLane::Each;
    let mut plain = set(9000);
    let mut engine = Engine::new(plain.clone()).unwrap();
    let give = join("x", Some(colour.clone()));
    engine.execute(Command::Edit(give)).unwrap();
    let mut states = vec![engine.project().clone()];
    for value_type in [FieldType::Int, FieldType::Float] {
        for key in ["x", "y", "r"] {
            let expected = apply(&mut plain, retype(key, value_type));
            engine
                .execute(Command::Edit(retype(key, value_type)))
                .unwrap();
            let p = engine.project();
            let joint = fields(p)[1].joint.as_ref();
            assert_eq!(joint, Some(&colour), "{key} {value_type:?}");
            assert_eq!(expected.kept, [""; 0]);
            // The arguments, the values, the clip's lanes and the mapping are what they'd be with
            // no colour there.
            let mut without = p.clone();
            apply(&mut without, join("x", None));
            assert_eq!(without, plain, "{key} {value_type:?}");
            states.push(p.clone());
        }
    }
    let lanes = |p: &Project| p[ONE].slots[0].clip.as_ref().unwrap().lanes.len();
    assert_eq!((lanes(&states[0]), lanes(&states[6])), (2, 2));
    for state in states.iter().rev().skip(1) {
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), state);
    }
}

#[test]
fn a_new_one_ends_any_it_takes_an_argument_from() {
    // `x y` taken; `y r` takes `y` from it.
    let mut p = joined();
    let report = apply(&mut p, join("y", Some(xy())));
    assert_eq!(joints(&p), ["y"]);
    assert_eq!(report.kept, [ENDED]);
    // `x y` again takes `y` back, and `r a` stands beside it.
    apply(&mut p, join("r", Some(xy())));
    assert_eq!(joints(&p), ["r"], "`r` came from `y r`");
    let report = apply(&mut p, join("x", Some(xy())));
    assert_eq!(joints(&p), ["x", "r"]);
    assert_eq!(report.kept, [""; 0]);
    // One between two takes from both, in one edit.
    let report = apply(&mut p, join("y", Some(xy())));
    assert_eq!(joints(&p), ["y"]);
    assert_eq!(report.kept, [ENDED, ENDED]);
    // Given again where it stands, it stays, with nothing to say.
    let report = apply(&mut p, join("y", Some(xy())));
    assert_eq!(joints(&p), ["y"]);
    assert_eq!(report.kept, [""; 0]);
}

#[test]
fn a_new_one_jumps_and_stays_and_its_settings_are_edits_of_their_own() {
    let mut p = joined();
    assert_eq!(
        (xy().press, xy().release),
        (JointPress::Jump, JointRelease::Stay)
    );
    let set = JointControl {
        press: JointPress::Drag,
        release: JointRelease::Spring,
        ..xy()
    };
    let report = apply(&mut p, join("x", Some(set.clone())));
    assert_eq!(report.kept, [""; 0]);
    assert_eq!(fields(&p)[1].joint, Some(set));
    assert_eq!(own(&p), own(&joined()));
    apply(&mut p, join("x", Some(xy())));
    assert_eq!(p, joined());
}

#[test]
fn deleting_an_argument_ends_only_the_one_that_took_it() {
    let mut p = joined();
    apply(&mut p, join("r", Some(xy())));
    let report = apply(&mut p, remove("x"));
    assert_eq!(joints(&p), ["r"]);
    assert_eq!(report.kept, [ENDED]);
}

#[test]
fn what_the_arguments_do_not_allow_is_refused_and_changes_nothing() {
    let p = joined();
    let takes = |count| Some(JointControl::new(JointKind::Xy, count));
    for (edit, says) in [
        (join("on", Some(xy())), "numbers with a range"),
        (join("a", Some(xy())), "more arguments than follow"),
        // On the arguments of the one that stands, too: refused, not ended.
        (join("x", takes(3)), "this many"),
        (join("x", takes(usize::MAX)), "more arguments than follow"),
        (join("gone", Some(xy())), "argument not found"),
        (
            define(DefinitionEdit::SetFieldJoint {
                entry: entry("go"),
                field: field("u"),
                joint: Some(xy()),
            }),
            "an event's arguments can't take it",
        ),
        (
            define(DefinitionEdit::SetFieldRange {
                entry: entry("place"),
                field: field("y"),
                range: None,
            }),
            "need a range",
        ),
    ] {
        let why = refused(&p, edit);
        assert!(why.contains(says), "{why}");
    }
    let mut p = set(9000);
    apply(&mut p, variable("y", FieldVariable::New));
    assert!(refused(&p, join("x", Some(xy()))).contains("variable"));
}

#[test]
fn a_whole_definition_put_in_place_brings_its_own() {
    let mut p = joined();
    let mut with = DefinitionData::clone(p.definitions.get(SHARED).unwrap());
    // A broken one isn't mended: the client that made it hears why.
    with.parameters[0].fields.remove(2);
    with.parameters[0].fields.truncate(2);
    let replace = |with| ProjectEdit::ReplaceDefinition {
        definition: SHARED,
        with,
    };
    assert!(refused(&p, replace(with.clone())).contains("more arguments than follow"));
    with.parameters[0].fields[1].joint = None;
    apply(&mut p, replace(with));
    assert_eq!(joints(&p), [""; 0]);
}

#[test]
fn a_surface_made_unique_keeps_its_own_when_the_shared_one_ends() {
    let mut p = joined();
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: B,
            edit: SurfaceEdit::MakeUnique,
        },
    );
    apply(&mut p, remove("y"));
    assert_eq!(joints(&p), [""; 0]);
    let view = p.surface_view(B).unwrap();
    let kept: Vec<_> = JointControl::all(&view.parameters()[0].fields).collect();
    assert_eq!(kept, [(1, &xy())]);
    // Back on the shared definition, it takes what that holds.
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: B,
            edit: SurfaceEdit::UseDefinition(SHARED),
        },
    );
    assert_eq!(p.definitions.iter().count(), 1);
    let view = p.surface_view(B).unwrap();
    assert_eq!(JointControl::all(&view.parameters()[0].fields).count(), 0);
}

#[test]
fn a_clip_taken_to_another_track_brings_the_parameter_with_it() {
    let mut p = joined();
    // Track 2's Surface on a definition of its own without `place`.
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: B,
            edit: SurfaceEdit::MakeUnique,
        },
    );
    let own = p.surface_view(B).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition: own,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![entry("place")],
            },
        },
    );
    apply(
        &mut p,
        ProjectEdit::MoveClipsAcross {
            moves: vec![((ONE, 0), (TWO, 0))],
            copy: true,
        },
    );
    let view = p.surface_view(B).unwrap();
    let arrived = view.parameters().iter().find(|p| p.fields.len() == 5);
    let kept: Vec<_> = JointControl::all(&arrived.unwrap().fields).collect();
    assert_eq!(kept, [(1, &xy())]);
}

#[test]
fn each_edit_is_one_undo_step_and_undo_restores_exactly() {
    let mut engine = Engine::new(set(9000)).unwrap();
    let mut states = vec![engine.project().clone()];
    for edit in [
        join("x", Some(xy())),
        join("y", Some(xy())),
        join("x", Some(xy())),
        retype("y", FieldType::Int),
        retype("y", FieldType::Bool),
        retype("y", FieldType::Float),
        control("y", Control::Dial),
        join("x", Some(xy())),
        variable("x", FieldVariable::New),
        variable("x", FieldVariable::Off),
        join("x", Some(xy())),
        move_to("y", 0),
        move_to("y", 2),
        join("x", Some(xy())),
        control("y", Control::Toggle),
        control("y", Control::Dial),
        join("x", Some(xy())),
        remove("y"),
    ] {
        engine.execute(Command::Edit(edit)).unwrap();
        states.push(engine.project().clone());
    }
    for (step, state) in states.iter().enumerate().rev().skip(1) {
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), state, "undo to {step}");
    }
    assert!(!engine.can_undo());
    for (step, state) in states.iter().enumerate().skip(1) {
        engine.execute(Command::Redo).unwrap();
        assert_eq!(engine.project(), state, "redo to {step}");
    }
}

// What is sent.

type Sent = (String, Vec<OscType>);

fn sent(receiver: &TestReceiver) -> Vec<Sent> {
    let mut all = Vec::new();
    while let Ok(messages) = receiver.wait_for_messages(1, Duration::from_millis(200)) {
        all.extend(messages.into_iter().map(|(_, m)| (m.addr, m.args)));
    }
    all
}

fn set_place(values: &[(&str, f64)]) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: place(ONE, A),
        values: values.iter().map(|(k, v)| (field(k), *v)).collect(),
    }
}

/// `/v1/place` with these arguments.
fn at(x: f32, y: f32) -> Sent {
    use OscType::{Float, Int};
    let arguments = vec![Int(0), Float(x), Float(y), Float(0.0), Float(0.0)];
    ("/v1/place".into(), arguments)
}

#[test]
fn a_hand_sends_the_whole_message_and_each_argument_keeps_its_range() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port());
    p[TWO].mixer.active = false;
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    sent(&receiver);
    // Giving it and ending it moves no control, so neither sends.
    for joint in [Some(xy()), None, Some(xy())] {
        engine.execute(Command::Edit(join("x", joint))).unwrap();
    }
    assert_eq!(sent(&receiver), []);
    // Both of its numbers in one message, then one alone, as a controller on Y sends it.
    let both = set_place(&[("x", 0.5), ("y", -1.0)]);
    engine.execute(Command::Edit(both)).unwrap();
    assert_eq!(sent(&receiver), [at(0.5, -1.0)]);
    let one = set_place(&[("y", 1.0)]);
    engine.execute(Command::Edit(one)).unwrap();
    assert_eq!(sent(&receiver), [at(0.5, 1.0)]);
    let past = set_place(&[("x", 0.5), ("y", 1.5)]);
    assert!(engine.execute(Command::Edit(past)).is_err());
}

#[test]
fn a_clip_plays_its_lanes_the_same_with_one_and_without() {
    // Steps only, so that both runs send the same messages wherever their frames fall.
    let steps = |p: &mut Project| {
        let clip = p[ONE].slots[0].clip.as_mut().unwrap();
        for (lane, values) in clip
            .lanes
            .iter_mut()
            .zip([[0.0, 0.5, 1.0], [-1.0, 0.0, 1.0]])
        {
            let Lane::Envelope(envelope) = lane else {
                unreachable!()
            };
            envelope.points = [
                (0, values[0]),
                (960, values[0]),
                (960, values[1]),
                (1920, values[1]),
                (1920, values[2]),
            ]
            .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
            .into();
        }
    };
    let play = |joint: Option<JointControl>| {
        let receiver = TestReceiver::bind().unwrap();
        let mut p = set(receiver.addr().port());
        p[TWO].mixer.active = false;
        steps(&mut p);
        apply(&mut p, join("x", joint));
        let mut engine = Engine::new(p).unwrap();
        engine
            .execute(Command::LaunchClip {
                track: ONE,
                slot: 0,
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let mut all = sent(&receiver);
        all.retain(|(address, _)| address == "/v1/place");
        all
    };
    let with = play(Some(xy()));
    // A jump of both at one instant is one message.
    assert_eq!(with, [at(0.0, -1.0), at(0.5, 0.0), at(1.0, 1.0)]);
    assert_eq!(with, play(None));
}

#[test]
fn both_of_its_arguments_go_back_to_the_clip_in_one_message() {
    use qtable_engine::scheduler::AutomationState::{self, *};
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port());
    p[TWO].mixer.active = false;
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.looping = true;
    for (lane, value) in clip.lanes.iter_mut().zip([0.5, 0.25]) {
        let Lane::Envelope(envelope) = lane else {
            unreachable!()
        };
        envelope.points = vec![Breakpoint::new(BeatTime(0), value)];
    }
    apply(&mut p, join("x", Some(xy())));
    let mut engine = Engine::new(p).unwrap();
    let of = |key: &str| argument(key).on(ONE);
    let wait = |engine: &Engine, wanted: [AutomationState; 2]| {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let published = engine.snapshot().automation;
            let state = |key| Some(published.iter().find(|v| v.field == of(key))?.state);
            if [state("x"), state("y")] == wanted.map(Some) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "never {wanted:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let launch = Command::LaunchClip {
        track: ONE,
        slot: 0,
    };
    engine.execute(launch).unwrap();
    wait(&engine, [Following, Following]);
    sent(&receiver);
    // A hand's move names both, so both are the hand's, the one it left where the clip has it too.
    let hand = set_place(&[("x", 0.75), ("y", 0.25)]);
    engine.execute(Command::Edit(hand)).unwrap();
    wait(&engine, [Overridden, Overridden]);
    let hand = set_place(&[("y", -0.5)]);
    engine.execute(Command::Edit(hand)).unwrap();
    assert_eq!(sent(&receiver), [at(0.75, 0.25), at(0.75, -0.5)]);
    let back = Command::ReEnableAutomation {
        fields: Some(vec![of("x"), of("y")]),
    };
    engine.execute(back).unwrap();
    wait(&engine, [Following, Following]);
    assert_eq!(sent(&receiver), [at(0.5, 0.25)]);
    // One of the two alone leaves the other with the hand.
    let hand = set_place(&[("x", 0.0), ("y", 0.0)]);
    engine.execute(Command::Edit(hand)).unwrap();
    wait(&engine, [Overridden, Overridden]);
    let back = Command::ReEnableAutomation {
        fields: Some(vec![of("y")]),
    };
    engine.execute(back).unwrap();
    wait(&engine, [Overridden, Following]);
}

/// The example set of the pad, the colour and the span: every output names only this computer, and
/// each scene, played through once, moves what its notes say and nothing else.
#[test]
fn the_example_of_a_pad_a_colour_and_a_span_plays_each_scene_as_its_notes_say() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/xy-colour-span.qtable");
    let notes = std::fs::read_to_string(&path).unwrap();
    let shipped = qtable_engine::file::load(&path).unwrap();
    shipped.validate().unwrap();
    for output in shipped.outputs.iter().chain([&shipped.main]) {
        let destination = output.destination().unwrap();
        assert_eq!((&*destination.host, destination.port), ("127.0.0.1", 9000));
    }
    for scene in &shipped.scenes {
        let line = format!("//   {} ", scene.name);
        assert!(notes.contains(&line), "no note on {:?}", scene.name);
    }
    type Heard = Vec<(String, Vec<OscType>)>;
    // The scene of that name, for so many beats and a little more, at twice the set's tempo.
    let play = |name: &str, beats: u64, moves: &[&str]| -> Heard {
        let receiver = TestReceiver::bind().unwrap();
        let mut p = shipped.clone();
        p.tempo = Tempo::new(240.0).unwrap();
        p.outputs[0].destination_mut().unwrap().port = receiver.addr().port();
        let scene = p.scenes.iter().find(|s| s.name == name).unwrap().id;
        let mut engine = Engine::new(p).unwrap();
        engine.execute(Command::LaunchScene { scene }).unwrap();
        std::thread::sleep(Duration::from_millis(beats * 250 + 350));
        drop(engine);
        let mut heard = Heard::new();
        while let Ok(more) = receiver.wait_for_messages(1, Duration::from_millis(50)) {
            heard.extend(more.into_iter().map(|(_, m)| (m.addr, m.args)));
        }
        // Play sends each parameter once, so one that moves is heard again.
        let mut times = std::collections::BTreeMap::new();
        for (address, _) in &heard {
            *times.entry(&**address).or_insert(0) += 1;
        }
        times.retain(|_, times| *times > 1);
        assert_eq!(times.into_keys().collect::<Vec<_>>(), moves, "{name}");
        heard
    };
    let numbers = |heard: &Heard, address: &str| -> Vec<Vec<f32>> {
        let of = heard.iter().filter(|(a, _)| a == address);
        let float = |arg: &OscType| arg.clone().float().unwrap();
        of.map(|(_, args)| args.iter().map(float).collect())
            .collect()
    };
    let passes = |all: &[Vec<f32>], wanted: &[&[f32]]| {
        for wanted in wanted {
            let close = |sent: &Vec<f32>| {
                sent.len() == wanted.len()
                    && sent.iter().zip(*wanted).all(|(a, b)| (a - b).abs() < 0.06)
            };
            assert!(all.iter().any(close), "never near {wanted:?}");
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let heard = play("Pad", 8, &["/pad/place"]);
            let diamond: [&[f32]; 4] = [&[0.5, 0.85], &[0.85, 0.5], &[0.5, 0.15], &[0.15, 0.5]];
            passes(&numbers(&heard, "/pad/place"), &diamond);
        });
        scope.spawn(|| {
            let heard = play("Path", 8, &["/path/place"]);
            let points: [&[f32]; 4] = [&[0.15, 0.35], &[0.85, 0.8], &[0.9, 0.3], &[0.1, 0.55]];
            passes(&numbers(&heard, "/path/place"), &points);
        });
        scope.spawn(|| play("Draw a path", 8, &[]));
        scope.spawn(|| {
            let heard = play("Colour", 16, &["/colour/wash"]);
            let ends: [&[f32]; 2] = [&[0.08, 0.56, 0.8, 1.0], &[0.8, 0.16, 0.48, 0.4]];
            passes(&numbers(&heard, "/colour/wash"), &ends);
        });
        scope.spawn(|| {
            let heard = play("Fades", 16, &["/fades/lamp"]);
            let colours = numbers(&heard, "/fades/lamp");
            let (orange, blue) = ([1.0, 0.5, 0.0], [0.15, 0.43, 1.0]);
            // Half way by RGB, then by the wheel the short way and the long.
            let halves: [&[f32]; 3] = [&[0.58, 0.47, 0.5], &[1.0, 0.07, 0.92], &[0.07, 1.0, 0.15]];
            passes(&colours, &[&orange, &blue]);
            passes(&colours, &halves);
            let back = |pair: &&[Vec<f32>]| pair[1][0] - pair[0][0] > 0.6 && pair[1][2] < 0.2;
            assert!(colours.windows(2).filter(back).count() >= 3);
        });
        scope.spawn(|| {
            let heard = play("Span", 8, &["/span/window"]);
            let ranges: [&[f32]; 4] = [&[0.1, 0.4], &[0.5, 0.8], &[0.55, 0.62], &[0.2, 0.9]];
            passes(&numbers(&heard, "/span/window"), &ranges);
        });
        scope.spawn(|| {
            let moves = ["/value/flash", "/value/glow", "/value/typed"];
            let heard = play("One value", 8, &moves);
            let one = |address: &str| {
                let of = heard.iter().filter(move |(a, _)| a == address);
                of.map(|(_, args)| match args[..] {
                    [
                        OscType::Color(rosc::OscColor {
                            red,
                            green,
                            blue,
                            alpha,
                        }),
                    ] => [red, green, blue, alpha],
                    _ => panic!("{address} {args:?}"),
                })
                .collect::<Vec<_>>()
            };
            assert!(one("/value/glow").len() > 25);
            assert_eq!(
                one("/value/flash"),
                [[255, 136, 0, 255], [0, 128, 255, 255]]
            );
            let typed = one("/value/typed");
            assert!(typed.iter().all(|&typed| typed == [255, 136, 0, 255]));
        });
        scope.spawn(|| {
            let moves = ["/fades/lamp", "/pad/place", "/path/place", "/span/window"];
            let heard = play("All together", 8, &moves);
            let corners = numbers(&heard, "/pad/place");
            let jump = corners.windows(2).any(|pair| pair[0][0] - pair[1][0] > 0.7);
            assert!(jump, "the path jumps from one side to the other");
            // The first is where the pad stood, which Play sends.
            let circle = numbers(&heard, "/path/place");
            for place in &circle[1..] {
                let radius = (place[0] - 0.5).hypot(place[1] - 0.5);
                assert!((radius - 0.4).abs() < 0.01, "{place:?} is on the circle");
            }
            let sides: [&[f32]; 3] = [&[0.9, 0.5], &[0.5, 0.1], &[0.1, 0.5]];
            passes(&circle, &sides);
            let wheel: [&[f32]; 3] = [&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0], &[0.0, 0.0, 1.0]];
            passes(&numbers(&heard, "/fades/lamp"), &wheel);
            let ranges = numbers(&heard, "/span/window");
            passes(&ranges, &[&[0.1, 0.9], &[0.5, 0.5]]);
            assert!(ranges.iter().all(|range| range[0] <= range[1]));
        });
        scope.spawn(|| play("Your own", 8, &[]));
    });
}
