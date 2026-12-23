//! Mixed path-variable values (format 23, decided 2026-12-10): a variable's values are one
//! ordered list of ranges and names, `0..3, all, g1`, expanded in the order written. An envelope
//! or a mapping steps through them by index; a hit pins by value, `Int(n)` for a number in any
//! range and `String(name)` for a name; resolution and dedup are as for any variable.
use qtable_engine::edit::{self, EditReport, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::time::Duration;

const CHASE: TrackId = TrackId(1);
const BOXES: TrackId = TrackId(2);
const VALUES: &str = "0..3, all, g1";

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    edit::apply(p, edit).unwrap()
}

fn edit_surface(device: DeviceId, edit: SurfaceEdit) -> ProjectEdit {
    ProjectEdit::EditSurface { device, edit }
}

/// A set with one Output on `port` and one track routed to it, whose slot 0 holds an unlooped
/// clip of `hits` hits of `/debug/id` a beat apart, none pinned, on a Surface whose path is
/// `/box/{var}`, `var` = `0..3, all, g1`. Returns the set and the Surface's device.
fn mixed_set(port: u16, hits: u64) -> (Project, DeviceId) {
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
        .push(Track::new_output(BOXES, "Boxes", "127.0.0.1", port));
    let mut track = Track::new(CHASE, "Chase", 1);
    track.route = Route::single(BOXES);
    p.tracks.push(track);
    let mut clip = Clip::new(
        ClipId(1),
        "Chase",
        BeatTime((hits * 960).max(960)),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.looping = false;
    clip.events = (0..hits)
        .map(|i| {
            p.hit(CHASE, BeatTime(i * 960), relative("/debug/id"), vec![])
                .unwrap()
        })
        .collect();
    let device = clip.events[0].definition.event().unwrap().device;
    p[CHASE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::AddVariable {
                name: "var".into(),
                values: VariableValues::parse(VALUES).unwrap(),
            },
        ),
    );
    apply(
        &mut p,
        edit_surface(device, SurfaceEdit::SetPath("/box/{var}".into())),
    );
    (p, device)
}

fn variable_argument(device: DeviceId) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: FieldKey("var".into()),
    }
}

/// A stepped envelope on `var` in the clip at slot 0: `value` from each beat in turn.
fn automate(p: &mut Project, device: DeviceId, values: &[f64]) {
    let clip = p[CHASE].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: variable_argument(device),
        region: None,
        points: values
            .iter()
            .enumerate()
            .map(|(i, &value)| Breakpoint {
                time: BeatTime(i as u64 * 960),
                value,
                curve: 0.0,
            })
            .collect(),
    }));
    p.validate().unwrap();
}

fn play(p: Project, receiver: &TestReceiver, count: usize) -> Vec<String> {
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: CHASE,
            slot: 0,
        })
        .unwrap();
    let messages = receiver
        .wait_for_messages(count, Duration::from_secs(5))
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(150))
            .is_err(),
        "more than {count} messages"
    );
    messages.into_iter().map(|(_, m)| m.addr).collect()
}

const SIX: [&str; 6] = [
    "/box/0/debug/id",
    "/box/1/debug/id",
    "/box/2/debug/id",
    "/box/3/debug/id",
    "/box/all/debug/id",
    "/box/g1/debug/id",
];

#[test]
fn an_envelope_steps_six_following_hits_through_all_six_values() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = mixed_set(receiver.addr().port(), 6);
    automate(&mut p, device, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    assert_eq!(play(p, &receiver, 6), SIX);
}

#[test]
fn hits_pinned_to_a_number_and_a_name_send_there() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, _) = mixed_set(receiver.addr().port(), 3);
    for (hit, value) in [(0, PathValue::Int(2)), (1, PathValue::String("g1".into()))] {
        apply(
            &mut p,
            ProjectEdit::SetHitsVariable {
                track: CHASE,
                slot: 0,
                events: vec![hit],
                variable: VariableKey("var".into()),
                value: Some(value),
            },
        );
    }
    // The third follows the Surface, at the first value.
    assert_eq!(
        play(p, &receiver, 3),
        ["/box/2/debug/id", "/box/g1/debug/id", "/box/0/debug/id"]
    );
}

#[test]
fn a_pin_of_the_wrong_kind_is_refused() {
    // `all` is a name, so `Int` can't pin it, and 7 is in no range.
    let (p, _) = mixed_set(9000, 1);
    for value in [PathValue::Int(7), PathValue::String("2".into())] {
        let mut copy = p.clone();
        let refused = edit::apply(
            &mut copy,
            ProjectEdit::SetHitsVariable {
                track: CHASE,
                slot: 0,
                events: vec![0],
                variable: VariableKey("var".into()),
                value: Some(value.clone()),
            },
        );
        assert!(refused.is_err(), "{value:?}");
    }
}

#[test]
fn a_mixed_set_loads_saves_and_round_trips() {
    let (mut p, device) = mixed_set(9000, 2);
    apply(
        &mut p,
        ProjectEdit::SetHitsVariable {
            track: CHASE,
            slot: 0,
            events: vec![1],
            variable: VariableKey("var".into()),
            value: Some(PathValue::String("all".into())),
        },
    );
    p.surface_view_mut(device).unwrap().instance_mut().variables[0].value =
        Some(PathValue::String("g1".into()));
    let dir = std::env::temp_dir().join(format!("qtable-mixed-values-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("mixed.ron");
    file::save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let loaded = file::load(&path).unwrap();
    file::save(&path, &loaded).unwrap();
    let again = std::fs::read_to_string(&path).unwrap();
    // A stored duplicate is refused on load, naming the value.
    std::fs::write(
        &path,
        text.replace("Name(\"g1\")", "Name(\"2\")")
            .replace("value: String(\"g1\")", "value: String(\"all\")"),
    )
    .unwrap();
    let duplicate = file::load(&path).map(|_| ()).unwrap_err().to_string();
    std::fs::remove_dir_all(&dir).unwrap();
    let flat = text.replace(['\n', ' '], "");
    for written in [
        "version:30,",
        "path:\"/box/{var}\"",
        "values:[Range(0,3),Name(\"all\"),Name(\"g1\"),]",
        "value:String(\"g1\")",
        "variables:{(\"var\"):String(\"all\")",
    ] {
        assert!(flat.contains(written), "{written} not in {text}");
    }
    assert_eq!(loaded, p);
    assert_eq!(again, text);
    assert!(duplicate.contains("2 appears twice"), "{duplicate}");
}

#[test]
fn new_values_that_repeat_a_value_are_refused_by_name() {
    let (p, device) = mixed_set(9000, 1);
    let mut copy = p.clone();
    let error = edit::apply(
        &mut copy,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("var".into()),
                values: VariableValues::from_parts(vec![
                    ValuePart::Range(0, 3),
                    ValuePart::Name("all".into()),
                    ValuePart::Name("all".into()),
                ]),
            },
        ),
    )
    .unwrap_err()
    .0;
    assert!(error.contains("all appears twice"), "{error}");
    assert_eq!(copy, p, "a refused edit changed the set");
}

#[test]
fn a_lane_keeps_each_value_when_a_name_joins_a_range() {
    // `2..5` becoming `all, 2..5`: each point keeps its value, whose number becomes its index
    // in the new order.
    let (mut p, device) = mixed_set(9000, 4);
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("var".into()),
                values: VariableValues::range(2, 5),
            },
        ),
    );
    automate(&mut p, device, &[2.0, 5.0]);
    let report = apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("var".into()),
                values: VariableValues::parse("all, 2..5").unwrap(),
            },
        ),
    );
    let points: Vec<f64> = p[CHASE].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .flat_map(|e| e.points.iter().map(|p| p.value))
        .collect();
    assert_eq!(points, [1.0, 4.0], "2 and 5 sit at indexes 1 and 4");
    assert_eq!(report.converted_points, 2);
}
