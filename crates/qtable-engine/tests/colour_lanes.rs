//! The one lane of a colour through edits (decided 2026-12-28): its points hold the colour, whatever its
//! arguments are and however it is sent.
use qtable_engine::edit::{
    self, DefinitionEdit, EditReport, EnvelopeEdit, LaneContent, LaneEdit, LaneKey,
    PointReplacement, ProjectEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

const ONE: TrackId = TrackId(1);
const OUT: TrackId = TrackId(9);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const BEAT: u64 = 960;
const KEYS: [&str; 4] = ["r", "g", "b", "a"];

fn field(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn argument(key: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(A),
        parameter: ParameterKey("glow".into()),
        field: field(key),
    }
}

fn joint(size: ColourSize, model: ColourModel, count: usize) -> JointControl {
    JointControl::new(
        JointKind::Colour(ColourControl {
            model,
            ..ColourControl::new(size)
        }),
        count,
    )
}

fn swatch(count: usize) -> JointControl {
    joint(ColourSize::Swatch, ColourModel::Rgb, count)
}

fn lane(key: &str, points: Vec<Breakpoint>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target: argument(key),
        points,
        region: None,
    })
}

/// A track whose Surface has a `glow` of four Floats, 0 to 1, with `joint` on the first; its four-beat
/// clip has `lanes`. The Surface holds 0.2 in each.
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
    let mut fields = KEYS.map(|key| FieldDef::new(field(key), FieldType::Float, true));
    fields[0].joint = joint;
    let glow = EntryKey("glow".into());
    p.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: glow.clone(),
            name: "glow".into(),
            path: OscAddress::Relative("/glow".into()),
            description: String::new(),
            fields: fields.into(),
            send_mode: SendMode::Continuous,
            source: None,
        }],
        ..DefinitionData::new(SHARED, "Room")
    });
    let mut instance = SurfaceDevice::new(SHARED);
    instance.values.seed_all(p.definitions.get(SHARED).unwrap());
    for key in KEYS {
        instance.values.set_number(&glow, &field(key), 0.2);
    }
    let mut owner = Track::new(ONE, "One", 1);
    owner.route = Route::single(OUT);
    owner.devices.push(Device::new_surface(A, "Room", instance));
    p.tracks.push(owner);
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(4 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = lanes;
    p[ONE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    p
}

fn colour(time: u64, numbers: [f64; 4], way: Way) -> Breakpoint {
    Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), numbers[0]).with_rest(&numbers[1..])
    }
}

/// A black that remembers a hue, then a clear orange, then blue, by three fades.
fn colours() -> Vec<Breakpoint> {
    vec![
        colour(0, [200.0, 0.7, 0.0, 1.0], Way::Plain).curved(0.4),
        colour(960, [32.0, 1.0, 1.0, 0.25], Way::Rgb),
        colour(1920, [240.0, 1.0, 0.5, 1.0], Way::WheelLong),
        colour(3840, [240.0, 1.0, 0.5, 1.0], Way::Plain),
    ]
}

/// The same without alpha.
fn opaque() -> Vec<Breakpoint> {
    let mut points = colours();
    points.iter_mut().for_each(|p| *p.number_mut(3) = 1.0);
    points
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn give(joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: EntryKey("glow".into()),
        field: field("r"),
        joint,
    })
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

fn lanes(p: &Project) -> Vec<(&str, &[Breakpoint])> {
    let clip = p.clip(ONE, 0).unwrap();
    let lanes = clip.lanes.iter().filter_map(Lane::envelope);
    lanes
        .map(|e| (e.target.field.0.as_str(), &e.points[..]))
        .collect()
}

/// What `p`'s one lane has at `ticks`: the colour's numbers, and what its arguments send.
fn at(p: &Project, ticks: f64) -> ([f64; 4], [f64; 4]) {
    let lane = p[ONE].lane_numbers(&p.definitions, &argument("r")).unwrap();
    let points = lanes(p)[0].1;
    let reader = lane.reader(points);
    (
        reader.read(points, ticks).unwrap(),
        reader.sent(points, ticks).unwrap(),
    )
}

#[test]
fn how_a_colour_looks_or_is_sent_changes_no_clip() {
    let was = set(Some(swatch(4)), vec![lane("r", colours())]);
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        for model in ColourModel::ALL {
            let mut p = was.clone();
            let report = apply(&mut p, give(Some(joint(size, *model, 4))));
            assert_eq!(p[ONE].slots, was[ONE].slots, "{size:?} {model:?}");
            assert_eq!(report.converted_points, 0);
        }
    }
    // Nor does what an argument is: its range, or a whole number in place of a Float.
    let mut p = was.clone();
    let entry = || EntryKey("glow".into());
    for edit in [
        DefinitionEdit::SetFieldType {
            entry: entry(),
            field: field("g"),
            value_type: FieldType::Int,
        },
        DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: field("g"),
            range: Some([0.0, 255.0]),
        },
    ] {
        let report = apply(&mut p, define(edit));
        assert_eq!(p[ONE].slots, was[ONE].slots);
        assert_eq!(report.converted_points, 0);
    }
    let sent = at(&p, 960.0).1;
    assert_eq!(sent[1], 136.0, "orange's green, of 255");
}

#[test]
fn alpha_leaves_for_a_lane_of_its_own_and_comes_back() {
    let was = set(Some(swatch(4)), vec![lane("r", colours())]);
    let mut p = was.clone();
    let report = apply(&mut p, give(Some(swatch(3))));
    let found = lanes(&p);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], ("r", &opaque()[..]), "every fade as it was");
    let alphas: Vec<_> = found[1]
        .1
        .iter()
        .map(|p| (p.time.0, p.value, p.curve))
        .collect();
    let own = [
        (0, 1.0, 0.4),
        (960, 0.25, 0.0),
        (1920, 1.0, 0.0),
        (3840, 1.0, 0.0),
    ];
    assert_eq!((found[1].0, &alphas[..]), ("a", &own[..]));
    assert_eq!(report.converted_points, 4);
    apply(&mut p, give(Some(swatch(4))));
    assert_eq!(p, was);
    // One that has no lane goes in at its value.
    let mut p = set(Some(swatch(3)), vec![lane("r", opaque())]);
    let report = apply(&mut p, give(Some(swatch(4))));
    assert_eq!(report.joined_held, 1);
    let points = lanes(&p)[0].1;
    assert!(points.iter().all(|p| p.number(3) == 0.2));
    assert_eq!(points[0].value, 200.0, "black keeps its hue");
    // One whose points stand elsewhere takes the colour apart and goes in with the rest.
    let ramp = [(0, 0.0), (3840, 1.0)].map(|(t, v)| Breakpoint::new(BeatTime(t), v));
    let was = set(
        Some(swatch(3)),
        vec![lane("r", opaque()), lane("a", ramp.into())],
    );
    let mut p = was.clone();
    let report = apply(&mut p, give(Some(swatch(4))));
    let found = lanes(&p);
    assert_eq!(found.len(), 1);
    assert_eq!(
        report.converted_points,
        found[0].1.len(),
        "it says how many there are"
    );
    for ticks in (0..3840).step_by(16) {
        let (now, before) = (at(&p, ticks as f64).1, at(&was, ticks as f64).1);
        let ramp = ticks as f64 / 3840.0;
        // A join keeps a bent line and a straight one to 3 % of what they go through.
        assert!((now[3] - ramp).abs() < 0.031, "{ticks}: {now:?}");
        let near = (0..3).all(|i| (now[i] - before[i]).abs() < 0.045);
        assert!(near, "{ticks}: {now:?}, was {before:?}");
    }
}

#[test]
fn a_joined_colour_takes_a_hue_from_beside_a_black_and_keeps_its_messages() {
    let steps = |values: [f64; 4]| -> Vec<Breakpoint> {
        let times = [0, 960, 1920, 3840].into_iter();
        times
            .zip(values)
            .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
            .collect()
    };
    let apart = vec![
        lane("r", steps([0.0, 0.0, 0.0, 0.5])),
        lane("g", steps([0.0, 0.0, 0.0, 0.5])),
        lane("b", steps([0.0, 1.0, 0.0, 0.5])),
    ];
    let mut p = set(None, apart);
    apply(&mut p, give(Some(swatch(3))));
    let points = lanes(&p)[0].1;
    assert_eq!(points.len(), 4, "no more than there were");
    assert!(points.iter().all(|p| p.value == 240.0), "{points:?}");
    assert!(points[..3].iter().all(|p| p.way == Way::Rgb));
    assert_eq!(at(&p, 480.0).1[..3], [0.0, 0.0, 0.5]);
}

fn write(content: LaneContent, range: std::ops::Range<u64>) -> ProjectEdit {
    ProjectEdit::EditLane {
        track: ONE,
        slot: 0,
        edit: LaneEdit::ReplaceRange {
            range: BeatTime(range.start)..BeatTime(range.end),
            lanes: vec![(LaneKey::Envelope(argument("r")), content)],
            point_policy: PointReplacement::KeepEdges,
            carried: vec![],
        },
    }
}

#[test]
fn a_colour_goes_on_any_colours_lane_and_no_other() {
    let xy = JointKind::Xy;
    let picker = joint(ColourSize::Picker, ColourModel::Hsv, 4).kind;
    let points = vec![colour(960, [90.0, 1.0, 1.0, 1.0], Way::Rgb)];
    let mut p = set(Some(swatch(3)), vec![]);
    let paste = |kind| write(LaneContent::WholePoints(kind, points.clone()), 960..961);
    let error = edit::apply(&mut p.clone(), paste(xy)).unwrap_err().0;
    assert!(error.contains("Colour lane"), "{error}");
    apply(&mut p, paste(picker));
    assert_eq!(lanes(&p)[0].1, points);
}

/// A line written in the hue's row stays as it was drawn, whichever way round the wheel it goes, and
/// one undo gives the fades it wrote over back.
#[test]
fn a_hue_row_goes_the_way_it_was_drawn() {
    let base = vec![
        colour(0, [120.0, 1.0, 1.0, 1.0], Way::Plain),
        colour(3840, [120.0, 0.5, 0.5, 1.0], Way::Plain),
    ];
    let was = set(Some(swatch(3)), vec![lane("r", base)]);
    let point = |(time, hue): &(u64, f64)| Breakpoint::new(BeatTime(*time), hue + 0.0);
    for drawn in [
        // Down and up again a little: the short way.
        vec![(960, 40.0), (1920, 90.0)],
        // From one end nearly to the other, both ways: the long way round.
        vec![(960, 10.0), (1920, 350.0)],
        vec![(960, 350.0), (1920, 10.0)],
        // The whole of it, and exactly half.
        vec![(960, 0.0), (1920, 360.0)],
        vec![(960, 360.0), (1920, 0.0)],
        vec![(960, 300.0), (1920, 120.0)],
        vec![(960, 120.0), (1920, 300.0)],
        // Over the end of the wheel, as a jump from the top of the row to its foot.
        vec![(960, 350.0), (1440, 360.0), (1440, 0.0), (1920, 10.0)],
    ] {
        let line: Vec<_> = drawn.iter().map(point).collect();
        let edit = write(
            LaneContent::Row {
                number: 0,
                points: line.clone(),
            },
            960..1921,
        );
        let mut p = was.clone();
        let report = apply(&mut p, edit.clone());
        assert!(report.wheel_fades > 0, "it says the fades changed");
        let hue = LaneNumbers::new(
            None,
            [(
                argument("r"),
                LaneNumber {
                    spec: p[ONE]
                        .lane_numbers(&p.definitions, &argument("r"))
                        .unwrap()
                        .numbers[0]
                        .spec
                        .clone(),
                    axis: Axis::Continuous,
                },
            )],
        )
        .reader(&line);
        for ticks in 960..1920 {
            let ticks = ticks as f64;
            let (now, own) = (at(&p, ticks).0[0], hue.read(&line, ticks).unwrap()[0]);
            // The two ends of the row are one hue.
            let apart = (now - own).abs();
            assert!(
                apart.min((360.0 - apart).abs()) < 1e-6,
                "{drawn:?} at {ticks}: {now}, drawn {own}"
            );
        }
        // The rows beside it stay near what they were.
        for ticks in (0..3840).step_by(16) {
            let (now, before) = (at(&p, ticks as f64).0, at(&was, ticks as f64).0);
            let near = (1..3).all(|i| (now[i] - before[i]).abs() <= 0.0125);
            assert!(near, "{drawn:?} at {ticks}: {now:?}, was {before:?}");
        }
        let mut engine = Engine::new(was.clone()).unwrap();
        engine.execute(Command::Edit(edit)).unwrap();
        assert_eq!(engine.project(), &p);
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), &was, "every fade as it was");
    }
}

#[test]
fn a_point_put_in_a_long_way_round_leaves_it_as_it_went() {
    let was = set(Some(swatch(3)), vec![lane("r", opaque())]);
    let mut points = opaque();
    // A quarter of the turn from blue round to blue.
    points.insert(3, colour(2400, [330.0, 1.0, 0.5, 1.0], Way::WheelLong));
    let mut p = was.clone();
    let edit = EnvelopeEdit::SetPoints {
        target: argument("r"),
        points,
    };
    apply(
        &mut p,
        ProjectEdit::EditEnvelope {
            track: ONE,
            slot: 0,
            edit,
        },
    );
    for ticks in (1920..3840).step_by(16) {
        let (now, before) = (at(&p, ticks as f64).0, at(&was, ticks as f64).0);
        let apart = (now[0] - before[0]).abs();
        assert!(
            apart.min(360.0 - apart) < 1e-6,
            "{ticks}: {now:?}, was {before:?}"
        );
    }
}

/// What Simplify leaves of `points` on a lane of `joint`, and the furthest that anything sent then lies
/// from what it was, as a share of its range, looked at far more closely than Simplify does.
fn simplified(joint: JointControl, points: &[Breakpoint]) -> (Vec<Breakpoint>, f64) {
    let p = set(Some(joint), vec![lane("r", points.to_vec())]);
    let lane = p[ONE].lane_numbers(&p.definitions, &argument("r")).unwrap();
    let left = simplify_colour_points(points, BeatTime(0)..BeatTime(u64::MAX), &lane);
    lane.check(&left).unwrap();
    let (was, now) = (lane.reader(points), lane.reader(&left));
    let end = points.last().unwrap().time.ticks();
    let furthest = (0..=end * 2)
        .map(|half| {
            let ticks = half as f64 / 2.0;
            let was = was.sent(points, ticks).unwrap();
            let now = now.sent(&left, ticks).unwrap();
            let apart = was.iter().zip(now).map(|(was, now)| (was - now).abs());
            apart.fold(0.0, f64::max)
        })
        .fold(0.0, f64::max);
    (left, furthest)
}

const FADES: [Way; 4] = [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong];

#[test]
fn simplify_takes_no_colour_that_what_is_sent_needs() {
    // Each hue lies on the line between its neighbours', whatever the fades do between them.
    for model in [ColourModel::Rgb, ColourModel::Hsv] {
        for [first, second] in FADES.iter().flat_map(|a| FADES.map(|b| [*a, b])) {
            let points = [
                colour(0, [0.0, 1.0, 1.0, 1.0], first),
                colour(960, [60.0, 1.0, 1.0, 1.0], second),
                colour(1920, [120.0, 1.0, 1.0, 1.0], Way::Plain),
            ];
            let (left, furthest) = simplified(joint(ColourSize::Swatch, model, 3), &points);
            assert!(
                furthest <= 0.012,
                "{model:?} {first:?} {second:?}: what is sent moved by {furthest:.3}"
            );
            // Only the short way round goes through yellow by itself, and between two full hues this
            // near an RGB fade is that way too.
            let goes = first == Way::WheelShort && matches!(second, Way::WheelShort | Way::Rgb);
            assert_eq!(
                left.len(),
                if goes { 2 } else { 3 },
                "{model:?} {first:?} {second:?}"
            );
        }
    }
}

#[test]
fn simplify_sees_a_turn_that_comes_back_to_its_colour() {
    // Three reds: the first stretch goes once round the wheel, and every point holds the same.
    let red = |time, way| colour(time, [0.0, 1.0, 1.0, 1.0], way);
    let points = [
        red(0, Way::WheelLong),
        red(960, Way::Plain),
        red(1920, Way::Plain),
        red(3840, Way::Plain),
    ];
    let (left, furthest) = simplified(swatch(3), &points);
    assert_eq!(left, [&points[..2], &points[3..]].concat());
    assert_eq!(furthest, 0.0);
}

#[test]
fn simplify_thins_a_colour_that_every_fade_carries_by_itself() {
    // Points put on each fade where it goes anyway, with a jump after it that stays.
    for way in FADES {
        let ends = [
            colour(0, [20.0, 0.9, 0.8, 1.0], way),
            colour(1920, [200.0, 0.6, 1.0, 0.5], Way::Plain),
            colour(1920, [90.0, 0.5, 0.5, 1.0], Way::Plain),
        ];
        let p = set(Some(swatch(4)), vec![lane("r", ends.to_vec())]);
        let lane = p[ONE].lane_numbers(&p.definitions, &argument("r")).unwrap();
        let reader = lane.reader(&ends);
        let mut points = ends.to_vec();
        for i in (1..8).rev() {
            let cut = reader.edge(&ends, BeatTime(i * 240)).unwrap();
            points.insert(1, cut.leaving);
        }
        reader.keep_ways(&ends, &mut points);
        assert_eq!(points.len(), 10);
        let (left, furthest) = simplified(swatch(4), &points);
        assert!(furthest <= 0.012, "{way:?}: {furthest:.3}");
        // Short ways that make up more than half the wheel can't become one, which would go back.
        let most = if way == Way::WheelLong { 5 } else { 3 };
        assert!(left.len() <= most, "{way:?}: {} points", left.len());
        assert_eq!(left[left.len() - 2..], ends[1..], "{way:?}: the jump");
    }
}
