//! What a referring hit's rebuild at dispatch costs (`Planner::referring_packet`), beside a
//! following hit's (`Planner::following_packet`), the rebuild it was modelled on: the design of
//! 2026-12-20 guessed the two cost about the same. One test pins what the rebuild reads and that
//! it allocates no more than a following hit's; an ignored probe times both in interleaved
//! rounds, for a paired run in an optimized build on a quiet machine:
//!
//! `cargo test --release -p qtable-engine --lib scheduler::reference_cost_tests -- --ignored --nocapture --test-threads=1`
use super::plan_cost_tests::allocations;
use super::references::Refers;
use super::values::Values;
use super::*;
use crate::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use crate::model::*;
use rosc::OscType;

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

/// One track whose Surface sits at `/{box}` (`box` from 0 to 3) with a parameter `/opacity`
/// holding 0.75, and whose clip hits, on each of four beats, both the Surface's event `/debug/id`
/// (which follows `box`) and a lane `/event 0.0 {target.opacity} 3000`. With `driven`, the clip
/// also automates both `box` and `opacity`.
pub(super) fn project(driven: bool) -> (Project, DeviceId) {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", 9000));
    let mut track = Track::new(TRACK, "Layer", 1);
    track.route = Route::single(OUT);
    p.tracks.push(track);
    let beat = BeatTime::from_beats(1).unwrap().ticks();
    let mut clip = Clip::new(ClipId(1), "Layer", BeatTime(4 * beat), LIVE_CLIP_PALETTE[0]).unwrap();
    let hits: Vec<Event> = (0..4)
        .map(|i| {
            p.hit(
                TRACK,
                BeatTime(i * beat),
                OscAddress::Relative("/debug/id".into()),
                vec![],
            )
            .unwrap()
        })
        .collect();
    let device = hits[0].definition.event().unwrap().device;
    let definition = p.track(TRACK).unwrap().device(device).unwrap();
    let definition = definition.definition_id().unwrap();
    let apply = |p: &mut Project, edit: ProjectEdit| {
        edit::apply(p, edit).unwrap();
    };
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/opacity".into()),
                name: String::new(),
            },
        },
    );
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::parse("0..3").unwrap(),
            },
        },
    );
    apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: opacity(device),
            values: vec![(FieldKey("f1".into()), 0.75)],
        },
    );
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), "/event 0.0 {target.opacity} 3000").unwrap(),
    ));
    clip.events = hits
        .into_iter()
        .flat_map(|hit| {
            let lane = Event {
                position: hit.position,
                definition: HitRef::Message(MessageKey("m1".into())),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            };
            [hit, lane]
        })
        .collect();
    if driven {
        for (parameter, field, high) in [("opacity", "f1", 1.0), (TARGET_PATH, "box", 3.0)] {
            clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                region: None,
                target: ArgumentRef {
                    device: DeviceRef::Chain(device),
                    parameter: ParameterKey(parameter.into()),
                    field: FieldKey(field.into()),
                },
                points: vec![
                    Breakpoint {
                        time: BeatTime(0),
                        value: 0.0,
                        curve: 0.0,
                    },
                    Breakpoint {
                        time: BeatTime(4 * beat),
                        value: high,
                        curve: 0.0,
                    },
                ],
            }));
        }
    }
    p[TRACK].slots[0].clip = Some(clip);
    p.validate().unwrap();
    (p, device)
}

fn opacity(device: DeviceId) -> ParameterRef {
    ParameterRef {
        track: TRACK,
        device: DeviceRef::Chain(device),
        key: ParameterKey("opacity".into()),
    }
}

/// A planner playing the clip, the value seam synced to it, and the plan's first following send
/// and first referring send after `skip` of each.
struct Rig {
    planner: Planner,
    values: Values,
    following: (DueEvent, OscPacket, ParameterRef),
    referring: (DueEvent, OscPacket, Arc<[super::references::ReferenceRead]>),
}

fn rig(driven: bool, skip: usize) -> Rig {
    let (project, _) = project(driven);
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let plan = planner.plan(&clock, start);
    let mut values = Values::default();
    values.sync(&planner, &clock, start);
    let mut following = plan.iter().filter_map(|event| match &event.action {
        PlannedAction::Send {
            packet: Some(packet),
            follows: Some(parameter),
            ..
        } => Some((event.clone(), packet.clone(), parameter.clone())),
        _ => None,
    });
    let mut referring = plan.iter().filter_map(|event| match &event.action {
        PlannedAction::Send {
            packet: Some(packet),
            refers: Some(Refers::Read(reads)),
            ..
        } => Some((event.clone(), packet.clone(), Arc::clone(reads))),
        _ => None,
    });
    Rig {
        following: following.nth(skip).expect("a following send"),
        referring: referring.nth(skip).expect("a referring send"),
        planner,
        values,
    }
}

impl Rig {
    fn follow(&self) -> Option<OscPacket> {
        let (event, packet, parameter) = &self.following;
        self.planner
            .following_packet((&self.values, None), event, OUT, packet, parameter)
    }

    fn refer(&self) -> Option<OscPacket> {
        let (event, packet, reads) = &self.referring;
        self.planner
            .referring_packet(&self.values, event, OUT, packet, reads)
    }
}

fn second_argument(packet: &OscPacket) -> OscType {
    match packet {
        OscPacket::Message(message) => message.args[1].clone(),
        OscPacket::Bundle(_) => panic!("a hit sends a message"),
    }
}

#[test]
fn a_referring_rebuild_reads_the_value_then_and_allocates_no_more_than_a_following_one() {
    // Stored: the value the Surface holds. Driven, on the third beat of four: the envelope's 0.5.
    for (driven, skip, expected) in [(false, 0, 0.75), (true, 2, 0.5)] {
        let rig = rig(driven, skip);
        let rebuilt = rig.refer().expect("reads a value");
        assert_eq!(
            second_argument(&rebuilt),
            OscType::Float(expected),
            "driven {driven}"
        );
        let refer = allocations(|| drop(rig.refer()));
        let follow = allocations(|| drop(rig.follow()));
        assert!(
            refer <= follow,
            "driven {driven}: a referring rebuild allocates {refer}, a following one {follow}"
        );
    }
}

/// Lines that are worked out at the hit's beat rather than filled in: a read under arithmetic, one
/// as a value of a set, one in the address, and a path variable there, which needs no arithmetic.
const WORKED: [(&str, &str); 4] = [
    ("half", "/event 0.0 {surface.opacity * 0.5} 3000"),
    ("pick", "/event 0.0 {pick(0, surface.opacity)} 3000"),
    (
        "address",
        "/event/{clamp(round(surface.opacity * 100), 0, 100)} 0.0 0.5 3000",
    ),
    ("variable", "/event/{path.box} 0.0 0.5 3000"),
];

/// A planner playing the clip with its lane typed as `text`, hit alone on each beat, and the
/// third beat's send of it.
struct LineRig {
    planner: Planner,
    clock: InternalClock,
    values: Values,
    start: Instant,
    event: DueEvent,
}

fn line_rig(text: &str) -> LineRig {
    let (mut project, _) = project(true);
    let clip = project[TRACK].slots[0].clip.as_mut().unwrap();
    for lane in &mut clip.lanes {
        if let Lane::Message(lane) = lane {
            *lane = MessageLane::parse(lane.key.clone(), text).unwrap();
        }
    }
    clip.events
        .retain(|event| matches!(event.definition, HitRef::Message(_)));
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let event = planner
        .plan(&clock, start)
        .into_iter()
        .filter(|event| matches!(event.action, PlannedAction::Send { .. }))
        .nth(2)
        .expect("the third beat's send");
    let mut values = Values::default();
    values.sync(&planner, &clock, start);
    LineRig {
        planner,
        clock,
        values,
        start,
        event,
    }
}

impl LineRig {
    /// The line as dispatch builds it at its beat.
    fn rebuild(&self) -> Option<OscPacket> {
        let PlannedAction::Send { packet, refers, .. } = &self.event.action else {
            unreachable!("a send was chosen");
        };
        match refers {
            Some(Refers::Worked(worked)) => self
                .planner
                .worked_packet((&self.values, None), &self.event, OUT, worked)
                .ok(),
            Some(Refers::Read(reads)) => self.planner.referring_packet(
                &self.values,
                &self.event,
                OUT,
                packet.as_ref()?,
                reads,
            ),
            _ => packet.clone(),
        }
    }

    /// A whole look-ahead of the lane, six hits long.
    fn plan(&self) -> Option<OscPacket> {
        std::hint::black_box(self.planner.plan(&self.clock, self.start));
        None
    }
}

#[test]
fn a_worked_rebuild_gives_the_value_at_its_beat_and_allocates_little_more_than_a_filled_one() {
    let filled = line_rig("/event 0.0 {surface.opacity} 3000");
    let fill = allocations(|| drop(filled.rebuild()));
    for (name, text) in WORKED {
        let rig = line_rig(text);
        let Some(OscPacket::Message(sent)) = rig.rebuild() else {
            panic!("{name}: a line sends a message");
        };
        match name {
            "half" => assert_eq!(sent.args[1], OscType::Float(0.25)),
            "pick" => assert!(
                [OscType::Float(0.0), OscType::Float(0.5)].contains(&sent.args[1]),
                "{sent:?}"
            ),
            // The third beat's 1.5 reads to the nearest box.
            "variable" => assert_eq!(sent.addr, "/event/2"),
            _ => assert_eq!(sent.addr, "/event/50"),
        }
        let worked = allocations(|| drop(rig.rebuild()));
        assert!(
            worked <= fill + 4,
            "{name}: a worked rebuild allocates {worked}, a filled one {fill}"
        );
    }
}

/// Nanoseconds per call of `f`, batched: `samples` batches of `batch` calls.
fn per_call(samples: usize, batch: usize, f: impl Fn() -> Option<OscPacket>) -> Vec<f64> {
    (0..samples)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..batch {
                std::hint::black_box(f());
            }
            t.elapsed().as_secs_f64() * 1e9 / batch as f64
        })
        .collect()
}

fn summary(mut samples: Vec<f64>) -> String {
    samples.sort_by(f64::total_cmp);
    let at = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    format!(
        "median {:.0} ns, p99 {:.0} ns, max {:.0} ns",
        at(0.5),
        at(0.99),
        at(1.0)
    )
}

/// The paired probe: in each round, each rebuild on a stored value and on a driven one, in an
/// order that rotates and reverses each round. Prints one line per rebuild per round.
#[test]
#[ignore]
fn rebuild_cost_probe() {
    let rigs = [("stored", rig(false, 0)), ("driven", rig(true, 2))];
    for (values, rig) in &rigs {
        println!(
            "rebuild_cost allocations {values}: follow {}, refer {}",
            allocations(|| drop(rig.follow())),
            allocations(|| drop(rig.refer()))
        );
    }
    let arms: Vec<(&str, &str, &Rig)> = rigs
        .iter()
        .flat_map(|(values, rig)| [("follow", *values, rig), ("refer", *values, rig)])
        .collect();
    for round in 0..8 {
        let mut order: Vec<usize> = (0..arms.len()).collect();
        order.rotate_left(round % arms.len());
        if round % 2 == 1 {
            order.reverse();
        }
        for i in order {
            let (kind, values, rig) = arms[i];
            let samples = match kind {
                "follow" => per_call(400, 200, || rig.follow()),
                _ => per_call(400, 200, || rig.refer()),
            };
            println!(
                "rebuild_cost round {round} {kind} {values}: {}",
                summary(samples)
            );
        }
    }
}

/// What working a line out costs beside filling one in, at dispatch and for a look-ahead of six
/// hits, in rounds as `rebuild_cost_probe`'s.
#[test]
#[ignore]
fn worked_cost_probe() {
    let texts = [
        ("constant", "/event 0.0 0.5 3000"),
        ("alone", "/event 0.0 {surface.opacity} 3000"),
        ("draws", "/event 0.0 {pick(0, 1)} 3000"),
    ];
    let rigs: Vec<(&str, LineRig)> = texts
        .into_iter()
        .chain(WORKED)
        .map(|(name, text)| (name, line_rig(text)))
        .collect();
    for (name, rig) in &rigs {
        println!(
            "worked_cost allocations {name}: rebuild {}, plan {}",
            allocations(|| drop(rig.rebuild())),
            allocations(|| drop(rig.plan()))
        );
    }
    for round in 0..8 {
        let mut order: Vec<usize> = (0..rigs.len()).collect();
        order.rotate_left(round % rigs.len());
        if round % 2 == 1 {
            order.reverse();
        }
        for i in order {
            let (name, rig) = &rigs[i];
            println!(
                "worked_cost round {round} rebuild {name}: {}",
                summary(per_call(400, 200, || rig.rebuild()))
            );
            println!(
                "worked_cost round {round} plan {name}: {}",
                summary(per_call(200, 20, || rig.plan()))
            );
        }
    }
}
