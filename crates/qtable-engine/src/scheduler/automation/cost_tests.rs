//! What the envelope index costs a set in which nothing writes: a rebuild, a hand's move, and a
//! frame's sample and wake for every driven parameter. Printed, not asserted: run it in a
//! release build on a quiet machine, against a build of the revision to compare with.
use super::*;

/// What drives each track's parameter, all in one looping beat.
#[derive(Clone, Copy, Debug)]
enum Arm {
    /// The Probe's Level by one envelope: a slider's lane.
    Slider,
    /// A place of two numbers by a lane each.
    Two,
    /// The same place by one lane, its points corners.
    Corner,
    /// The same, its points smooth.
    Smooth,
    /// A span by one lane, its two ends always in order.
    Span,
    /// A span by a lane each, the two out of order half the time.
    Crossing,
    /// A colour of three arguments by a lane each.
    Three,
    /// The same colour by one lane, going from point to point this way.
    Colour(Way),
}

impl Arm {
    fn joint(self) -> Option<JointControl> {
        let colour = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
        let one = |kind, count| {
            Some(JointControl {
                lane: JointLane::One,
                ..JointControl::new(kind, count)
            })
        };
        match self {
            Self::Slider | Self::Two | Self::Three => None,
            Self::Corner | Self::Smooth => one(JointKind::Xy, 2),
            Self::Span => one(JointKind::Span, 2),
            Self::Crossing => Some(JointControl {
                lane: JointLane::Each,
                ..JointControl::new(JointKind::Span, 2)
            }),
            Self::Colour(_) => one(colour, 3),
        }
    }
}

/// `count` tracks, each playing a looping clip that drives one of its parameters by `arm`.
fn driven(count: u64, arm: Arm) -> (Planner, InternalClock, Instant, Vec<FieldRef>) {
    let mut base = super::super::tests::project(0.0, true);
    let device = base.tracks[0].devices[0].id;
    let mut fields =
        ["x", "y", "z"].map(|key| FieldDef::new(FieldKey(key.into()), FieldType::Float, true));
    fields[0].joint = arm.joint();
    // The place keeps its two arguments, as earlier revisions of this probe had them.
    let taken = match arm {
        Arm::Three | Arm::Colour(_) => 3,
        _ => 2,
    };
    let surface = base.definition_of_mut(device).unwrap();
    surface.parameters.push(ParameterDef {
        key: EntryKey("place".into()),
        name: String::new(),
        path: OscAddress::Relative("/place".into()),
        fields: fields[..taken].into(),
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    base.seed_values();
    let mut project = base.clone();
    project.tracks.clear();
    // Eight points round the beat, back where they began.
    let points = |numbers: fn(f64) -> (f64, Vec<f64>), way: Way| -> Vec<Breakpoint> {
        (0..=8_u64)
            .map(|i| {
                let (value, rest) = numbers((i % 8) as f64 / 8.0 * std::f64::consts::TAU);
                let point = Breakpoint::new(BeatTime(i * 120), value).with_rest(rest);
                Breakpoint { way, ..point }
            })
            .collect()
    };
    let x = |turn: f64| (0.5 + turn.cos() / 2.0, vec![]);
    let y = |turn: f64| (0.5 + turn.sin() / 2.0, vec![]);
    let both = |turn: f64| (0.5 + turn.cos() / 2.0, vec![0.5 + turn.sin() / 2.0]);
    let colour = |turn: f64| (turn.to_degrees(), vec![0.8, 0.9, 1.0]);
    let ends = |turn: f64| (0.25 + turn.cos() / 4.0, vec![0.75 + turn.sin() / 4.0]);
    let mut driven = Vec::new();
    for id in 1..=count {
        let mut track = super::super::tests::copy_track(&base.tracks[0], TrackId(1000 + id));
        track.set_probe_on(true);
        track.slots[1].clip = None;
        let place = |field: &str| ArgumentRef {
            device: DeviceRef::Chain(track.devices[0].id),
            parameter: ParameterKey("place".into()),
            field: FieldKey(field.into()),
        };
        let lanes = match arm {
            Arm::Slider => vec![(ArgumentRef::probe_level(track.id), points(x, Way::Plain))],
            Arm::Two | Arm::Crossing => vec![
                (place("x"), points(x, Way::Plain)),
                (place("y"), points(y, Way::Plain)),
            ],
            Arm::Corner => vec![(place("x"), points(both, Way::Plain))],
            Arm::Smooth => vec![(place("x"), points(both, Way::Smooth))],
            Arm::Three => ["x", "y", "z"]
                .map(|key| (place(key), points(x, Way::Plain)))
                .into(),
            Arm::Colour(way) => vec![(place("x"), points(colour, way))],
            Arm::Span => vec![(place("x"), points(ends, Way::Plain))],
        };
        driven.push(lanes[0].0.on(track.id));
        let clip = track.slots[0].clip.as_mut().unwrap();
        clip.id = ClipId(id);
        clip.events.clear();
        clip.lanes = lanes
            .into_iter()
            .map(|(target, points)| {
                Lane::Envelope(AutomationEnvelope {
                    region: None,
                    target,
                    points,
                })
            })
            .collect();
        project.tracks.push(track);
    }
    project.remove_unused_definitions();
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    let start = Instant::now();
    clock.play(start);
    for id in 1..=count {
        planner
            .launch_at(TrackId(1000 + id), 0, BeatTime::ZERO)
            .unwrap();
    }
    (planner, clock, start, driven)
}

/// The median, in microseconds, of `rounds` calls of `f`.
fn median(rounds: u32, mut f: impl FnMut(u32)) -> f64 {
    let mut samples: Vec<f64> = (0..rounds)
        .map(|round| {
            let began = Instant::now();
            f(round);
            began.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

#[test]
#[ignore]
fn envelope_index_cost_probe() {
    // The slider again at the end, to show what the first arm pays for coming first.
    for arm in [
        Arm::Slider,
        Arm::Two,
        Arm::Corner,
        Arm::Smooth,
        Arm::Span,
        Arm::Crossing,
        Arm::Three,
        Arm::Colour(Way::Plain),
        Arm::Colour(Way::Rgb),
        Arm::Colour(Way::WheelShort),
        Arm::Slider,
    ] {
        let (planner, clock, start, fields) = driven(256, arm);
        let mut index = Automation::default();
        index.sync(&planner, &clock, start);
        let at = |round: u32| start + Duration::from_millis(1 + u64::from(round));
        let frame = median(2000, |round| {
            for field in &fields {
                std::hint::black_box(index.sample(&field.parameter, at(round), 0.0));
            }
        });
        let wake = median(2000, |round| {
            for field in &fields {
                std::hint::black_box(index.next_frame(&field.parameter, at(round), 0.0));
            }
        });
        let publish = median(1000, |round| {
            std::hint::black_box(index.values(at(round)));
        });
        let copy = median(2000, |_| {
            std::hint::black_box(index.clone());
        });
        let hand = median(500, |round| {
            index.update_parameters(&planner.project, at(round), &fields[..1]);
        });
        super::super::changed::take_all_as_changed(true);
        let sync = median(200, |round| {
            index.sync(&planner, &clock, at(1000 + round));
        });
        super::super::changed::take_all_as_changed(false);
        println!(
            "envelope_index_cost 256 driven by {arm:?}: frame {frame:.2} us, wake {wake:.2} us, publish {publish:.2} us, copy {copy:.3} us, hand {hand:.1} us, sync {sync:.1} us"
        );
    }
}

/// What a sync, a hand's move and a frame do for the clips' scripts in a set without one: nothing is held for
/// them, and looking for them allocates nothing.
#[test]
fn a_set_without_a_script_holds_nothing_for_one() {
    let (planner, clock, at, fields) = driven(4, Arm::Slider);
    let looked = crate::scheduler::plan_cost_tests::allocations(|| {
        assert!(scripted::sets(&planner).is_empty());
    });
    assert_eq!(looked, 0);
    let mut automation = Automation::default();
    automation.sync(&planner, &clock, at);
    automation.update_parameters(&planner.project, at, &fields);
    assert_eq!(automation.sets.capacity(), 0);
    let state = automation.history.last().unwrap();
    assert!(state.fields.len() >= 4);
    assert!(
        state
            .fields
            .values()
            .all(|field| field.scripts.capacity() == 0)
    );
    let positions = state
        .parameters
        .values()
        .flat_map(|driven| driven.positions.iter());
    assert!(positions.clone().count() >= 4);
    assert!(positions.clone().all(|position| !position.scripted));
}
