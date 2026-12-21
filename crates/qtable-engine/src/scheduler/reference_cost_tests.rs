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
use crate::edit::{self, DefinitionEdit, ProjectEdit, TargetEdit};
use crate::model::*;
use rosc::OscType;

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

/// One track whose Target sits at `/{box}` (`box` from 0 to 3) with a parameter `/opacity`
/// holding 0.75, and whose clip hits, on each of four beats, both the Target's event `/debug/id`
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
        ProjectEdit::EditTarget {
            device,
            edit: TargetEdit::AddVariable {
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
            .following_packet(&self.values, event, OUT, packet, parameter)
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
    // Stored: the value the Target holds. Driven, on the third beat of four: the envelope's 0.5.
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
