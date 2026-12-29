//! One lane for a control that takes several arguments (decided 2026-12-28): a clip's lanes join
//! when a control gets it and come apart when it goes, on every Surface sharing the definition, in
//! one undo step; and they do the same where a clip crosses to another track.
use qtable_engine::edit::{
    self, CaptureDestination, DefinitionEdit, EditReport, LaneContent, LaneEdit, LaneKey,
    PointReplacement, ProjectEdit, SurfaceEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::region::Region;
use qtable_engine::model::*;

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const OUT: TrackId = TrackId(9);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const B: DeviceId = DeviceId(2);
const BEAT: u64 = 960;

fn entry() -> EntryKey {
    EntryKey("place".into())
}

fn field(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn xy(lane: JointLane) -> Option<JointControl> {
    Some(JointControl {
        lane,
        ..JointControl::new(JointKind::Xy, 2)
    })
}

fn argument(device: DeviceId, key: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey("place".into()),
        field: field(key),
    }
}

fn line(points: &[(u64, f64, f32)]) -> Vec<Breakpoint> {
    points
        .iter()
        .map(|&(time, value, curve)| Breakpoint::new(BeatTime(time), value).curved(curve))
        .collect()
}

fn lane(target: ArgumentRef, points: Vec<Breakpoint>, region: Option<Region>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target,
        points,
        region,
    })
}

/// Tracks 1 and 2 with a Surface each on one definition, whose `place` takes X (0 to 10), Y (-1 to
/// 1) and Size. Track 1's four-beat clip has `lanes`; the Surfaces hold X 4 and Y 0.25.
fn set(joint: Option<JointControl>, lanes: Vec<Lane>) -> Project {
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
    p.outputs
        .push(Track::new_output(OUT, "Room", "127.0.0.1", 9000));
    let mut fields =
        [("x", [0.0, 10.0]), ("y", [-1.0, 1.0]), ("size", [0.0, 1.0])].map(|(key, range)| {
            FieldDef {
                range: Some(range),
                ..FieldDef::new(field(key), FieldType::Float, true)
            }
        });
    fields[0].joint = joint;
    p.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: entry(),
            name: "place".into(),
            path: OscAddress::Relative("/place".into()),
            description: String::new(),
            fields: fields.into(),
            send_mode: SendMode::Continuous,
            source: None,
        }],
        ..DefinitionData::new(SHARED, "Room")
    });
    for (track, device) in [(ONE, A), (TWO, B)] {
        let mut instance = SurfaceDevice::new(SHARED);
        instance.values.seed_all(p.definitions.get(SHARED).unwrap());
        for (key, value) in [("x", 4.0), ("y", 0.25)] {
            instance.values.set_number(&entry(), &field(key), value);
        }
        let mut owner = Track::new(track, format!("T{}", track.0), 1);
        owner.route = Route::single(OUT);
        owner
            .devices
            .push(Device::new_surface(device, "Room", instance));
        p.tracks.push(owner);
    }
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(4 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = lanes;
    p[ONE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    p
}

/// Bent X and Y lanes whose points differ in time and curve.
fn two_lanes() -> Vec<Lane> {
    vec![
        lane(
            argument(A, "x"),
            line(&[(0, 0.0, 0.4), (1920, 10.0, 0.0), (1920, 5.0, 0.0)]),
            None,
        ),
        lane(
            argument(A, "y"),
            line(&[(0, -1.0, 0.0), (960, 0.5, -0.3), (2880, 0.0, 0.0)]),
            None,
        ),
    ]
}

/// A path of whole places on one lane, one of them smooth.
fn path() -> Vec<Lane> {
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]);
    vec![lane(
        argument(A, "x"),
        vec![
            place(0, 0.0, -1.0),
            place(960, 5.0, 1.0).smooth(),
            place(2880, 10.0, 0.0),
        ],
        None,
    )]
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn joint(joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: entry(),
        field: field("x"),
        joint,
    })
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

fn lanes(p: &Project, track: TrackId) -> Vec<&AutomationEnvelope> {
    let clip = p.clip(track, 0).unwrap();
    clip.lanes.iter().filter_map(Lane::envelope).collect()
}

fn targets(p: &Project, track: TrackId) -> Vec<&str> {
    let lanes = lanes(p, track);
    lanes.iter().map(|e| e.target.field.0.as_str()).collect()
}

/// X and Y at `ticks` in track `track`'s clip, however its lanes hold them.
fn heard(p: &Project, track: TrackId, ticks: f64) -> [f64; 2] {
    let owner = p.track(track).unwrap();
    let mut heard = [f64::NAN; 2];
    for envelope in lanes(p, track) {
        let lane = owner
            .lane_numbers(&p.definitions, &envelope.target)
            .unwrap();
        let values = LaneReader::new(lane.numbers, &envelope.points)
            .read(&envelope.points, ticks)
            .unwrap();
        for (argument, value) in lane.arguments.iter().zip(values) {
            match argument.field.0.as_str() {
                "x" => heard[0] = value,
                "y" => heard[1] = value,
                _ => {}
            }
        }
    }
    heard
}

/// Whether both numbers stay within `share` of their ranges of what they were.
fn assert_near(now: &Project, on: TrackId, was: &Project, share: f64) {
    for ticks in (0..4 * BEAT).step_by(5) {
        let (a, b) = (heard(now, on, ticks as f64), heard(was, ONE, ticks as f64));
        assert!(
            (a[0] - b[0]).abs() <= share * 10.0 + 1e-9 && (a[1] - b[1]).abs() <= share * 2.0 + 1e-9,
            "at {ticks}: {a:?}, was {b:?}"
        );
    }
}

/// The one lane of a control stays whole when an argument becomes a whole number.
#[test]
fn a_change_between_float_and_int_rounds_that_argument_and_leaves_the_lane() {
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]);
    let points = vec![place(0, 0.0, -0.8), place(960, 4.6, 0.3).smooth()];
    let one = vec![lane(argument(A, "x"), points, None)];
    let mut p = set(xy(JointLane::One), one);
    let mut numbers = |key: &str, value_type| -> Vec<Vec<f64>> {
        let edit = define(DefinitionEdit::SetFieldType {
            entry: entry(),
            field: field(key),
            value_type,
        });
        edit::apply(&mut p, edit).unwrap();
        let lanes = &p[ONE].slots[0].clip.as_ref().unwrap().lanes;
        assert_eq!(lanes.len(), 1);
        let points = &lanes[0].envelope().unwrap().points;
        assert!(points[1].way != points[0].way, "still smooth");
        points.iter().map(|p| p.numbers().collect()).collect()
    };
    let x = numbers("x", FieldType::Int);
    assert_eq!(x, [[0.0, -0.8], [5.0, 0.3]]);
    let both = numbers("y", FieldType::Int);
    assert_eq!(both, [[0.0, -1.0], [5.0, 0.0]]);
    assert_eq!(numbers("x", FieldType::Float), both);
}

#[test]
fn a_control_that_gets_one_lane_joins_the_clips_lanes_and_one_undo_brings_them_back() {
    for before in [None, xy(JointLane::Each)] {
        let was = set(before, two_lanes());
        let mut engine = Engine::new(was.clone()).unwrap();
        let mut p = was.clone();
        let report = apply(&mut p, joint(xy(JointLane::One)));
        assert_eq!(targets(&p, ONE), ["x"]);
        // Every point of the joined lane counts, those the join added among them.
        assert_eq!(report.converted_points, lanes(&p, ONE)[0].points.len());
        assert!(report.converted_points > 5, "{report:?}");
        assert_eq!((report.joined_loops, report.joined_held), (0, 0));
        assert_near(&p, ONE, &was, 0.031);
        engine
            .execute(Command::Edit(joint(xy(JointLane::One))))
            .unwrap();
        assert_eq!(engine.project(), &p);
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), &was);
    }
}

#[test]
fn a_control_that_ends_or_takes_a_lane_each_gives_every_argument_its_own() {
    for after in [None, xy(JointLane::Each)] {
        let was = set(xy(JointLane::One), path());
        let mut p = was.clone();
        let report = apply(&mut p, joint(after));
        assert_eq!(targets(&p, ONE), ["x", "y"]);
        assert_eq!(report.converted_points, lanes(&p, ONE)[0].points.len());
        assert_near(&p, ONE, &was, 0.0125);
        let mut engine = Engine::new(was.clone()).unwrap();
        engine
            .execute(Command::Edit(joint(xy(JointLane::Each))))
            .unwrap();
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), &was);
    }
}

fn own_loop(end: u64) -> Option<Region> {
    Some(Region {
        start: BeatTime(0),
        end: BeatTime(end),
        loop_start: BeatTime(0),
        loop_end: BeatTime(end),
        looping: true,
    })
}

#[test]
fn a_lane_with_another_loop_joins_as_one_pass_plays_it_and_undo_gives_its_loop_back() {
    // Y goes round every beat under X's four.
    let saw = line(&[(0, -1.0, 0.0), (BEAT, 1.0, 0.0)]);
    let ramp = line(&[(0, 0.0, 0.0), (4 * BEAT, 10.0, 0.0)]);
    let was = set(
        None,
        vec![
            lane(argument(A, "x"), ramp.clone(), None),
            lane(argument(A, "y"), saw.clone(), own_loop(BEAT)),
        ],
    );
    let mut p = was.clone();
    let report = apply(&mut p, joint(xy(JointLane::One)));
    assert_eq!((report.joined_loops, report.joined_held), (1, 0));
    assert_eq!(
        lanes(&p, ONE)[0].region,
        None,
        "X's own, which follows the clip"
    );
    for (ticks, y) in [(0, -1.0), (480, 0.0), (BEAT, -1.0), (3 * BEAT + 480, 0.0)] {
        assert_eq!(heard(&p, ONE, ticks as f64)[1], y, "{ticks}");
    }
    let mut engine = Engine::new(was.clone()).unwrap();
    engine
        .execute(Command::Edit(joint(xy(JointLane::One))))
        .unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &was, "both lanes, own loop included");
    // The same loop on both is no difference, and it stays.
    let mut p = set(
        None,
        vec![
            lane(argument(A, "x"), ramp, own_loop(BEAT)),
            lane(argument(A, "y"), saw, own_loop(BEAT)),
        ],
    );
    let report = apply(&mut p, joint(xy(JointLane::One)));
    assert_eq!(report.joined_loops, 0);
    assert_eq!(lanes(&p, ONE)[0].region, own_loop(BEAT));
}

#[test]
fn an_argument_with_no_lane_joins_at_its_surfaces_value() {
    let points = line(&[(240, 0.0, 0.0), (BEAT, 1.0, 0.0)]);
    for (key, region, held) in [("x", None, (1, 0.25)), ("y", own_loop(BEAT), (0, 4.0))] {
        for empty in [false, true] {
            let other = if key == "x" { "y" } else { "x" };
            let mut two = vec![lane(argument(A, key), points.clone(), region)];
            if empty {
                two.insert(0, lane(argument(A, other), vec![], None));
            }
            let mut p = set(None, two);
            let report = apply(&mut p, joint(xy(JointLane::One)));
            assert_eq!((report.joined_loops, report.joined_held), (0, 1));
            let lane = lanes(&p, ONE)[0];
            assert_eq!(targets(&p, ONE), ["x"]);
            assert_eq!(lane.region, region, "the loop of the lane that was there");
            assert_eq!(lane.points.len(), 2, "no point added");
            assert!(lane.points.iter().all(|p| p.number(held.0) == held.1));
        }
    }
}

#[test]
fn an_edit_that_ends_the_control_splits_first_and_keeps_what_is_left() {
    let was = set(xy(JointLane::One), path());
    let mut p = was.clone();
    let remove = define(DefinitionEdit::RemoveField {
        entry: entry(),
        field: field("x"),
    });
    let report = apply(&mut p, remove);
    assert_eq!(targets(&p, ONE), ["y"]);
    assert_eq!(report.removed_lanes, 1);
    assert!((heard(&p, ONE, 960.0)[1] - 1.0).abs() < 1e-9);
    // With the Surface goes the one lane it had, counted as one.
    let mut p = was.clone();
    let report = apply(&mut p, ProjectEdit::RemoveDevices { devices: vec![A] });
    assert_eq!((report.removed_lanes, report.converted_points), (1, 0));
    assert_eq!(targets(&p, ONE), [""; 0]);
}

#[test]
fn a_range_edit_fits_that_number_and_leaves_the_path_one_lane() {
    let mut p = set(xy(JointLane::One), path());
    let report = apply(
        &mut p,
        define(DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: field("y"),
            range: Some([0.0, 1.0]),
        }),
    );
    let points = &lanes(&p, ONE)[0].points;
    assert_eq!(report.converted_points, 1, "whole points, not numbers");
    let numbers: Vec<_> = points.iter().map(|p| (p.value, p.rest[0])).collect();
    assert_eq!(numbers, [(0.0, 0.0), (5.0, 1.0), (10.0, 0.0)]);
    assert_eq!(points[1].way, Way::Smooth);
}

/// `p` with track 2's Surface on a definition of its own, changed by `edit`.
fn apart(p: &mut Project, edit: Option<DefinitionEdit>) {
    apply(
        p,
        ProjectEdit::EditSurface {
            device: B,
            edit: SurfaceEdit::MakeUnique,
        },
    );
    let definition = p.surface_view(B).unwrap().instance.definition;
    if let Some(edit) = edit {
        apply(p, ProjectEdit::EditDefinition { definition, edit });
    }
}

fn across(p: &mut Project) -> EditReport {
    apply(
        p,
        ProjectEdit::MoveClipsAcross {
            moves: vec![((ONE, 0), (TWO, 0))],
            copy: true,
        },
    )
}

fn set_joint(joint: Option<JointControl>) -> DefinitionEdit {
    DefinitionEdit::SetFieldJoint {
        entry: entry(),
        field: field("x"),
        joint,
    }
}

#[test]
fn a_clip_taken_to_a_track_with_the_same_control_keeps_its_path_as_it_is() {
    for own_definition in [false, true] {
        let mut p = set(xy(JointLane::One), path());
        if own_definition {
            apart(&mut p, None);
        }
        let report = across(&mut p);
        assert_eq!(lanes(&p, TWO)[0].points, lanes(&p, ONE)[0].points);
        assert_eq!(report.converted_points, 0);
    }
}

#[test]
fn a_clip_taken_to_a_track_without_the_control_or_with_it_fits_its_lanes_to_that() {
    for (from, to, lanes_there) in [
        (JointLane::One, None, &["x", "y"][..]),
        (JointLane::One, xy(JointLane::Each), &["x", "y"]),
        (JointLane::Each, xy(JointLane::One), &["x"]),
    ] {
        let content = match from {
            JointLane::One => path(),
            JointLane::Each => two_lanes(),
        };
        let mut p = set(xy(from), content);
        apart(&mut p, Some(set_joint(to)));
        let report = across(&mut p);
        assert_eq!(targets(&p, TWO), lanes_there);
        assert_eq!(report.converted_points, lanes(&p, TWO)[0].points.len());
        let was = p.clone();
        assert_near(&p, TWO, &was, 0.031);
    }
}

#[test]
fn a_clip_taken_to_a_track_without_the_parameter_brings_it_with_its_control() {
    let mut p = set(xy(JointLane::One), path());
    let gone = DefinitionEdit::RemoveEntries {
        keys: vec![entry()],
    };
    apart(&mut p, Some(gone));
    let report = across(&mut p);
    assert_eq!(targets(&p, TWO), ["x"]);
    assert_eq!(lanes(&p, TWO)[0].points, lanes(&p, ONE)[0].points);
    assert_eq!((report.adopted_lanes, report.converted_points), (1, 0));
}

fn write(target: ArgumentRef, content: LaneContent) -> ProjectEdit {
    ProjectEdit::EditLane {
        track: ONE,
        slot: 0,
        edit: LaneEdit::ReplaceRange {
            range: BeatTime(0)..BeatTime(BEAT),
            lanes: vec![(LaneKey::Envelope(target), content)],
            point_policy: PointReplacement::Exact,
            carried: vec![],
        },
    }
}

#[test]
fn points_go_only_on_a_lane_that_holds_what_they_do() {
    let mut p = set(xy(JointLane::One), path());
    let place = vec![Breakpoint::new(BeatTime(10), 3.0).with_rest([0.5])];
    let whole = LaneContent::WholePoints(JointKind::Xy, place.clone());
    let refused = |p: &Project, target, content| {
        let mut tried = p.clone();
        let why = edit::apply(&mut tried, write(target, content))
            .unwrap_err()
            .0;
        assert_eq!(tried, *p);
        why
    };
    assert_eq!(
        refused(&p, argument(A, "size"), whole.clone()),
        "A Place point can't be pasted on a slider's lane"
    );
    assert_eq!(
        refused(
            &p,
            argument(A, "x"),
            LaneContent::Points(line(&[(10, 3.0, 0.0)]))
        ),
        "A point of one number can't be pasted on a Place lane"
    );
    apply(&mut p, write(argument(A, "x"), whole));
    assert_eq!(lanes(&p, ONE)[0].points[0], place[0]);
}

#[test]
fn a_capture_of_one_argument_captures_the_whole_control() {
    let mut p = set(xy(JointLane::One), path());
    p[ONE].slots[0].clip = None;
    // Every argument is named, so that each is captured at its value in force.
    let named = vec![argument(A, "y"), argument(A, "size"), argument(A, "x")];
    assert_eq!(
        edit::whole_controls(&p, ONE, named),
        ["x", "y", "size"].map(|key| argument(A, key))
    );
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::CaptureToClip {
            track: ONE,
            arguments: vec![argument(A, "y"), argument(A, "size")],
            destination: CaptureDestination::NewClip { from: Some(0) },
        })
        .unwrap();
    let p = engine.project();
    assert_eq!(targets(p, ONE), ["x", "size"]);
    let points = &lanes(p, ONE)[0].points;
    assert_eq!(
        points[..],
        [Breakpoint::new(BeatTime(0), 4.0).with_rest([0.25])]
    );
}

/// A setter for any argument the lane drives lets go of it, so the report names it.
#[test]
fn a_typed_setter_for_any_of_the_arguments_reports_the_lane_it_overrides() {
    let path = vec![Breakpoint::new(BeatTime(0), 1.0).with_rest([0.5])];
    let mut p = set(xy(JointLane::One), vec![lane(argument(A, "x"), path, None)]);
    let mut reported = |text: &str| {
        let edit = ProjectEdit::EditLane {
            track: ONE,
            slot: 0,
            edit: LaneEdit::AddMessage(text.into()),
        };
        edit::apply(&mut p, edit).unwrap().overridden_envelopes
    };
    assert_eq!(reported("surface.place.y = 1"), ["surface.place.y"]);
    assert_eq!(reported("surface.place.x = 1"), ["surface.place.x"]);
    assert!(reported("surface.place.size = 1").is_empty());
}

/// Both Surfaces share the definition: three clips on two tracks join and come apart together, and
/// a Surface with a definition of its own then changes alone.
#[test]
fn every_clip_on_every_track_that_shares_the_control_joins_and_comes_apart() {
    let mut was = set(None, two_lanes());
    let first = was.clip(ONE, 0).unwrap().clone();
    was.scenes.push(Scene {
        id: SceneId(2),
        ..was.scenes[0].clone()
    });
    for track in [ONE, TWO] {
        let slot = was[track].slots[0].clone();
        was[track].slots.push(slot);
    }
    // The second has a lane for Y alone, and the third, on the other track, both.
    let y = line(&[(0, 1.0, 0.7), (BEAT, -1.0, 0.0)]);
    was[ONE].slots[1].clip = Some(Clip {
        id: ClipId(2),
        lanes: vec![lane(argument(A, "y"), y.clone(), None)],
        ..first.clone()
    });
    let x = line(&[(0, 9.0, -0.5), (2 * BEAT, 1.0, 0.0)]);
    was[TWO].slots[1].clip = Some(Clip {
        id: ClipId(3),
        lanes: vec![
            lane(argument(B, "x"), x, None),
            lane(argument(B, "y"), y, None),
        ],
        ..first
    });
    was.validate().unwrap();
    let on = |p: &Project| {
        [(ONE, 0), (ONE, 1), (TWO, 1)].map(|(track, slot)| {
            let lanes = &p.clip(track, slot).unwrap().lanes;
            let envelopes = lanes.iter().filter_map(Lane::envelope);
            envelopes
                .map(|e| (e.target.field.0.clone(), e.points.len()))
                .collect::<Vec<_>>()
        })
    };
    let mut p = was.clone();
    let report = apply(&mut p, joint(xy(JointLane::One)));
    let joined = on(&p);
    for lanes in &joined {
        assert_eq!(lanes.len(), 1, "{joined:?}");
        assert_eq!(lanes[0].0, "x");
    }
    let points = |clips: &[Vec<(String, usize)>]| clips.iter().map(|c| c[0].1).sum::<usize>();
    assert_eq!(report.converted_points, points(&joined));
    assert_eq!(report.joined_held, 1, "X of the second clip");
    let Lane::Envelope(second) = &p.clip(ONE, 1).unwrap().lanes[0] else {
        panic!("an envelope")
    };
    assert!(second.points.iter().all(|p| p.value == 4.0), "{second:?}");

    let mut split = p.clone();
    let report = apply(&mut split, joint(None));
    let apart_now = on(&split);
    for (lanes, joined) in apart_now.iter().zip(&joined) {
        let each = ["x", "y"].map(|key| (key.to_owned(), joined[0].1));
        assert_eq!(lanes[..], each, "every point in both");
    }
    assert_eq!(report.converted_points, points(&joined));

    apart(&mut p, Some(set_joint(None)));
    let now = on(&p);
    assert_eq!(now[..2], joined[..2], "track 1 keeps its paths");
    assert_eq!(now[2], apart_now[2]);
}

/// What one edit costs that joins the bent lanes of 40 clips, 64 points a lane. Printed, not
/// asserted: run it in a release build, and say what else the machine was doing.
#[test]
#[ignore]
fn lane_join_cost_probe() {
    let points = |from: u64, low: f64, high: f64, curve: f32| {
        (0..64)
            .map(|i| {
                let value = if i % 2 == 0 { low } else { high };
                Breakpoint::new(BeatTime(from + i * 60), value).curved(curve)
            })
            .collect::<Vec<_>>()
    };
    let mut was = set(
        None,
        vec![
            lane(argument(A, "x"), points(0, 0.0, 10.0, 0.6), None),
            lane(argument(A, "y"), points(30, -1.0, 1.0, -0.6), None),
        ],
    );
    for id in 2..=40 {
        was.scenes.push(Scene {
            id: SceneId(id),
            ..was.scenes[0].clone()
        });
        let mut slot = was[ONE].slots[0].clone();
        slot.clip.as_mut().unwrap().id = ClipId(id);
        was[ONE].slots.push(slot);
        let empty = was[TWO].slots[0].clone();
        was[TWO].slots.push(empty);
    }
    was.validate().unwrap();
    let one = Project {
        scenes: was.scenes[..1].to_vec(),
        ..set(None, was[ONE].slots[0].clip.clone().unwrap().lanes)
    };
    for (clips, was) in [(1, one), (40, was)] {
        let mut times: Vec<f64> = Vec::new();
        let mut joined = 0;
        for _ in 0..5 {
            let mut p = was.clone();
            let began = std::time::Instant::now();
            let report = edit::apply(&mut p, joint(xy(JointLane::One))).unwrap();
            times.push(began.elapsed().as_secs_f64() * 1e3);
            joined = report.converted_points;
        }
        times.sort_by(f64::total_cmp);
        println!(
            "lane_join_cost {clips} clips of 64 and 64 points: {joined} joined, {:.2} ms (best {:.2}, worst {:.2})",
            times[2], times[0], times[4]
        );
    }
}

/// Write `line` on row `number` of the one lane over `range`.
fn write_row(number: usize, range: std::ops::Range<u64>, line: Vec<Breakpoint>) -> ProjectEdit {
    ProjectEdit::EditLane {
        track: ONE,
        slot: 0,
        edit: LaneEdit::ReplaceRange {
            range: BeatTime(range.start)..BeatTime(range.end),
            lanes: vec![(
                LaneKey::Envelope(argument(A, "x")),
                LaneContent::Row {
                    number,
                    points: line,
                },
            )],
            point_policy: PointReplacement::KeepEdges,
            carried: vec![],
        },
    }
}

#[test]
fn a_write_to_one_row_leaves_the_other_as_it_was() {
    let place = |time, x, y, curve| {
        Breakpoint::new(BeatTime(time), x)
            .with_rest([y])
            .curved(curve)
    };
    let corners = vec![place(0, 0.0, -1.0, 0.6), place(3840, 10.0, 1.0, 0.0)];
    for number in [0, 1] {
        let was = set(
            xy(JointLane::One),
            vec![lane(argument(A, "x"), corners.clone(), None)],
        );
        let mut p = was.clone();
        let steps = line(&[
            (960, 0.5, 0.0),
            (1920, 0.5, 0.0),
            (1920, 1.0, 0.0),
            (2400, 1.0, 0.0),
        ]);
        let report = apply(&mut p, write_row(number, 960..2401, steps));
        assert_eq!(report.cornered_points, 0);
        let other = 1 - number;
        let range = [10.0, 2.0][other];
        for ticks in (0..3840).step_by(5) {
            let (now, before) = (heard(&p, ONE, ticks as f64), heard(&was, ONE, ticks as f64));
            assert!(
                (now[other] - before[other]).abs() <= 0.031 * range,
                "row {other} at {ticks}: {now:?}, was {before:?}"
            );
            if (960..2400).contains(&ticks) {
                let drawn = if ticks < 1920 { 0.5 } else { 1.0 };
                assert_eq!(now[number], drawn, "at {ticks}");
            }
        }
        assert!(lanes(&p, ONE)[0].points.iter().all(|p| p.rest.len() == 1));
    }
}

#[test]
fn a_row_written_over_smooth_points_makes_them_corners_and_says_how_many() {
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]).smooth();
    let round = vec![
        place(0, 0.0, 0.0),
        place(960, 5.0, 1.0),
        place(1920, 10.0, 0.0),
        place(2880, 5.0, -1.0),
        place(3840, 0.0, 0.0),
    ];
    let was = set(
        xy(JointLane::One),
        vec![lane(argument(A, "x"), round, None)],
    );
    let mut p = was.clone();
    let edit = write_row(0, 480..2401, line(&[(480, 2.0, 0.0), (2400, 2.0, 0.0)]));
    let report = apply(&mut p, edit.clone());
    // The two in the range, and the one on either side of it.
    assert_eq!(report.cornered_points, 4);
    let points = &lanes(&p, ONE)[0].points;
    let smooth = |p: &&Breakpoint| p.way == Way::Smooth;
    assert_eq!(points.iter().filter(smooth).count(), 1, "one further out");
    for ticks in (0..2880).step_by(5) {
        let (now, before) = (heard(&p, ONE, ticks as f64), heard(&was, ONE, ticks as f64));
        assert!(now[0] == 2.0 || !(480..2400).contains(&ticks), "at {ticks}");
        assert!(
            (now[1] - before[1]).abs() <= 0.0201,
            "at {ticks}: {now:?} {before:?}"
        );
    }
    let mut engine = Engine::new(was.clone()).unwrap();
    engine.execute(Command::Edit(edit)).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &was, "one step");
}

#[test]
fn a_row_of_an_empty_lane_fills_in_the_values_the_control_holds() {
    for (number, there) in [(0, vec![]), (1, vec![lane(argument(A, "x"), vec![], None)])] {
        let mut p = set(xy(JointLane::One), there);
        apply(
            &mut p,
            write_row(number, 240..961, line(&[(240, 0.5, 0.0), (960, 1.0, 0.0)])),
        );
        let points = &lanes(&p, ONE)[0].points;
        assert_eq!(points.len(), 2);
        let held = [4.0, 0.25][1 - number];
        assert!(
            points.iter().all(|p| p.number(1 - number) == held),
            "{points:?}"
        );
        assert_eq!(points[1].number(number), 1.0);
    }
}

#[test]
fn a_row_write_refuses_what_the_row_cannot_hold() {
    let was = set(xy(JointLane::One), path());
    let whole = Breakpoint::new(BeatTime(10), 0.5).with_rest([0.5]);
    for (number, points) in [
        (2, line(&[(10, 0.5, 0.0)])),
        (1, line(&[(10, 5.0, 0.0)])),
        (0, vec![whole]),
        (0, vec![Breakpoint::new(BeatTime(10), 0.5).smooth()]),
    ] {
        let mut p = was.clone();
        assert!(edit::apply(&mut p, write_row(number, 0..100, points)).is_err());
        assert_eq!(p, was);
    }
}

#[test]
fn every_argument_of_one_lane_counts_as_used() {
    let p = set(xy(JointLane::One), path());
    for (key, uses) in [("x", (1, 3)), ("y", (1, 3)), ("size", (0, 0))] {
        assert_eq!(
            p[ONE].field_uses(&p.definitions, &argument(A, key)),
            uses,
            "{key}"
        );
    }
}

#[test]
fn a_row_written_up_to_a_point_leaves_the_way_on_from_there() {
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]);
    // The way on bends by its own curve, or through smooth points.
    let curved = vec![
        place(0, 0.0, -1.0),
        place(1920, 5.0, 1.0).curved(0.6),
        place(2880, 9.0, 0.0),
        place(3840, 1.0, 1.0),
    ];
    let smooth = curved
        .iter()
        .map(|p| p.clone().curved(0.0).smooth())
        .collect();
    for points in [curved, smooth] {
        let was = set(
            xy(JointLane::One),
            vec![lane(argument(A, "x"), points.clone(), None)],
        );
        // As Draw Mode's steps do: a flat step up to the point, and the line's own place put back there.
        let mut steps = line(&[(960, 8.0, 0.0), (1920, 8.0, 0.0), (1920, 5.0, 0.0)]);
        steps[2].curve = points[1].curve;
        let mut p = was.clone();
        let report = apply(&mut p, write_row(0, 960..1921, steps));
        let now = &lanes(&p, ONE)[0].points;
        assert_eq!(now[now.len() - 3..], points[1..], "{now:?}");
        assert!(heard(&p, ONE, 1919.0)[0] == 8.0);
        assert!((heard(&p, ONE, 1919.0)[1] - heard(&was, ONE, 1919.0)[1]).abs() < 0.07);
        assert!(report.cornered_points <= 1);
        // A line that ends on the point gives it that number, and the way on is still its own.
        let mut p = was.clone();
        apply(
            &mut p,
            write_row(0, 960..1921, line(&[(960, 8.0, 0.0), (1920, 7.0, 0.0)])),
        );
        let now = &lanes(&p, ONE)[0].points;
        let there = &now[now.len() - 3];
        assert_eq!(
            (there.time, there.value, there.curve),
            (BeatTime(1920), 7.0, points[1].curve)
        );
        assert_eq!(now[now.len() - 2..], points[2..]);
    }
}
