//! A script's reads of a control that isn't as its text has it, or doesn't stay so: two of one name, another
//! kind, another scale, one that a lane or an LFO moves, and one renamed or removed as the clip plays. On a
//! real worker heard on a socket.
use super::script_control_tests::{Change, Played, played_through};
use super::*;
use crate::model::*;
use crate::scheduler::runs::tests::{TRACK, gain, level, project};

const KIT: DeviceId = DeviceId(70);
const KIT_2: DeviceId = DeviceId(71);

fn field(key: &str, value_type: FieldType) -> FieldDef {
    FieldDef::new(FieldKey(key.into()), value_type, true)
}

/// A number from 0 to `high`, which stands at `at`.
fn number(high: f64, at: f32) -> FieldDef {
    FieldDef {
        range: Some([0.0, high]),
        default: OscArgument::Float(at),
        ..field("f1", FieldType::Float)
    }
}

/// `p` with a Surface called `name` that has the control `busy`, of `fields`.
fn with_busy(mut p: Project, id: DeviceId, name: &str, fields: Vec<FieldDef>) -> Project {
    let mut device = NewDevice::Surface.build(id, &mut p.definitions);
    device.name = name.into();
    let track = &mut p.tracks[0];
    track.devices.push(device);
    let surface = track.surface_view_mut(&mut p.definitions, id).unwrap();
    surface.into_definition().parameters.push(ParameterDef {
        key: EntryKey("busy".into()),
        name: String::new(),
        path: OscAddress::Relative("/busy".into()),
        fields,
        send_mode: SendMode::Off,
        description: String::new(),
        source: None,
    });
    p.seed_values();
    p.validate().unwrap();
    p
}

fn busy(fields: Vec<FieldDef>) -> Project {
    with_busy(project(true, vec![]), KIT, "Kit", fields)
}

/// A row that sends the control, and one that plays as often as it says: 0 never, 100 always.
const ROWS: &str = "x in 1/4 /a {surface.busy}\nx in 1/4 chance {surface.busy} /b 1";

fn through(p: Project, line: &str, changes: &[(u64, Change)], time: u64) -> Played {
    played_through(p, &format!("{line}\n{ROWS}"), changes, time)
}

fn all(values: &[f32], value: f32) -> bool {
    values.len() >= 2 && values.iter().all(|held| *held == value)
}

#[test]
fn two_controls_of_one_name_play_the_default_and_are_told_of_once() {
    let p = with_busy(
        busy(vec![number(1.0, 0.0)]),
        KIT_2,
        "Bass",
        vec![number(1.0, 0.0)],
    );
    let played = through(p, "control busy 100.0 0..100", &[], 500);
    assert!(all(&played.floats("/a"), 100.0), "{:?}", played.args("/a"));
    assert!(played.args("/b").len() >= 2);
    assert_eq!(
        played.told(),
        [
            "Clip 'clip': two Surfaces on this track have a parameter 'busy'; write \
          surface(\"Kit\").busy or surface(\"Bass\").busy; this script plays on with 100"
        ]
    );
}

#[test]
fn a_control_of_another_kind_gives_the_default_and_is_told_of_once() {
    let pad = || {
        let parts = ["x", "y"].map(|key| FieldDef {
            range: Some([0.0, 1.0]),
            ..field(key, FieldType::Float)
        });
        parts.to_vec()
    };
    let names = FieldDef {
        control: Control::Enum,
        default: OscArgument::String("saw".into()),
        options: vec![EnumOption {
            label: "saw".into(),
            value: OscArgument::String("saw".into()),
        }],
        ..field("f1", FieldType::String)
    };
    for (fields, why) in [
        (
            vec![field("f1", FieldType::Bool)],
            "busy on Kit is a switch; this script expects a number, and",
        ),
        (
            vec![names],
            "busy on Kit is a list; this script expects a number, and",
        ),
        (
            pad(),
            "busy on Kit is a pad; this script expects a number, and",
        ),
    ] {
        let played = through(busy(fields), "control busy 100.0 0..100", &[], 400);
        assert!(all(&played.floats("/a"), 100.0), "{why}");
        assert!(played.args("/b").len() >= 2, "{why}");
        let told = format!("Clip 'clip': {why} plays on with 100");
        assert_eq!(played.told(), [told]);
    }
    // A pad is told of once, not for each way.
    let text = "control busy 0.5 0.25\nx in 1/4 /a {surface.busy.x}\n  /b {surface.busy.y}";
    let played = played_through(busy(vec![number(1.0, 0.0)]), text, &[], 400);
    assert!(all(&played.floats("/a"), 0.5) && all(&played.floats("/b"), 0.25));
    assert_eq!(played.said.len(), 1, "{:?}", played.told());
}

#[test]
fn a_control_on_another_scale_is_read_as_it_is_and_told_of_once() {
    let played = through(
        busy(vec![number(1.0, 0.25)]),
        "control busy 70 0..100",
        &[(300, |_| SchedulerCommand::Launch(TRACK, 0))],
        600,
    );
    assert!(all(&played.floats("/a"), 0.25));
    assert_eq!(
        played.told(),
        ["Clip 'clip': busy on Kit runs 0 to 1; this script expects 0 to 100"]
    );
}

#[test]
fn a_control_as_the_text_has_it_is_not_told_of() {
    let switch = FieldDef {
        control: Control::Toggle,
        ..number(1.0, 1.0)
    };
    for (fields, line) in [
        (vec![number(100.0, 100.0)], "control busy 70 0..100"),
        (vec![switch], "control busy off"),
    ] {
        let text = format!("{line}\nx in 1/4 /a {{surface.busy}}");
        let played = played_through(busy(fields), &text, &[], 300);
        assert!(played.args("/a").len() >= 2, "{line}");
        assert!(played.said.is_empty(), "{line}: {:?}", played.told());
    }
}

/// A lane steps Gain down and up within the clip's beat; an LFO moves it round where it stands.
#[test]
fn a_read_gives_what_a_lane_and_an_lfo_make_of_the_control() {
    let text = "x in 1/4 /a {surface.gain}\nx in 1/4 chance {surface.gain * 1000} /b 1";
    let mut lane = project(true, vec![]);
    // Down after the first hit of the beat and up before the last, each well before the next is asked for.
    let step = |tenths: u64| tenths * TICKS_PER_BEAT / 10;
    let points = [(0, 1.0), (1, 1.0), (1, 0.0), (6, 0.0), (6, 1.0), (9, 1.0)];
    let points = points.map(|(at, value)| Breakpoint::new(BeatTime(step(at)), value));
    lane.clip_mut(TRACK, 0)
        .unwrap()
        .lanes
        .push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: gain(),
            points: points.to_vec(),
        }));
    let played = played_through(lane, text, &[], 1000);
    let a = played.floats("/a");
    assert!(a.len() >= 7, "{a:?}");
    for (n, value) in a.iter().enumerate() {
        assert_eq!(*value, [1.0, 0.0, 0.0, 1.0][n % 4], "{a:?}");
    }
    let (up, b) = (a.iter().filter(|value| **value == 1.0), played.args("/b"));
    let up = up.count();
    assert!(b.len() == up || b.len() + 1 == up, "{} of {a:?}", b.len());
    assert!(played.said.is_empty());

    let mut moved = project(true, vec![]);
    moved
        .set_parameter_values(&level().parameter, vec![(level().field, 0.5)])
        .unwrap();
    let range = moved.modulation_range(&level()).unwrap();
    let mut lfo = Device::new(DeviceId(80), DeviceKind::Lfo(LfoDevice::default()));
    let row = ModulationRow {
        depth: 0.5,
        ..ModulationRow::new(1, level(), range)
    };
    *lfo.kind.modulation_mut().unwrap() = vec![row];
    moved.tracks[0].devices.push(lfo);
    let a = played_through(moved, text, &[], 1200).floats("/a");
    let spread = a.iter().fold((1f32, 0f32), |(low, high), value| {
        (low.min(*value), high.max(*value))
    });
    assert!(spread.1 - spread.0 > 0.2, "{a:?}");
}

/// The control goes, and comes back, as its clip plays. It gives its default meanwhile, and that is told of.
#[test]
fn a_control_removed_as_the_clip_plays_gives_its_default_until_it_is_back() {
    use crate::edit::{self, DefinitionEdit, ProjectEdit};
    let gone: Change = |p| {
        let definition = p.surface_view(KIT).unwrap().instance.definition;
        let keys = vec![EntryKey("busy".into())];
        let edit = DefinitionEdit::RemoveEntries { keys };
        edit::apply(p, ProjectEdit::EditDefinition { definition, edit }).unwrap();
        SchedulerCommand::UpdateProject(p.clone())
    };
    // As Add controls makes it, and then a hand at 0.25.
    let back: Change = |p| {
        let program = crate::script::read("control busy 0.75").unwrap();
        let controls = program.controls().to_vec();
        let track = TRACK;
        edit::apply(p, ProjectEdit::AddControls { track, controls }).unwrap();
        let made = ArgumentRef {
            device: DeviceRef::Chain(p.tracks[0].surfaces(&p.definitions).next().unwrap().id()),
            parameter: ParameterKey("busy".into()),
            field: FieldKey("f1".into()),
        };
        let made = made.on(TRACK);
        p.set_parameter_values(&made.parameter, vec![(made.field, 0.25)])
            .unwrap();
        SchedulerCommand::UpdateProject(p.clone())
    };
    let p = busy(vec![number(1.0, 0.25)]);
    let played = through(p, "control busy 0.75", &[(400, gone), (900, back)], 1400);
    let mut a = played.floats("/a");
    a.dedup();
    assert_eq!(a, [0.25, 0.75, 0.25]);
    assert_eq!(
        played.told(),
        ["Clip 'clip': no surface.busy on this track; this script plays on with 0.75"]
    );
}

/// A Surface's name is in the text, which its rename leaves as it was typed.
#[test]
fn a_surface_renamed_as_the_clip_plays_is_told_of_once() {
    let renamed: Change = |p| {
        p.tracks[0].device_mut(KIT).unwrap().name = "Drums".into();
        SchedulerCommand::UpdateProject(p.clone())
    };
    let text = "x in 1/4 /a {surface(\"Kit\").busy}\n  /b 1";
    let p = busy(vec![number(1.0, 0.25)]);
    let played = played_through(p, text, &[(400, renamed)], 900);
    let (a, b) = (played.floats("/a"), played.args("/b").len());
    assert!(all(&a, 0.25) && a.len() < b, "{} of {b}", a.len());
    assert_eq!(
        played.told(),
        ["Clip 'clip': its script finds no Surface 'Kit' on this track"]
    );
}
