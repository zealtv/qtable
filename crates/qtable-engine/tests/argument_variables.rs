//! An argument that sends a variable's value in place of one of its own (decided 2026-12-23): the
//! edits that link, rename and take away the variable on every Surface sharing the definition,
//! what a parameter, a hit and a Bang then send, and what a clip copied to another track keeps.
use qtable_engine::edit::{
    self, Carried, DefinitionEdit, EditReport, FieldVariable, LaneEdit, MappingEdit, NewSurface,
    PlacedDefinition, ProjectEdit, SurfaceEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::Duration;

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const BARE: TrackId = TrackId(3);
const OUT: TrackId = TrackId(9);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const B: DeviceId = DeviceId(2);

fn entry(key: &str) -> EntryKey {
    EntryKey(key.into())
}

fn field(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn argument(name: &str, ty: FieldType, control: Control, range: Option<[f64; 2]>) -> FieldDef {
    FieldDef {
        name: name.into(),
        control,
        range,
        ..FieldDef::new(field(&name.to_lowercase()), ty, true)
    }
}

fn parameter(key: &str, fields: Vec<FieldDef>) -> ParameterDef {
    ParameterDef {
        key: entry(key),
        name: key.into(),
        path: OscAddress::Absolute(format!("/live/{key}")),
        description: String::new(),
        fields,
        send_mode: SendMode::Continuous,
        source: None,
    }
}

fn number(name: &str) -> FieldDef {
    argument(name, FieldType::Int, Control::NumberBox, Some([0.0, 999.0]))
}

fn level(name: &str) -> FieldDef {
    argument(name, FieldType::Float, Control::Slider, Some([0.0, 1.0]))
}

fn event(key: &str, fields: Vec<FieldDef>) -> EventDef {
    EventDef {
        key: entry(key),
        name: key.into(),
        path: OscAddress::Absolute(format!("/live/{key}")),
        fields,
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    }
}

/// Tracks 1 and 2 with a Surface each on one definition: events `stop` (Track) and parameters
/// `volume` and `pan` (Track, then a level). Each Surface has a Target Path variable of its own,
/// `box` and `seat`, both with the key `var`. The first Surface holds 0 for every Track and the
/// second 5. Track 3 has no device. Track 1's clip hits `stop` with 7 stored.
fn set(port: u16) -> Project {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: (1..=2)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("Scene {id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Live", "127.0.0.1", port));
    let id = p.definitions.add(DefinitionData {
        events: vec![event("stop", vec![number("Track")])],
        parameters: vec![
            parameter("volume", vec![number("Track"), level("Level")]),
            parameter("pan", vec![number("Track"), level("Level")]),
        ],
        ..DefinitionData::new(SHARED, "Live")
    });
    assert_eq!(id, SHARED);
    for (track, name, variable, held) in [(ONE, "One", "box", 0.0), (TWO, "Two", "seat", 5.0)] {
        let mut instance = SurfaceDevice::new(SHARED);
        instance.variables.push(PathVariable::new(
            VariableKey("var".into()),
            variable,
            VariableValues::range(0, 3),
        ));
        instance.values.seed_all(p.definitions.get(SHARED).unwrap());
        for key in ["stop", "volume", "pan"] {
            instance
                .values
                .set_number(&entry(key), &field("track"), held);
        }
        let mut owner = Track::new(track, name, 2);
        owner.route = Route::single(OUT);
        owner
            .devices
            .push(Device::new_surface(DeviceId(track.0), name, instance));
        p.tracks.push(owner);
    }
    let mut bare = Track::new(BARE, "Bare", 2);
    bare.route = Route::single(OUT);
    p.tracks.push(bare);
    let mut clip = Clip::new(ClipId(1), "Chase", BeatTime(4 * 960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.events.push(hit(A, 7));
    p[ONE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    p
}

fn hit(device: DeviceId, stored: i32) -> Event {
    Event {
        position: BeatTime::ZERO,
        definition: EventRef {
            device,
            key: entry("stop"),
        }
        .into(),
        arguments: vec![OscArgument::Int(stored)],
        variables: Default::default(),
        chance: Chance::ALWAYS,
    }
}

fn link(key: &str, variable: FieldVariable) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit: DefinitionEdit::SetFieldVariable {
            entry: entry(key),
            field: field("track"),
            variable,
        },
    }
}

fn named(name: &str) -> FieldVariable {
    FieldVariable::Named(name.into())
}

/// `edit` applied, and the set still whole: the shared definition's rule holds on every Surface.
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

/// `volume`, `pan` and `stop` linked to one new variable, `track`.
fn linked(port: u16) -> Project {
    let mut p = set(port);
    apply(&mut p, link("volume", FieldVariable::New));
    apply(&mut p, link("pan", named("track")));
    apply(&mut p, link("stop", named("track")));
    p
}

fn surface(p: &Project, device: DeviceId) -> &SurfaceDevice {
    p.surface_view(device).unwrap().instance
}

fn variable<'a>(p: &'a Project, device: DeviceId, name: &str) -> &'a PathVariable {
    surface(p, device).variable_named(name).unwrap()
}

fn on(device: DeviceId, edit: SurfaceEdit) -> ProjectEdit {
    ProjectEdit::EditSurface { device, edit }
}

fn takes(p: &Project, key: &str) -> Option<String> {
    let definition = p.definitions.get(SHARED).unwrap();
    definition.entry_fields(&entry(key)).unwrap().0[0]
        .variable
        .clone()
}

fn variable_ref(track: TrackId, device: DeviceId, name: &str, p: &Project) -> FieldRef {
    FieldRef {
        parameter: ParameterRef::path_variables(track, device),
        field: variable(p, device, name).field_key(),
    }
}

fn set_variable(p: &Project, track: TrackId, device: DeviceId, value: f64) -> ProjectEdit {
    let FieldRef { parameter, field } = variable_ref(track, device, "track", p);
    ProjectEdit::SetParameter {
        target: parameter,
        values: vec![(field, value)],
    }
}

fn level_ref(key: &str, argument: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: ONE,
            device: DeviceRef::Chain(A),
            key: ParameterKey(key.into()),
        },
        field: field(argument),
    }
}

fn argument_ref(target: FieldRef) -> ArgumentRef {
    ArgumentRef {
        device: target.parameter.device,
        parameter: target.parameter.key,
        field: target.field,
    }
}

// The edits.

#[test]
fn a_new_variable_stands_on_every_sharing_surface_at_its_own_value() {
    let mut p = set(9000);
    let report = apply(&mut p, link("volume", FieldVariable::New));
    assert_eq!(report.shared_definition_users, 2);
    assert_eq!(takes(&p, "volume").as_deref(), Some("track"));
    for (device, other, stands) in [(A, "box", 0), (B, "seat", 5)] {
        let new = variable(&p, device, "track");
        assert_eq!(new.values, VariableValues::range(0, 999));
        assert_eq!(new.current(), PathValue::Int(stands));
        // The other variable, under the key both Surfaces share, is left alone.
        assert_eq!(variable(&p, device, other).key.0, "var");
        assert_ne!(new.key.0, "var");
    }
}

#[test]
fn a_named_variable_is_copied_to_a_surface_without_it_and_never_by_its_key() {
    let mut p = set(9000);
    apply(&mut p, link("volume", named("box")));
    // The second Surface's own variable of the same key isn't taken for it.
    let copied = variable(&p, B, "box");
    assert_eq!(copied.key.0, "box", "its key was taken");
    assert_eq!(copied.values, VariableValues::range(0, 3));
    // It holds 5, which 0..3 doesn't: the copy starts at the first value.
    assert_eq!(copied.current(), PathValue::Int(0));
    assert_eq!(variable(&p, B, "seat").key.0, "var");
    // A value the set holds is where the copy starts.
    let mut p = set(9000);
    p.surface_view_mut(B)
        .unwrap()
        .instance_mut()
        .values
        .set_number(&entry("volume"), &field("track"), 2.0);
    apply(&mut p, link("volume", named("box")));
    assert_eq!(variable(&p, B, "box").current(), PathValue::Int(2));
    assert_eq!(
        refused(&p, link("pan", named("row"))),
        "no Surface using this definition has a variable named row"
    );
}

#[test]
fn a_variable_another_surface_holds_with_values_that_do_not_fit_is_refused_by_name() {
    let mut p = set(9000);
    let add = |device, values: &str| {
        on(
            device,
            SurfaceEdit::AddVariable {
                name: "row".into(),
                values: VariableValues::parse(values).unwrap(),
            },
        )
    };
    apply(&mut p, add(A, "0..9"));
    apply(&mut p, add(B, "strings, brass"));
    assert_eq!(
        refused(&p, link("volume", named("row"))),
        "row on Surface \"Two\" on track \"Two\" holds strings, brass: \
         a number argument takes whole numbers, and its values hold names"
    );
}

#[test]
fn a_new_variable_takes_its_values_and_name_from_the_argument() {
    let int = |range| argument("Track", FieldType::Int, Control::NumberBox, range);
    let options = |values: &[OscArgument]| {
        let mut f = argument("Track", FieldType::of(&values[0]), Control::Enum, None);
        f.range = (f.value_type != FieldType::String).then_some([0.0, 1.0]);
        f.options = values
            .iter()
            .map(|value| EnumOption {
                label: match value {
                    OscArgument::String(text) => text.clone(),
                    value => format!("{value:?}"),
                },
                value: value.clone(),
            })
            .collect();
        f.default = values[0].clone();
        f
    };
    let text = |s: &str| OscArgument::String(s.into());
    for (f, values) in [
        (int(Some([0.0, 999.0])), "0..999"),
        (int(Some([-48.0, 48.0])), "0..48"),
        (int(Some([-5.0, -1.0])), "0..3"),
        (
            argument("Track", FieldType::Float, Control::Dial, Some([0.5, 7.5])),
            "1..7",
        ),
        (options(&[text("strings"), text("brass")]), "strings, brass"),
        (options(&[OscArgument::Int(2), OscArgument::Int(8)]), "2, 8"),
        (
            options(&[OscArgument::Int(-2), OscArgument::Int(8)]),
            "0..3",
        ),
        (options(&[text("a b"), text("c")]), "0..3"),
    ] {
        let mut p = set(9000);
        // The argument and each Surface at a value it can hold.
        let start = match f.control {
            Control::Enum => 0.0,
            _ => f.spec().min.max(0.0).min(f.spec().max),
        };
        let mut f = f;
        f.default = f.argument_at(start);
        p.definitions.get_mut(SHARED).unwrap().parameters[0].fields[0] = f;
        for device in [A, B] {
            let mut view = p.surface_view_mut(device).unwrap();
            let held = &mut view.instance_mut().values;
            held.set_number(&entry("volume"), &field("track"), start);
        }
        p.validate().unwrap();
        apply(&mut p, link("volume", FieldVariable::New));
        assert_eq!(variable(&p, A, "track").values.text(), values);
    }
    // An unranged number, only an event's: far enough to hold what each Surface has.
    let mut p = set(9000);
    p.definitions.get_mut(SHARED).unwrap().events[0].fields[0].range = None;
    apply(&mut p, link("stop", FieldVariable::New));
    assert_eq!(variable(&p, A, "track").values.text(), "0..127");
    // Named as the argument reads, then numbered; `var` for one with no name.
    let mut p = set(9000);
    let definition = p.definitions.get_mut(SHARED).unwrap();
    definition.parameters[0].fields[0].name = "Send Level".into();
    definition.parameters[1].fields[0].name = "send level".into();
    definition.events[0].fields[0].name = String::new();
    for key in ["volume", "pan", "stop"] {
        apply(&mut p, link(key, FieldVariable::New));
    }
    let names = ["volume", "pan", "stop"].map(|key| takes(&p, key).unwrap());
    assert_eq!(names, ["send-level", "send-level-2", "var"]);
}

#[test]
fn choosing_variable_takes_the_surface_s_own_of_the_argument_s_name_where_it_fits() {
    let mut p = set(9000);
    let choice = |p: &Project| FieldVariable::for_argument(p, A, &number("Track"));
    assert_eq!(choice(&p), FieldVariable::New);
    apply(&mut p, link("volume", FieldVariable::New));
    assert_eq!(choice(&p), named("track"));
    let bool_ = argument("Track", FieldType::Bool, Control::Toggle, None);
    let on = FieldVariable::for_argument(&p, A, &bool_);
    assert_eq!(on, FieldVariable::New, "a Bool takes none");
}

#[test]
fn choosing_variable_makes_a_new_one_where_a_sharing_surface_s_own_does_not_fit() {
    let mut p = set(9000);
    for (device, values) in [(A, "0..9"), (B, "strings, brass")] {
        let add = SurfaceEdit::AddVariable {
            name: "track".into(),
            values: VariableValues::parse(values).unwrap(),
        };
        apply(&mut p, on(device, add));
    }
    // From either Surface, and the one that would be refused by name is left as it is.
    for device in [A, B] {
        let choice = FieldVariable::for_argument(&p, device, &number("Track"));
        assert_eq!(choice, FieldVariable::New, "{device:?}");
    }
    refused(&p, link("volume", named("track")));
    apply(&mut p, link("volume", FieldVariable::New));
    assert_eq!(takes(&p, "volume").as_deref(), Some("track-2"));
    assert_eq!(variable(&p, B, "track").values.text(), "strings, brass");
}

#[test]
fn turning_back_brings_the_argument_s_own_control_value_and_hits_back() {
    let before = set(9000);
    let mut p = linked(9000);
    let edit = set_variable(&p, ONE, A, 3.0);
    apply(&mut p, edit);
    for key in ["volume", "pan", "stop"] {
        apply(&mut p, link(key, FieldVariable::Off));
    }
    let definition = |p: &Project| p.definitions.get(SHARED).unwrap().clone();
    assert_eq!(definition(&p), definition(&before));
    assert_eq!(surface(&p, B).values, surface(&before, B).values);
    assert_eq!(p[ONE].slots[0].clip, before[ONE].slots[0].clip);
    assert!(surface(&p, A).variable_named("track").is_some(), "it stays");
    // Another Control takes the variable away as well.
    let mut p = linked(9000);
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition: SHARED,
            edit: DefinitionEdit::SetFieldControl {
                entry: entry("volume"),
                field: field("track"),
                control: Control::NumberBox,
            },
        },
    );
    assert_eq!(takes(&p, "volume"), None);
    assert_eq!(
        definition(&p).parameters[0],
        definition(&before).parameters[0]
    );
}

#[test]
fn a_rename_reaches_the_definition_and_every_sharing_surface() {
    let mut p = linked(9000);
    for (track, slot) in [(ONE, 0), (TWO, 0)] {
        if p[track].slots[slot].clip.is_none() {
            let clip = Clip::new(ClipId(20), "Two", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
            p[track].slots[slot].clip = Some(clip);
        }
        apply(
            &mut p,
            ProjectEdit::EditLane {
                track,
                slot,
                edit: LaneEdit::AddMessage("/say {var.track}".into()),
            },
        );
    }
    apply(
        &mut p,
        on(B, SurfaceEdit::SetPath("/{seat}/{track}".into())),
    );
    let rename = |device, from: &str, to: &str, p: &Project| {
        on(
            device,
            SurfaceEdit::RenameVariable {
                variable: variable(p, device, from).key.clone(),
                name: to.into(),
            },
        )
    };
    // One of them has another variable of that name.
    let edit = rename(A, "track", "seat", &p);
    assert_eq!(
        refused(&p, edit),
        "Surface \"Two\" on track \"Two\" already has a variable named seat"
    );
    let edit = rename(A, "track", "strip", &p);
    let report = apply(&mut p, edit);
    assert_eq!(report.shared_definition_users, 2);
    assert_eq!(report.renamed_messages, 2);
    assert_eq!(report.stranded_messages, 0);
    for key in ["volume", "pan", "stop"] {
        assert_eq!(takes(&p, key).as_deref(), Some("strip"));
    }
    assert_eq!(surface(&p, B).path.as_str(), "/{seat}/{strip}");
    assert_eq!(variable(&p, B, "strip").current(), PathValue::Int(5));
    // One no argument takes is this Surface's alone.
    let edit = rename(A, "box", "cell", &p);
    assert_eq!(apply(&mut p, edit).shared_definition_users, 0);
    assert!(surface(&p, B).variable_named("cell").is_none());
}

#[test]
fn a_variable_in_use_is_not_deleted_and_keeps_values_its_arguments_can_send() {
    let p = linked(9000);
    let key = variable(&p, A, "track").key.clone();
    let delete = on(A, SurfaceEdit::RemoveVariable(key.clone()));
    assert_eq!(
        refused(&p, delete.clone()),
        "track is used by stop, volume and 1 more; choose another Control for them first"
    );
    let values = |text: &str| {
        on(
            A,
            SurfaceEdit::SetVariableValues {
                variable: key.clone(),
                values: VariableValues::parse(text).unwrap(),
            },
        )
    };
    let why = refused(&p, values("strings, brass"));
    assert!(
        why.ends_with("takes whole numbers, and its values hold names"),
        "{why}"
    );
    let mut narrowed = p.clone();
    apply(&mut narrowed, values("0..7"));
    assert_eq!(variable(&narrowed, B, "track").values.text(), "0..999");
    // A type the variable doesn't fit is refused, with the reason.
    let retype = |ty| ProjectEdit::EditDefinition {
        definition: SHARED,
        edit: DefinitionEdit::SetFieldType {
            entry: entry("volume"),
            field: field("track"),
            value_type: ty,
        },
    };
    let why = refused(&p, retype(FieldType::Bool));
    assert!(why.ends_with("a Bool argument takes no variable"), "{why}");
    apply(&mut p.clone(), retype(FieldType::Float));
    // Once none takes it, it goes.
    let mut p = p;
    for key in ["volume", "pan"] {
        apply(&mut p, link(key, FieldVariable::Off));
    }
    assert_eq!(
        refused(&p, delete.clone()),
        "track is used by stop; choose another Control for it first"
    );
    apply(&mut p, link("stop", FieldVariable::Off));
    apply(&mut p, delete);
}

#[test]
fn a_parameter_s_last_control_stays_and_an_event_may_give_up_all() {
    let mut p = linked(9000);
    let level = ProjectEdit::EditDefinition {
        definition: SHARED,
        edit: DefinitionEdit::SetFieldVariable {
            entry: entry("volume"),
            field: field("level"),
            variable: FieldVariable::New,
        },
    };
    assert!(refused(&p, level).ends_with("make it an event instead"));
    let remove = ProjectEdit::EditDefinition {
        definition: SHARED,
        edit: DefinitionEdit::RemoveField {
            entry: entry("volume"),
            field: field("level"),
        },
    };
    assert!(refused(&p, remove).ends_with("make it an event instead"));
    // `stop` has given up its only one already.
    assert_eq!(takes(&p, "stop").as_deref(), Some("track"));
    apply(&mut p, link("stop", FieldVariable::Off));
}

#[test]
fn a_surface_that_comes_to_use_the_definition_gets_its_variables() {
    let mut p = linked(9000);
    let edit = set_variable(&p, ONE, A, 3.0);
    apply(&mut p, edit);
    let place = |track, definition| ProjectEdit::PlaceSurfaces {
        definitions: vec![],
        surfaces: vec![NewSurface {
            track,
            definition,
            path: Path::default(),
            at: None,
        }],
    };
    apply(&mut p, place(BARE, PlacedDefinition::Existing(SHARED)));
    let placed = p[BARE].devices[0].id;
    let copied = variable(&p, placed, "track");
    assert_eq!(
        (copied.key.0.as_str(), copied.current()),
        ("track", PathValue::Int(3))
    );
    // Use Definition, from a Surface with a definition of its own.
    let mut q = linked(9000);
    let kind = NewDevice::Surface;
    apply(
        &mut q,
        ProjectEdit::AddDevice {
            track: BARE,
            kind,
            at: None,
        },
    );
    let own = q[BARE].devices[0].id;
    let use_it = on(own, SurfaceEdit::UseDefinition(SHARED));
    let mut used = q.clone();
    apply(&mut used, use_it.clone());
    assert_eq!(variable(&used, own, "track").values.text(), "0..999");
    // One of the same name that doesn't fit refuses it.
    apply(
        &mut q,
        on(
            own,
            SurfaceEdit::AddVariable {
                name: "track".into(),
                values: VariableValues::names(["strings"]),
            },
        ),
    );
    assert!(refused(&q, use_it).contains("takes the variable track"));
    // A replaced definition keeps the rule: a name no Surface has is refused.
    let mut with = DefinitionData::clone(p.definitions.get(SHARED).unwrap());
    with.parameters[0].fields[0].variable = Some("row".into());
    let replace = ProjectEdit::ReplaceDefinition {
        definition: SHARED,
        with,
    };
    assert!(refused(&p, replace).contains("this Surface declares none of that name"));
}

#[test]
fn every_edit_undoes_and_redoes_in_one_step() {
    let mut engine = Engine::new(set(9000)).unwrap();
    let key = |p: &Project| variable(p, A, "track").key.clone();
    type Step = Box<dyn Fn(&Project) -> ProjectEdit>;
    let steps: Vec<Step> = vec![
        Box::new(|_| link("volume", FieldVariable::New)),
        Box::new(|_| link("pan", named("track"))),
        Box::new(|_| link("stop", named("box"))),
        Box::new(move |p| {
            on(
                A,
                SurfaceEdit::RenameVariable {
                    variable: key(p),
                    name: "strip".into(),
                },
            )
        }),
        Box::new(|_| on(B, SurfaceEdit::MakeUnique)),
        Box::new(|_| on(B, SurfaceEdit::UseDefinition(SHARED))),
        Box::new(|_| link("volume", FieldVariable::Off)),
    ];
    let mut states = vec![engine.project().clone()];
    for step in &steps {
        let edit = step(engine.project());
        engine.execute(Command::Edit(edit)).unwrap();
        engine.project().validate().unwrap();
        states.push(engine.project().clone());
    }
    for (command, states) in [
        (
            Command::Undo,
            states.iter().rev().skip(1).collect::<Vec<_>>(),
        ),
        (Command::Redo, states.iter().skip(1).collect()),
    ] {
        for state in states {
            engine.execute(command.clone()).unwrap();
            assert_eq!(engine.project().tracks, state.tracks);
            assert_eq!(engine.project().definitions, state.definitions);
        }
    }
}

#[test]
fn the_argument_s_own_envelope_mapping_and_reads_go() {
    let mut p = set(9000);
    for target in ["track", "level"] {
        let clip = p[ONE].slots[0].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: argument_ref(level_ref("volume", target)),
            region: None,
            points: vec![Breakpoint {
                time: BeatTime::ZERO,
                value: 1.0,
                curve: 0.0,
            }],
        }));
    }
    let track_control = ControlRef::Argument(level_ref("volume", "track"));
    let level_control = ControlRef::Argument(level_ref("volume", "level"));
    for text in ["/say {surface.volume.track}", "/say {surface.volume.level}"] {
        apply(
            &mut p,
            ProjectEdit::EditLane {
                track: ONE,
                slot: 0,
                edit: LaneEdit::AddMessage(text.into()),
            },
        );
    }
    assert!(describe_control(&p, &track_control).is_some());
    let report = apply(&mut p, link("volume", FieldVariable::New));
    assert_eq!(report.removed_lanes, 1);
    assert_eq!(report.stranded_messages, 1);
    assert!(
        describe_control(&p, &track_control).is_none(),
        "nothing to map"
    );
    assert!(describe_control(&p, &level_control).is_some());
    let fields: Vec<_> = p[ONE].fields(&p.definitions).collect();
    assert!(!fields.contains(&level_ref("volume", "track")));
    assert!(fields.contains(&level_ref("volume", "level")));
    // The parameter still lists it, in place.
    let info = p
        .parameter(&level_ref("volume", "track").parameter)
        .unwrap();
    assert_eq!(info.fields.len(), 2);
    let read = Reference::new(entry("volume"), Some(field("track")));
    let why = p[ONE]
        .resolve_reference(&p.definitions, &read)
        .err()
        .unwrap()
        .to_string();
    let write = Reference::variable("track").text();
    assert_eq!(
        why,
        format!("volume.track takes the variable track: write {{{write}}}")
    );
    // An event's argument loses its mapping too.
    let stop = ControlRef::EventArgument {
        track: ONE,
        event: EventRef {
            device: A,
            key: entry("stop"),
        },
        field: field("track"),
    };
    assert!(describe_control(&p, &stop).is_some());
    apply(
        &mut p,
        ProjectEdit::EditMapping(MappingEdit::Add {
            source: Source::Key(KeySource {
                key: KeyName("s".into()),
            }),
            control: stop.clone(),
            min: 0.0,
            max: 1.0,
        }),
    );
    let report = apply(&mut p, link("stop", named("track")));
    assert_eq!(report.removed_mappings, 1);
    assert!(describe_control(&p, &stop).is_none());
}

// The sending.

/// Every message now waiting and those that follow within 200 ms.
fn sent(receiver: &TestReceiver) -> Vec<(String, Vec<OscType>)> {
    let mut all = Vec::new();
    while let Ok(messages) = receiver.wait_for_messages(1, Duration::from_millis(200)) {
        all.extend(messages.into_iter().map(|(_, m)| (m.addr, m.args)));
    }
    all
}

fn message(key: &str, track: i32, level: Option<f32>) -> (String, Vec<OscType>) {
    let level = level.map(OscType::Float);
    let args = std::iter::once(OscType::Int(track)).chain(level).collect();
    (format!("/live/{key}"), args)
}

fn set_level(key: &str, value: f64) -> ProjectEdit {
    let FieldRef { parameter, field } = level_ref(key, "level");
    ProjectEdit::SetParameter {
        target: parameter,
        values: vec![(field, value)],
    }
}

/// `linked` with track 2 quiet, running.
fn running(receiver: &TestReceiver) -> Engine {
    let mut p = linked(receiver.addr().port());
    p[TWO].mixer.active = false;
    Engine::new(p).unwrap()
}

fn run(engine: &mut Engine, edit: ProjectEdit) {
    engine.execute(Command::Edit(edit)).unwrap();
}

fn launch(engine: &mut Engine, slot: usize) {
    engine
        .execute(Command::LaunchClip { track: ONE, slot })
        .unwrap();
}

#[test]
fn a_variable_change_sends_nothing_and_the_next_move_carries_it() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = running(&receiver);
    run(&mut engine, set_level("volume", 0.85));
    assert_eq!(sent(&receiver), [message("volume", 0, Some(0.85))]);
    let edit = set_variable(engine.project(), ONE, A, 3.0);
    run(&mut engine, edit);
    assert_eq!(sent(&receiver), [], "the variable moved");
    run(&mut engine, set_level("volume", 0.85));
    assert_eq!(sent(&receiver), [], "the control didn't move");
    run(&mut engine, set_level("volume", 0.86));
    assert_eq!(sent(&receiver), [message("volume", 3, Some(0.86))]);
    // Back to track 0, to the value it last had there: the last send was to track 3.
    let edit = set_variable(engine.project(), ONE, A, 0.0);
    run(&mut engine, edit);
    run(&mut engine, set_level("volume", 0.85));
    assert_eq!(sent(&receiver), [message("volume", 0, Some(0.85))]);
    // The argument's own number again, 0 here, and linking it again: neither sends.
    run(&mut engine, link("volume", FieldVariable::Off));
    run(&mut engine, link("volume", named("track")));
    assert_eq!(sent(&receiver), []);
}

#[test]
fn with_send_at_play_off_only_a_moved_control_sends_and_it_carries_the_variable() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = linked(receiver.addr().port());
    p[TWO].mixer.active = false;
    apply(&mut p, on(A, SurfaceEdit::SetSendAtPlay(false)));
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    assert_eq!(sent(&receiver), [], "Play");
    let edit = set_variable(engine.project(), ONE, A, 3.0);
    run(&mut engine, edit);
    assert_eq!(sent(&receiver), [], "the variable moved before any send");
    run(&mut engine, set_level("volume", 0.86));
    assert_eq!(sent(&receiver), [message("volume", 3, Some(0.86))]);
    // The same once it has sent: the variable moves, then Play again.
    let edit = set_variable(engine.project(), ONE, A, 4.0);
    run(&mut engine, edit);
    assert_eq!(sent(&receiver), [], "the variable moved after a send");
    engine.execute(Command::Stop).unwrap();
    engine.execute(Command::Play).unwrap();
    assert_eq!(sent(&receiver), [], "Play after a send");
    run(&mut engine, set_level("volume", 0.5));
    assert_eq!(sent(&receiver), [message("volume", 4, Some(0.5))]);
    // Taking the variable off the argument, and giving it back, moves no control either.
    run(&mut engine, link("volume", FieldVariable::Off));
    run(&mut engine, link("volume", named("track")));
    assert_eq!(sent(&receiver), [], "the argument's Control changed");
    // Switched on, Play sends each parameter with the variable's value.
    run(&mut engine, on(A, SurfaceEdit::SetSendAtPlay(true)));
    engine.execute(Command::Stop).unwrap();
    engine.execute(Command::Play).unwrap();
    let mut all = sent(&receiver);
    all.retain(|(address, _)| address == "/live/volume");
    assert_eq!(all, [message("volume", 4, Some(0.5))]);
}

#[test]
fn an_envelope_on_the_variable_gives_each_send_its_number_at_its_beat() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = linked(receiver.addr().port());
    p[TWO].mixer.active = false;
    p[ONE].delay_ms = 120.0;
    let track = argument_ref(variable_ref(ONE, A, "track", &p));
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    for (target, points) in [
        (
            track,
            [(0, 0.0), (960, 0.0), (960, 2.0), (1200, 2.0), (1200, 9.0)],
        ),
        (
            argument_ref(level_ref("volume", "level")),
            [
                (0, 0.25),
                (960, 0.25),
                (960, 0.5),
                (1920, 0.5),
                (1920, 0.75),
            ],
        ),
    ] {
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target,
            region: None,
            points: points
                .iter()
                .map(|&(time, value)| Breakpoint {
                    time: BeatTime(time),
                    value,
                    curve: 0.0,
                })
                .collect(),
        }));
    }
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine, 0);
    let volume: Vec<_> = receiver
        .wait_for_messages(4, Duration::from_secs(5))
        .unwrap()
        .into_iter()
        .map(|(_, m)| (m.addr, m.args))
        .filter(|(address, _)| address == "/live/volume")
        .collect();
    assert_eq!(
        volume,
        [
            message("volume", 0, Some(0.25)),
            message("volume", 2, Some(0.5)),
            message("volume", 9, Some(0.75)),
        ]
    );
}

#[test]
fn a_hit_follows_the_variable_moved_after_it_was_planned_and_a_pin_holds() {
    // A second of delay plans the hit well before it goes; the variable moves in between, at a
    // fixed address, so only the argument can differ.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = linked(receiver.addr().port());
    p[TWO].mixer.active = false;
    let key = variable(&p, A, "track").key.clone();
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.events[0].position = BeatTime(960);
    let mut pinned = hit(A, 7);
    pinned.position = BeatTime(1200);
    pinned.variables.insert(key, PathValue::Int(12));
    clip.events.push(pinned);
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine, 0);
    std::thread::sleep(Duration::from_millis(250));
    let edit = set_variable(engine.project(), ONE, A, 4.0);
    run(&mut engine, edit);
    let stops: Vec<_> = {
        std::thread::sleep(Duration::from_millis(500));
        let sent = sent(&receiver).into_iter();
        sent.filter(|(address, _)| address == "/live/stop")
            .collect()
    };
    assert_eq!(stops, [message("stop", 4, None), message("stop", 12, None)]);
}

#[test]
fn a_bang_and_a_preview_carry_the_variable() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = running(&receiver);
    let edit = set_variable(engine.project(), ONE, A, 6.0);
    run(&mut engine, edit);
    let stop = EventRef {
        device: A,
        key: entry("stop"),
    };
    engine
        .execute(Command::FireEvent {
            track: ONE,
            event: stop.clone(),
        })
        .unwrap();
    assert_eq!(sent(&receiver), [message("stop", 6, None)]);
    // What a client previews is what goes.
    let p = engine.project();
    let send = p[ONE]
        .event_message(
            &p.definitions,
            &stop,
            &NO_PINS,
            Draw::default,
            &no_references,
        )
        .unwrap();
    let own = [OscArgument::Int(7)];
    let shown = send
        .arguments(&own, &Draw::default(), &no_references)
        .unwrap();
    assert_eq!(*shown, [OscArgument::Int(6)]);
    // The pins a hit may hold include the argument's variable, though the address is fixed.
    let view = p.surface_view(A).unwrap();
    let event = view.event(&entry("stop")).unwrap();
    let names = |fields: &[FieldDef]| -> Vec<String> {
        let taken = view.entry_variables(&event.path, fields);
        taken.iter().map(|v| v.name.clone()).collect()
    };
    assert_eq!(names(&event.fields), ["track"]);
    assert_eq!(names(&[]), [""; 0]);
    // Those its arguments take are told apart from what the Target Path adds.
    let own = view.argument_variables(&event.fields);
    assert_eq!(own.iter().map(|v| &*v.name).collect::<Vec<_>>(), ["track"]);
    assert!(view.argument_variables(&[]).is_empty());
}

#[test]
fn floats_and_text_send_the_variable_in_their_own_type() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port());
    p[TWO].mixer.active = false;
    for (key, ty) in [("volume", FieldType::Float), ("pan", FieldType::String)] {
        apply(
            &mut p,
            ProjectEdit::EditDefinition {
                definition: SHARED,
                edit: DefinitionEdit::SetFieldType {
                    entry: entry(key),
                    field: field("track"),
                    value_type: ty,
                },
            },
        );
    }
    apply(&mut p, link("volume", FieldVariable::New));
    apply(&mut p, link("pan", named("track")));
    let edit = set_variable(&p, ONE, A, 3.0);
    apply(&mut p, edit);
    let mut engine = Engine::new(p).unwrap();
    run(&mut engine, set_level("volume", 0.5));
    run(&mut engine, set_level("pan", 0.5));
    let mut sent = sent(&receiver);
    sent.sort_by(|a, b| a.0.cmp(&b.0));
    let text = OscType::String("3".into());
    assert_eq!(
        sent,
        [
            ("/live/pan".into(), vec![text, OscType::Float(0.5)]),
            (
                "/live/volume".into(),
                vec![OscType::Float(3.0), OscType::Float(0.5)]
            ),
        ]
    );
}

// Clips carried between tracks.

/// Track 1's clip copied to `to`, with a hit pinning 12 after the one that follows.
fn copy_to(p: &mut Project, to: TrackId) -> EditReport {
    let key = variable(p, A, "track").key.clone();
    let mut pinned = hit(A, 7);
    pinned.position = BeatTime(960);
    pinned.variables.insert(key, PathValue::Int(12));
    p[ONE].slots[0].clip.as_mut().unwrap().events.push(pinned);
    p.validate().unwrap();
    copy(p, to)
}

/// Track 1's clip copied to `to` as it stands.
fn copy(p: &mut Project, to: TrackId) -> EditReport {
    let clip = p[ONE].slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, &p[ONE], &clip);
    apply(
        p,
        ProjectEdit::PasteClip {
            track: to,
            slot: 1,
            clip: Box::new(clip),
            carried,
        },
    )
}

fn pasted(p: &Project, track: TrackId) -> (&Clip, Vec<OscArgument>) {
    let clip = p[track].slots[1].clip.as_ref().unwrap();
    let held = clip.events.iter().map(|e| e.arguments[0].clone()).collect();
    (clip, held)
}

#[test]
fn a_clip_copied_to_a_track_without_the_event_keeps_what_its_hits_sent() {
    let mut p = linked(9000);
    let edit = set_variable(&p, ONE, A, 3.0);
    apply(&mut p, edit);
    let target = argument_ref(level_ref("volume", "level"));
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target,
        region: None,
        points: vec![Breakpoint {
            time: BeatTime::ZERO,
            value: 0.5,
            curve: 0.0,
        }],
    }));
    let report = copy_to(&mut p, BARE);
    assert_eq!(
        report.unpinned_hits, 0,
        "a pin's number stays, as the argument"
    );
    let (clip, held) = pasted(&p, BARE);
    assert_eq!(held, [OscArgument::Int(3), OscArgument::Int(12)]);
    assert!(clip.events.iter().all(|e| e.variables.is_empty()));
    let new = p.surface_view(p[BARE].devices[0].id).unwrap();
    assert!(new.variables().is_empty());
    let (event, volume) = (&new.events()[0], &new.parameters()[0]);
    assert_eq!(
        (&event.fields[0].variable, &volume.fields[0].variable),
        (&None, &None)
    );
    // A Bang and the parameter go where they went on the old track.
    assert_eq!(new.number(&event.key, &event.fields[0]), 3.0);
    assert_eq!(new.number(&volume.key, &volume.fields[0]), 3.0);
}

#[test]
fn a_clip_copied_to_a_track_with_the_event_follows_that_surface() {
    let mut p = linked(9000);
    copy_to(&mut p, TWO);
    let (clip, held) = pasted(&p, TWO);
    assert_eq!(
        held,
        [OscArgument::Int(7), OscArgument::Int(7)],
        "kept as stored"
    );
    assert!(clip.events[0].variables.is_empty());
    assert_eq!(clip.events[1].variables.len(), 1, "its pin fits there");
    // On a Surface whose own copy of the event takes no variable, they hold what they sent.
    let mut p = linked(9000);
    apply(&mut p, on(B, SurfaceEdit::MakeUnique));
    let own = surface(&p, B).definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition: own,
            edit: DefinitionEdit::SetFieldVariable {
                entry: entry("stop"),
                field: field("track"),
                variable: FieldVariable::Off,
            },
        },
    );
    copy_to(&mut p, TWO);
    let (_, held) = pasted(&p, TWO);
    assert_eq!(held, [OscArgument::Int(0), OscArgument::Int(12)]);
}

#[test]
fn an_envelope_on_an_argument_that_takes_a_variable_where_it_lands_goes() {
    let mut p = set(9000);
    apply(&mut p, on(B, SurfaceEdit::MakeUnique));
    let own = surface(&p, B).definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition: own,
            edit: DefinitionEdit::SetFieldVariable {
                entry: entry("volume"),
                field: field("track"),
                variable: FieldVariable::New,
            },
        },
    );
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: argument_ref(level_ref("volume", "track")),
        region: None,
        points: vec![Breakpoint {
            time: BeatTime::ZERO,
            value: 1.0,
            curve: 0.0,
        }],
    }));
    let clip = p[ONE].slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, &p[ONE], &clip);
    let report = apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: TWO,
            slot: 1,
            clip: Box::new(clip),
            carried,
        },
    );
    assert_eq!(report.removed_lanes, 1);
    assert!(p[TWO].slots[1].clip.as_ref().unwrap().lanes.is_empty());
}

/// What `hit` on `track` sends: its address and arguments.
fn sends(p: &Project, track: TrackId, hit: &Event) -> (OscAddress, Vec<OscArgument>) {
    let reference = hit.definition.event().unwrap();
    let pins = &hit.variables;
    let send = p[track]
        .event_message(
            &p.definitions,
            reference,
            pins,
            Draw::default,
            &no_references,
        )
        .unwrap();
    let arguments = send.arguments(&hit.arguments, &Draw::default(), &no_references);
    (send.piece.into_owned(), arguments.unwrap().into_owned())
}

/// Track 1's one hit pinned to `value` for the variable `name`, its event at `path`.
fn pin(p: &mut Project, path: OscAddress, name: &str, value: u32) {
    let definition = p.definitions.get_mut(SHARED).unwrap();
    definition.events[0].path = path;
    let key = variable(p, A, name).key.clone();
    let hits = &mut p[ONE].slots[0].clip.as_mut().unwrap().events;
    hits[0].variables.insert(key, PathValue::Int(value));
    p.validate().unwrap();
}

fn whole(path: &str) -> OscAddress {
    OscAddress::Absolute(path.into())
}

fn under(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn set_values(p: &mut Project, device: DeviceId, name: &str, values: &str) {
    let edit = SurfaceEdit::SetVariableValues {
        variable: variable(p, device, name).key.clone(),
        values: VariableValues::parse(values).unwrap(),
    };
    apply(p, on(device, edit));
}

#[test]
fn a_pin_goes_to_the_variable_that_fills_the_argument_there_whatever_its_key() {
    // Linking `box`, whose key is `var`, gives the second Surface a copy keyed `box`: `var` is
    // its `seat`.
    let mut p = set(9000);
    apply(&mut p, link("stop", named("box")));
    pin(&mut p, whole("/live/stop"), "box", 3);
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 0);
    let hit = pasted(&p, TWO).0.events[0].clone();
    let box_ = variable(&p, B, "box").key.clone();
    assert_eq!(hit.variables, [(box_, PathValue::Int(3))].into());
    assert_eq!(sends(&p, TWO, &hit).1, [OscArgument::Int(3)]);

    // A value its set doesn't hold goes, and the report says so: the hit follows the Surface.
    set_values(&mut p, B, "box", "0..1");
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 1);
    let hit = pasted(&p, TWO).0.events[0].clone();
    assert!(hit.variables.is_empty());
    assert_eq!(sends(&p, TWO, &hit).1, [OscArgument::Int(0)]);

    // Under another name, on a Surface with a definition of its own.
    set_values(&mut p, B, "box", "0..3");
    apply(&mut p, on(B, SurfaceEdit::MakeUnique));
    let rename = SurfaceEdit::RenameVariable {
        variable: variable(&p, B, "box").key.clone(),
        name: "cell".into(),
    };
    apply(&mut p, on(B, rename));
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 0);
    let hit = pasted(&p, TWO).0.events[0].clone();
    assert_eq!(sends(&p, TWO, &hit).1, [OscArgument::Int(3)]);
}

#[test]
fn a_pin_in_the_target_path_goes_to_the_variable_of_its_name() {
    let paths = |p: &mut Project, a: &str, b: &str| {
        apply(p, on(A, SurfaceEdit::SetPath(a.into())));
        apply(p, on(B, SurfaceEdit::SetPath(b.into())));
    };
    // The second Surface has a `box` too, beside `seat`, which has the first one's key.
    let mut p = set(9000);
    let add = SurfaceEdit::AddVariable {
        name: "box".into(),
        values: VariableValues::range(0, 3),
    };
    apply(&mut p, on(B, add));
    paths(&mut p, "/{box}", "/{seat}/{box}");
    pin(&mut p, under("/stop"), "box", 3);
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 0);
    let hit = pasted(&p, TWO).0.events[0].clone();
    assert_eq!(sends(&p, TWO, &hit).0, under("/0/3/stop"));

    // With no `box` there, the variable of its key is the same one renamed.
    let mut p = set(9000);
    paths(&mut p, "/{box}", "/{seat}");
    pin(&mut p, under("/stop"), "box", 3);
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 0);
    let hit = pasted(&p, TWO).0.events[0].clone();
    assert_eq!(sends(&p, TWO, &hit).0, under("/3/stop"));

    // Unless the first Surface has a variable of that name as well.
    let mut p = set(9000);
    let add = SurfaceEdit::AddVariable {
        name: "seat".into(),
        values: VariableValues::range(0, 3),
    };
    apply(&mut p, on(A, add));
    paths(&mut p, "/{box}/{seat}", "/{seat}");
    pin(&mut p, under("/stop"), "box", 3);
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 1);
    assert!(pasted(&p, TWO).0.events[0].variables.is_empty());
}

#[test]
fn a_pin_that_only_filled_an_argument_goes_uncounted_from_a_relative_event_too() {
    // The Target Path has no brace, so the event's address never took the variable.
    let mut p = linked(9000);
    apply(&mut p, on(A, SurfaceEdit::SetPath("/live".into())));
    pin(&mut p, under("/stop"), "track", 12);
    assert_eq!(copy(&mut p, BARE).unpinned_hits, 0, "it lost nothing");
    let (clip, held) = pasted(&p, BARE);
    assert_eq!(held, [OscArgument::Int(12)]);
    assert!(clip.events[0].variables.is_empty());

    // Nor does it take hold of another variable that has its key where it lands: `seat`, in the
    // path of a Surface whose own copy of the event takes no variable.
    let mut p = set(9000);
    apply(&mut p, on(B, SurfaceEdit::MakeUnique));
    apply(&mut p, on(B, SurfaceEdit::SetPath("/{seat}".into())));
    let own = surface(&p, B).definition;
    p.definitions.get_mut(own).unwrap().events[0].path = under("/stop");
    apply(&mut p, link("stop", named("box")));
    pin(&mut p, under("/stop"), "box", 3);
    assert_eq!(copy(&mut p, TWO).unpinned_hits, 0);
    let hit = pasted(&p, TWO).0.events[0].clone();
    let sent = (under("/0/stop"), vec![OscArgument::Int(3)]);
    assert_eq!(sends(&p, TWO, &hit), sent);
}

#[test]
fn an_adopted_argument_s_range_holds_what_its_hits_pinned() {
    let mut p = set(9000);
    let argument = &mut p.definitions.get_mut(SHARED).unwrap().events[0].fields[0];
    (argument.control, argument.range) = (Control::Slider, Some([0.0, 10.0]));
    p.validate().unwrap();
    apply(&mut p, link("stop", FieldVariable::New));
    set_values(&mut p, A, "track", "0..999");
    pin(&mut p, whole("/live/stop"), "track", 500);
    copy(&mut p, BARE);
    assert_eq!(pasted(&p, BARE).1, [OscArgument::Int(500)]);
    let new = p.surface_view(p[BARE].devices[0].id).unwrap();
    assert_eq!(new.events()[0].fields[0].range, Some([0.0, 500.0]));
}

#[test]
fn a_pasted_hit_leaves_those_already_in_the_clip_as_they_are() {
    let mut p = linked(9000);
    let edit = set_variable(&p, ONE, A, 3.0);
    apply(&mut p, edit);
    // Copied while the argument takes the variable, and pasted once it no longer does.
    let source = p[ONE].slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, &p[ONE], &source);
    let event = Event {
        position: BeatTime(960),
        ..source.events[0].clone()
    };
    apply(&mut p, link("stop", FieldVariable::Off));
    let add = ProjectEdit::AddEvent {
        track: ONE,
        slot: 0,
        event,
        carried: carried.into_iter().next().map(Box::new),
    };
    apply(&mut p, add);
    let clip = p[ONE].slots[0].clip.as_ref().unwrap();
    let held: Vec<_> = clip.events.iter().map(|e| &e.arguments[0]).collect();
    assert_eq!(held, [&OscArgument::Int(7), &OscArgument::Int(3)]);
}

#[test]
fn a_hit_pasted_back_after_a_rename_keeps_its_pin() {
    let mut p = linked(9000);
    pin(&mut p, whole("/live/stop"), "track", 12);
    let source = p[ONE].slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, &p[ONE], &source);
    let rename = SurfaceEdit::RenameVariable {
        variable: variable(&p, A, "track").key.clone(),
        name: "strip".into(),
    };
    apply(&mut p, on(A, rename));
    let paste = ProjectEdit::PasteClip {
        track: ONE,
        slot: 1,
        clip: Box::new(source),
        carried,
    };
    assert_eq!(apply(&mut p, paste).unpinned_hits, 0);
    let hit = pasted(&p, ONE).0.events[0].clone();
    assert_eq!(sends(&p, ONE, &hit).1, [OscArgument::Int(12)]);
}
