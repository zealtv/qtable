//! One lane that drives the arguments of a colour.
use super::super::PlannedAction;
use super::super::cluster_sim::MS;
use super::super::parameter_controls::SendValue;
use super::*;

const BEAT: u64 = TICKS_PER_BEAT;
const KEYS: [&str; 4] = ["a", "b", "c", "d"];

fn argument(field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DeviceId(1)),
        parameter: ParameterKey("glow".into()),
        field: FieldKey(field.into()),
    }
}

fn joint(model: ColourModel, count: usize, lane: JointLane) -> JointControl {
    let colour = ColourControl {
        model,
        ..ColourControl::new(ColourSize::Swatch)
    };
    JointControl {
        lane,
        ..JointControl::new(JointKind::Colour(colour), count)
    }
}

/// The base project with a `/glow` of `count` Floats that a colour takes, and `lanes` in its clip, one
/// beat long.
fn project(joint: JointControl, lanes: Vec<(&str, Vec<Breakpoint>)>) -> Project {
    let mut project = super::super::tests::project(0.0, true);
    let device = project.tracks[0].devices[0].id;
    let count = joint.positions(0).end;
    let field = |key: &&str| FieldDef::new(FieldKey((*key).into()), FieldType::Float, true);
    let mut fields: Vec<_> = KEYS[..count].iter().map(field).collect();
    fields[0].joint = Some(joint);
    let surface = project.definition_of_mut(device).unwrap();
    surface.parameters.push(ParameterDef {
        key: EntryKey("glow".into()),
        name: String::new(),
        path: OscAddress::Relative("/glow".into()),
        fields,
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    project.seed_values();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    clip.lanes = lanes
        .into_iter()
        .map(|(field, points)| {
            Lane::Envelope(AutomationEnvelope {
                region: None,
                target: argument(field),
                points,
            })
        })
        .collect();
    project.validate().unwrap();
    project
}

fn colour(time: u64, numbers: [f64; 4], way: Way) -> Breakpoint {
    Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), numbers[0]).with_rest(&numbers[1..])
    }
}

/// `project` with `joint` on its colour's arguments, its clips' lanes with it.
fn converted(mut project: Project, joint: Option<JointControl>) -> Project {
    let device = project.tracks[0].devices[0].id;
    let definition = project.definition_of(device).unwrap().id;
    let edit = crate::edit::DefinitionEdit::SetFieldJoint {
        entry: EntryKey("glow".into()),
        field: FieldKey("a".into()),
        joint,
    };
    let edit = crate::edit::ProjectEdit::EditDefinition { definition, edit };
    crate::edit::apply(&mut project, edit).unwrap();
    project.validate().unwrap();
    project
}

struct Playing {
    planner: Planner,
    clock: InternalClock,
    automation: Automation,
    start: Instant,
}

fn play(project: Project) -> Playing {
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    let start = Instant::now();
    let mut automation = Automation::default();
    planner.launch(TrackId(1), 0, &mut clock, start).unwrap();
    automation.sync(&planner, &clock, start);
    Playing {
        planner,
        clock,
        automation,
        start,
    }
}

impl Playing {
    /// The message `/glow` sends `ms` after the launch.
    fn sent(&self, ms: u64) -> Vec<f32> {
        let target = argument("a").on(TrackId(1)).parameter;
        let sent = self.automation.sample(&target, self.start + MS(ms), 0.0);
        let sent = sent.expect("driven");
        sent.0
            .iter()
            .map(|value| match value {
                SendValue::Float(value) => *value,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn next(&self, ms: u64) -> Option<Duration> {
        let target = argument("a").on(TrackId(1)).parameter;
        self.automation
            .next_frame(&target, self.start + MS(ms), 0.0)
            .map(|at| at - self.start)
    }

    /// The first `count` jumps a launch plans: when each goes and the arguments it names.
    fn jumps(&self, count: usize) -> Vec<(Duration, Vec<FieldRef>)> {
        let mut planner = self.planner.clone();
        let mut found = Vec::new();
        for _ in 0..count {
            let event = planner.next_jump(&planner.voices[0], &self.clock);
            let event = event.expect("the clip loops");
            let PlannedAction::Automate { fields, .. } = &event.action else {
                panic!("a jump")
            };
            found.push((event.at - self.start, fields.clone()));
            planner.consume(&event);
        }
        found
    }
}

/// How far `b`'s messages are from `a`'s at most, over two passes.
fn apart(a: &Playing, b: &Playing) -> f32 {
    let mut worst: f32 = 0.0;
    for ms in 0..1000 {
        for (a, b) in a.sent(ms).into_iter().zip(b.sent(ms)) {
            worst = worst.max((a - b).abs());
        }
    }
    worst
}

// The clip is a beat long: 500 ms at 120 BPM.

#[test]
fn one_lane_sends_every_argument_of_the_colour_in_one_message() {
    let points = vec![
        colour(0, [0.0, 1.0, 1.0, 1.0], Way::Rgb),
        colour(BEAT / 2, [120.0, 1.0, 1.0, 1.0], Way::WheelShort),
        colour(BEAT, [240.0, 1.0, 1.0, 0.0], Way::Plain),
    ];
    let one = |model, count| {
        project(
            joint(model, count, JointLane::One),
            vec![("a", points.clone())],
        )
    };
    let near = |found: Vec<f32>, expected: &[f32]| {
        assert_eq!(found.len(), expected.len());
        let close = found
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(close, "{found:?} isn't {expected:?}");
    };
    let three = play(one(ColourModel::Rgb, 3));
    near(three.sent(0), &[1.0, 0.0, 0.0]);
    near(three.sent(125), &[0.5, 0.5, 0.0]);
    near(three.sent(375), &[0.0, 1.0, 1.0]);
    let four = play(one(ColourModel::Rgb, 4));
    near(four.sent(375), &[0.0, 1.0, 1.0, 0.5]);
    let hsv = play(one(ColourModel::Hsv, 4));
    near(hsv.sent(375), &[0.5, 1.0, 1.0, 0.5]);
    LANE_READS.set(0);
    four.sent(130);
    assert_eq!(LANE_READS.get(), 1, "and reads the lane once for them all");
}

/// A frame is due wherever the colour moves, a whole turn between two points of one colour included,
/// and none where it holds.
#[test]
fn a_frame_is_due_while_the_colour_moves() {
    let blue = [240.0, 1.0, 1.0, 1.0];
    let hold = [(0, Way::Plain), (BEAT, Way::Plain)].map(|(time, way)| colour(time, blue, way));
    let turn = [(0, Way::WheelLong), (BEAT, Way::Plain)].map(|(time, way)| colour(time, blue, way));
    let one = |points: &[Breakpoint]| {
        let joint = joint(ColourModel::Rgb, 3, JointLane::One);
        play(project(joint, vec![("a", points.into())]))
    };
    assert_eq!(one(&hold).next(100), None);
    assert_eq!(one(&turn).next(100), Some(MS(100)));
    // Grey to grey by way of grey, and a loop that goes back to another colour.
    let grey = |time, bright| colour(time, [0.0, 0.0, bright, 1.0], Way::Plain);
    let step = one(&[grey(0, 0.2), grey(BEAT / 2, 0.2), grey(BEAT / 2, 0.8)]);
    assert_eq!(step.next(100), Some(MS(250)));
    assert_eq!(step.next(300), Some(MS(500)), "back to the start");
}

/// Lanes that joined into a colour's, or came apart from one, send what they did: the same jumps at the
/// same instants, and between them the same messages, but for how near a conversion keeps to them.
#[test]
fn a_converted_set_plays_as_it_did_message_by_message() {
    // SplitMix64, as the value seam's cases use.
    let mut state = 11_u64;
    let mut next = |below: u64| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    };
    for case in 0..80 {
        let (model, count) = [
            (ColourModel::Rgb, 3),
            (ColourModel::Rgb, 4),
            (ColourModel::Hsv, 3),
            (ColourModel::Hsv, 4),
        ][case % 4];
        let bent = case % 8 >= 4;
        let mut points = |least: u64| {
            let mut times: Vec<_> = (0..2 + next(4)).map(|_| next(17) * 60).collect();
            times.sort();
            // At most two at a time.
            let mut kept: Vec<u64> = Vec::new();
            for time in times {
                if kept.iter().filter(|t| **t == time).count() < 2 {
                    kept.push(time);
                }
            }
            kept.into_iter()
                .map(|time| {
                    let curve = if bent {
                        next(17) as f32 / 8.0 - 1.0
                    } else {
                        0.0
                    };
                    let value = (least + next(101 - least)) as f64 / 100.0;
                    Breakpoint::new(BeatTime(time), value).curved(curve)
                })
                .collect::<Vec<_>>()
        };
        // Hue is on its own only where there is one to see.
        let least = if model == ColourModel::Hsv { 5 } else { 0 };
        let lanes = KEYS[..count].iter().enumerate();
        let lanes = lanes.map(|(i, key)| (*key, points(if i == 0 { 0 } else { least })));
        let each = project(joint(model, count, JointLane::Each), lanes.collect());
        let one = converted(each.clone(), Some(joint(model, count, JointLane::One)));
        let again = converted(one.clone(), None);
        let [each, one, again] = [each, one, again].map(play);
        let worst = apart(&each, &one);
        // Alpha multiplied in bends the others: held to 1 % of the range, as a bent line to 3 %.
        let allowed = match (bent, model, count) {
            (true, ColourModel::Rgb, 4) => 0.045,
            (true, ..) => 0.031,
            (false, ColourModel::Rgb, 4) => 0.0101,
            _ => 1e-5,
        };
        assert!(worst <= allowed, "case {case}, joined: {worst}");
        let worst = apart(&one, &again);
        assert!(worst <= 0.0125, "case {case}, split again: {worst}");
        assert_eq!(each.jumps(12), one.jumps(12), "case {case}");
    }
}

/// Every fade comes apart into lanes that send what it did, hue going past either end of its range
/// among them.
#[test]
fn every_fade_splits_into_lanes_that_play_it() {
    let ends = [
        ([350.0, 1.0, 1.0, 1.0], [10.0, 0.6, 0.8, 0.2]),
        ([10.0, 0.6, 0.8, 1.0], [350.0, 1.0, 1.0, 1.0]),
        ([0.0, 1.0, 1.0, 1.0], [0.0, 1.0, 1.0, 1.0]),
        ([0.0, 0.0, 0.5, 1.0], [240.0, 1.0, 1.0, 0.5]),
        ([240.0, 1.0, 1.0, 1.0], [60.0, 1.0, 0.0, 1.0]),
    ];
    for model in ColourModel::ALL {
        for count in [3, 4] {
            for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
                for (from, to) in ends {
                    let points = vec![
                        colour(0, from, way),
                        colour(BEAT, to, Way::Plain).curved(0.0),
                    ];
                    let one = project(
                        joint(*model, count, JointLane::One),
                        vec![("a", points.clone())],
                    );
                    let each = converted(one.clone(), None);
                    let [one, each] = [one, each].map(play);
                    // A hue that goes round jumps within a tick of where it did, half a millisecond.
                    let mut off = 0;
                    for ms in 0..500 {
                        let (one, each) = (one.sent(ms), each.sent(ms));
                        let near = one.iter().zip(&each).all(|(a, b)| (a - b).abs() <= 0.0125);
                        off += usize::from(!near);
                    }
                    assert!(
                        off <= 1,
                        "{model:?} {count} {way:?} {from:?} {to:?}: {off} ms off"
                    );
                }
            }
        }
    }
}
