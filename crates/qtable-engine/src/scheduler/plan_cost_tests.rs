//! Cost probe for `plan()` on a realistic project.

use super::tests::project;
use super::*;
use crate::model::*;
use std::time::Instant;

/// 8 tracks x 16 clips x 32 events, a large project for the plan-cost check.
fn large_project() -> Project {
    let mut base = project(0.0, true);
    let template = base.tracks[0].slots[0].clip.clone().unwrap();
    let mut next_clip = 1;
    base.tracks = (1..=8)
        .map(|t| {
            let mut track =
                Track::new(TrackId(t), format!("track {t}"), 16).with_path(format!("/track{t}"));
            track.group = Some(TrackId(100));
            track.route = Route::Group;
            let events: Vec<Event> = (0..32)
                .map(|i| {
                    let path = OscAddress::Relative(format!("/event/{i}"));
                    let arguments = vec![OscArgument::Int(i as i32)];
                    track.hit(
                        &mut base.definitions,
                        BeatTime(i * 100),
                        path,
                        arguments,
                        || DeviceId(t),
                    )
                })
                .collect();
            let surface = track.devices[0].surface_mut().unwrap();
            surface.path = Path::new("/target").unwrap();
            for slot in &mut track.slots {
                let mut clip = template.clone();
                clip.id = ClipId(next_clip);
                next_clip += 1;
                clip.end = BeatTime(3840);
                clip.loop_end = BeatTime(3840);
                clip.events = events.clone();
                slot.clip = Some(clip);
            }
            track
        })
        .collect();
    let mut group = Track::new_group(TrackId(100), "group", 16).with_path("/group");
    group.route = Route::single(TrackId(201));
    base.tracks.insert(0, group);
    // The template's own Surface went with its track.
    base.remove_unused_definitions();
    base.outputs[0].path = Path::new("/out").unwrap();
    base.scenes = (1..=16)
        .map(|i| Scene {
            id: SceneId(i),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        })
        .collect();
    base
}

/// Median and maximum of `samples`, sorted in place.
fn median_max(samples: &mut [f64]) -> (f64, f64) {
    samples.sort_by(f64::total_cmp);
    (samples[samples.len() / 2], samples[samples.len() - 1])
}

#[test]
fn plan_cost_probe_composes_relative_surface_and_group_paths() {
    let project = large_project();
    let tracks: Vec<_> = project.tracks.iter().filter(|t| !t.is_group()).collect();
    assert_eq!(tracks.len(), 8);
    assert!(tracks.iter().all(|t| t.slots.len() == 16));
    assert!(tracks.iter().all(|t| {
        t.slots
            .iter()
            .all(|s| s.clip.as_ref().is_some_and(|c| c.events.len() == 32))
    }));
    let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        planner
            .launch_at(TrackId(track), 0, BeatTime::ZERO)
            .unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let planned = planner.plan(&clock, start);
    assert_eq!(planned.len(), 8);
    for (index, event) in planned.iter().enumerate() {
        let PlannedAction::Send {
            packet: Some(OscPacket::Message(message)),
            ..
        } = &event.action
        else {
            panic!("expected a packet from each voice");
        };
        assert_eq!(
            message.addr,
            format!("/out/group/track{}/target/event/0", index + 1)
        );
    }
}

/// Median microseconds per idle `plan()` call, printed for reference.
#[test]
fn idle_plan_cost_on_128_clips() {
    let planner = Planner::new(large_project(), Duration::from_millis(12)).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut samples: Vec<f64> = (0..400)
        .map(|_| {
            let t = Instant::now();
            let planned = planner.plan(&clock, start);
            let us = t.elapsed().as_secs_f64() * 1e6;
            assert!(planned.is_empty());
            us
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    let (median, max) = (samples[samples.len() / 2], samples[samples.len() - 1]);
    println!("plan_cost idle 128x32: median {median:.1} us, max {max:.1} us");
    if !cfg!(debug_assertions) {
        assert!(median < 50.0, "idle plan() median {median:.1} us");
    }
}

/// Median microseconds per `plan()` while one clip plays on each of the 8 tracks.
#[test]
fn playing_plan_cost_on_128_clips() {
    let mut planner = Planner::new(large_project(), Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        planner.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut samples: Vec<f64> = (0..400)
        .map(|_| {
            let t = Instant::now();
            let planned = planner.plan(&clock, start);
            let us = t.elapsed().as_secs_f64() * 1e6;
            assert!(planned.len() >= 8, "planned {}", planned.len());
            us
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    let (median, max) = (samples[samples.len() / 2], samples[samples.len() - 1]);
    println!("plan_cost playing 8 voices: median {median:.1} us, max {max:.1} us");
    if !cfg!(debug_assertions) {
        assert!(median < 250.0, "playing plan() median {median:.1} us");
    }
}

/// Same shape with every track at the most negative legal delay: the lookahead
/// grows to 1 s, so the window holds about 8 x 8 events.
#[test]
fn negative_delay_plan_cost_on_128_clips() {
    let mut project = large_project();
    for track in project.tracks.iter_mut().filter(|t| !t.is_group()) {
        track.delay_ms = -1000.0;
    }
    let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        planner.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planned_len = 0;
    let mut samples: Vec<f64> = (0..100)
        .map(|_| {
            let t = Instant::now();
            let planned = planner.plan(&clock, start);
            let us = t.elapsed().as_secs_f64() * 1e6;
            planned_len = planned.len();
            us
        })
        .collect();
    let (median, max) = median_max(&mut samples);
    println!(
        "plan_cost -1000 ms, 8 voices ({planned_len} events): median {median:.1} us, max {max:.1} us"
    );
    assert!(planned_len >= 8 * 8, "planned {planned_len}");
}

/// A 60 s stall with 8 voices looping 32-event clips leaves about 7700 missed
/// sends. Time the catch-up the way the worker does it: skip, then plan.
#[test]
fn backlog_plan_cost_on_128_clips() {
    backlog_plan_cost(large_project(), "8 voices");
}

/// The same with Device On on a lane in every clip: each missed hit is asked for its own switch.
#[test]
fn backlog_plan_cost_with_every_switch_on_a_lane() {
    let mut project = large_project();
    for track in project.tracks.iter_mut().filter(|t| !t.devices.is_empty()) {
        let device = track.devices[0].id;
        for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
            clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                region: None,
                target: ArgumentRef {
                    device: DeviceRef::Chain(device),
                    parameter: ParameterKey(DEVICE_ON.into()),
                    field: FieldKey(DEVICE_ON_FIELD.into()),
                },
                points: vec![Breakpoint::new(BeatTime(0), 1.0)],
            }));
        }
    }
    backlog_plan_cost(project, "8 voices, switches on lanes");
}

fn backlog_plan_cost(project: Project, what: &str) {
    let mut base = Planner::new(project, Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        base.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut values = values::Values::default();
    values.sync(&base, &clock, start);
    let now = start + Duration::from_secs(60);
    let (mut planned_len, mut skipped) = (0, 0);
    let mut samples: Vec<f64> = (0..20)
        .map(|_| {
            let mut planner = base.clone();
            let t = Instant::now();
            skipped = planner.skip_stale_sends(&clock, now, Duration::from_millis(50), &values);
            let planned = planner.plan(&clock, now);
            let us = t.elapsed().as_secs_f64() * 1e6;
            planned_len = planned.len();
            us
        })
        .collect();
    let (median, max) = median_max(&mut samples);
    println!(
        "plan_cost backlog 60 s, {what} (skipped {skipped}, planned {planned_len}): median {median:.1} us, max {max:.1} us"
    );
    assert!(skipped > 7000, "skipped {skipped}");
    assert!(planned_len < 20, "planned {planned_len}");
}

/// The worker runs the skip before every plan, so it must cost little when
/// nothing is stale.
#[test]
fn skip_cost_with_nothing_stale() {
    let mut planner = Planner::new(large_project(), Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        planner.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut samples: Vec<f64> = (0..400)
        .map(|_| {
            let t = Instant::now();
            let skipped = planner.skip_stale_sends(
                &clock,
                start,
                Duration::from_millis(50),
                &Default::default(),
            );
            let us = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(skipped, 0);
            us
        })
        .collect();
    let (median, max) = median_max(&mut samples);
    println!("plan_cost skip, nothing stale: median {median:.1} us, max {max:.1} us");
}

/// One looping 32-event clip fanned out to `outputs` outputs.
fn fanout_project(outputs: u64) -> Project {
    let mut project = large_project();
    project
        .tracks
        .retain(|t| t.is_group() || t.id == TrackId(1));
    project.remove_unused_definitions();
    project.outputs = (1..=outputs)
        .map(|i| {
            let (host, port) = {
                let d = project.outputs[0].destination().unwrap();
                (d.host.clone(), d.port)
            };
            Track::new_output(TrackId(200 + i), format!("output {i}"), host, port)
                .with_path(format!("/out{i}"))
        })
        .collect();
    project.track_mut(TrackId(100)).unwrap().route =
        Route::Outputs((1..=outputs).map(|i| TrackId(200 + i)).collect());
    project
}

/// Median microseconds per planned send, with a window of about 1 s, as the
/// number of outputs on one track grows. Printed for reference.
#[test]
fn fanout_plan_cost_scales_with_outputs() {
    let mut per_send = Vec::new();
    for outputs in [1, 8, 32] {
        let mut planner =
            Planner::new(fanout_project(outputs), Duration::from_millis(1000)).unwrap();
        planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planned_len = 0;
        let mut samples: Vec<f64> = (0..50)
            .map(|_| {
                let t = Instant::now();
                let planned = planner.plan(&clock, start);
                let us = t.elapsed().as_secs_f64() * 1e6;
                planned_len = planned.len();
                us / planned.len().max(1) as f64
            })
            .collect();
        let (median, max) = median_max(&mut samples);
        println!(
            "plan_cost fanout {outputs} outputs ({planned_len} sends): median {median:.2} us/send, max {max:.2} us/send"
        );
        assert!(planned_len >= outputs as usize, "planned {planned_len}");
        per_send.push(median);
    }
    if !cfg!(debug_assertions) {
        // Linear in outputs would keep this near 1; quadratic gave about 4x at 8 outputs.
        assert!(
            per_send[2] < per_send[0] * 8.0,
            "per-send cost {per_send:?}"
        );
    }
}

/// `fanout_project` with the clip's 32 hits on four of its own message lanes, lane `k` typed as
/// `text(k)`.
fn message_project(outputs: u64, text: impl Fn(usize) -> String) -> Project {
    let mut project = fanout_project(outputs);
    let track = project.track_mut(TrackId(1)).unwrap();
    for slot in &mut track.slots {
        let clip = slot.clip.as_mut().unwrap();
        clip.lanes = (0..4)
            .map(|k| {
                Lane::Message(MessageLane::parse(MessageKey(format!("m{k}")), &text(k)).unwrap())
            })
            .collect();
        clip.events = (0..32)
            .map(|i| Event {
                position: BeatTime(i * 100),
                definition: HitRef::Message(MessageKey(format!("m{}", i % 4))),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            })
            .collect();
    }
    project.validate().unwrap();
    project
}

/// `fanout_plan_cost_scales_with_outputs` over message lanes: median microseconds per send.
fn message_plan_cost(kind: &str, text: impl Fn(usize) -> String) {
    for outputs in [1, 8] {
        let mut planner =
            Planner::new(message_project(outputs, &text), Duration::from_millis(1000)).unwrap();
        planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planned_len = 0;
        let mut samples: Vec<f64> = (0..200)
            .map(|_| {
                let t = Instant::now();
                let planned = planner.plan(&clock, start);
                let us = t.elapsed().as_secs_f64() * 1e6;
                planned_len = planned.len();
                us / planned.len().max(1) as f64
            })
            .collect();
        let (median, max) = median_max(&mut samples);
        println!(
            "plan_cost messages {kind} {outputs} outputs ({planned_len} sends): median {median:.2} us/send, max {max:.2} us/send"
        );
        assert!(planned_len >= outputs as usize, "planned {planned_len}");
    }
}

/// Constant message lanes, as format 24 had them: their sends cost what they did before
/// expressions (measured in a paired run). Printed for reference.
#[test]
fn constant_message_plan_cost() {
    message_plan_cost("constant", |k| format!("/event/{k} {k} 0.5 \"name\""));
}

/// Lanes that draw an address part and two arguments at each send. Printed for reference.
#[test]
fn expression_message_plan_cost() {
    message_plan_cost("expressions", |k| {
        format!("/event/{{pick(0..48)}}/{k} {{rand(0, 127)}} {{rand(0.2, 0.8)}} \"name\"")
    });
}

/// `message_project` with a parameter `/opacity` (key `opacity`, holding its default) on the
/// track's Surface, the four lanes typed `/event/{k} 0.0 <argument> 3000`: a plain value, a
/// reference to `opacity`, or one to a key the Surface doesn't have.
fn reference_project(outputs: u64, argument: &str) -> Project {
    let mut project = message_project(outputs, |k| format!("/event/{k} 0.0 {argument} 3000"));
    let definition = project.track(TrackId(1)).unwrap().devices[0]
        .definition_id()
        .unwrap();
    crate::edit::apply(
        &mut project,
        crate::edit::ProjectEdit::EditDefinition {
            definition,
            edit: crate::edit::DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/opacity".into()),
                name: String::new(),
            },
        },
    )
    .unwrap();
    project
}

/// A referring lane's and a dangling lane's sends against a plain lane's, the same hits and
/// outputs, each the best median of three turns: the plan of a lane that reads a Surface value
/// costs about what a plain lane's does (the review of 2026-12-21 asked for the measurement).
/// Printed for reference.
#[test]
fn reference_plan_cost() {
    for outputs in [1, 8] {
        let lanes = ["0.5", "{target.opacity}", "{target.gone}"];
        let mut best = [f64::MAX; 3];
        let mut sends = [0; 3];
        for _ in 0..3 {
            for (i, argument) in lanes.iter().enumerate() {
                let (median, _, planned) = per_send(reference_project(outputs, argument));
                best[i] = best[i].min(median);
                sends[i] = planned;
            }
        }
        let [plain, reading, dangling] = best;
        // What one plan allocates, which no load changes.
        let allocated = lanes.map(|argument| {
            let mut planner = Planner::new(
                reference_project(outputs, argument),
                Duration::from_millis(1000),
            )
            .unwrap();
            planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
            let start = Instant::now();
            let mut clock = InternalClock::default();
            clock.play(start);
            let _ = planner.plan(&clock, start);
            allocations(|| drop(planner.plan(&clock, start)))
        });
        println!(
            "plan_cost references {outputs} outputs: allocations per plan, plain {}, referring {}, \
             dangling {}",
            allocated[0], allocated[1], allocated[2]
        );
        println!(
            "plan_cost references {outputs} outputs ({} sends): plain {plain:.2} us/send, \
             referring {reading:.2} us/send ({:.2}x), dangling {dangling:.2} us/send ({:.2}x)",
            sends[0],
            reading / plain,
            dangling / plain
        );
        assert_eq!(sends, [sends[0]; 3], "every lane plans the same sends");
        assert!(sends[0] >= 20 * outputs as usize, "planned {}", sends[0]);
        if !cfg!(debug_assertions) {
            // The margin over the 1.5x the review set leaves room for a busy machine.
            assert!(
                reading < plain * 2.0 && dangling < plain * 2.0,
                "plain {plain:.2}, referring {reading:.2}, dangling {dangling:.2} us/send"
            );
        }
    }
}

/// What planning the clip's first hit allocates, and how often it works out what the hit draws
/// from.
fn first_hit_cost(project: Project) -> (usize, usize) {
    let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let voice = &planner.voices[0];
    super::packets::DRAWS.set(0);
    let allocated = allocations(|| {
        let event = planner.next_packet(voice, &clock).unwrap();
        assert!(
            matches!(
                event.action,
                PlannedAction::Send {
                    packet: Some(_),
                    ..
                }
            ),
            "{event:?}"
        );
    });
    (allocated, super::packets::DRAWS.get())
}

/// What building the packet of the clip's first hit allocates, with no planner round it: its one
/// message, its address through the first output, and the packet.
fn first_packet_cost(project: &Project) -> usize {
    let track = project.track(TrackId(1)).unwrap();
    let clip = track.clip(0).unwrap();
    let event = &clip.events[0];
    let output = project.routed_outputs(track.id).next().unwrap().id;
    let draw = || -> Draw { panic!("a constant hit draws nothing") };
    allocations(|| {
        let message = track
            .hit_message(
                &project.definitions,
                clip,
                &event.definition,
                &event.variables,
                draw,
                &no_references,
            )
            .unwrap();
        let address = project
            .resolve_event_address(track.id, output, &message.piece)
            .unwrap();
        let packet = crate::sender::hit_packet(
            &message,
            &event.arguments,
            &address,
            draw,
            &no_references,
            &std::cell::Cell::new(None),
        );
        assert!(packet.is_some());
    })
}

/// A hit that draws nothing and reads nothing plans its packet and nothing else: no draw, no list
/// of lines, no name for a report.
#[test]
fn a_constant_hits_plan_allocates_only_its_packet() {
    for (kind, project) in [
        (
            "lane",
            message_project(1, |k| format!("/event/{k} {k} 0.5")),
        ),
        ("Surface", fanout_project(1)),
        ("own kind", own_kind_project(1)),
    ] {
        let packet = first_packet_cost(&project);
        assert_eq!(first_hit_cost(project), (packet, 0), "{kind}");
    }
}

/// A hit with a chance, an expression in its address and two among its arguments works out what
/// they draw from once.
#[test]
fn a_hits_draw_is_worked_out_once() {
    let mut project = message_project(1, |k| {
        format!("/event/{{pick(0..48)}}/{k} {{rand(0, 1.0)}} {{hit.n}}\n/b {{set.beat}}")
    });
    for slot in &mut project.track_mut(TrackId(1)).unwrap().slots {
        for event in &mut slot.clip.as_mut().unwrap().events {
            event.chance = Chance::new(99).unwrap();
        }
    }
    assert_eq!(first_hit_cost(project).1, 1);
}

/// A hit that reads a Surface value builds no report of a skip that may never come: planning one
/// in a clip with no name, whose report would spell the whole block, allocates as much as in a
/// named one.
#[test]
fn a_referring_hits_plan_builds_no_report() {
    let cost = |name: &str| {
        let mut project = reference_project(1, "{surface.opacity}");
        for slot in &mut project.track_mut(TrackId(1)).unwrap().slots {
            slot.clip.as_mut().unwrap().name = name.into();
        }
        first_hit_cost(project).0
    };
    assert_eq!(cost(""), cost("A clip"));
}

/// `fanout_project` with the clip's 32 hits moved from its Surface's events to a Probe holding 128
/// events of its own (`/event/000` to `/event/127`, each with one Int), the hits on every fourth one,
/// so a send looks its event up among 128 as a 128-row Triggers device's will.
fn own_kind_project(outputs: u64) -> Project {
    let mut project = fanout_project(outputs);
    let track = project.track_mut(TrackId(1)).unwrap();
    let probe = probe_id(TrackId(1));
    track.devices.push(Device::new(
        probe,
        DeviceKind::Probe(ProbeDevice {
            events: (0..128)
                .map(|i| {
                    ProbeEvent::new(
                        &format!("e{i}"),
                        OscAddress::Relative(format!("/event/{i:03}")),
                        vec![OscArgument::Int(i)],
                    )
                })
                .collect(),
            ..ProbeDevice::default()
        }),
    ));
    for slot in &mut track.slots {
        let clip = slot.clip.as_mut().unwrap();
        clip.lanes.clear();
        for (i, event) in clip.events.iter_mut().enumerate() {
            event.definition = HitRef::Event(EventRef {
                device: probe,
                key: EntryKey(format!("e{}", i * 4 + 3)),
            });
            event.arguments.clear();
        }
    }
    project.validate().unwrap();
    project
}

/// Median microseconds per planned send of `project` over a window of about 1 s.
fn per_send(project: Project) -> (f64, f64, usize) {
    let mut planner = Planner::new(project, Duration::from_millis(1000)).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planned_len = 0;
    let mut samples: Vec<f64> = (0..200)
        .map(|_| {
            let t = Instant::now();
            let planned = planner.plan(&clock, start);
            let us = t.elapsed().as_secs_f64() * 1e6;
            planned_len = planned.len();
            us / planned.len().max(1) as f64
        })
        .collect();
    let (median, max) = median_max(&mut samples);
    (median, max, planned_len)
}

/// An own kind's hits against a Surface's, the same 32 hits and outputs, measured in turn: a send
/// of an event among 128 that its device keeps itself costs what a Surface's does. Printed for
/// reference.
#[test]
fn own_kind_plan_cost() {
    for outputs in [1, 8, 32] {
        let (surface, _, surface_sends) = per_send(fanout_project(outputs));
        let (own, own_max, own_sends) = per_send(own_kind_project(outputs));
        println!(
            "plan_cost own kind {outputs} outputs ({own_sends} sends): median {own:.2} us/send, max {own_max:.2} us/send; Surface {surface:.2} us/send"
        );
        assert_eq!(own_sends, surface_sends);
        assert!(own_sends >= outputs as usize, "planned {own_sends}");
    }
}

/// A send of an own kind's event looks it up by its key: the lookup builds nothing, and what the
/// send asks of the owner allocates no more for its 128th event than for its first.
#[test]
fn an_own_kinds_send_looks_its_event_up_without_listing_the_others() {
    let project = own_kind_project(1);
    let track = project.track(TrackId(1)).unwrap();
    let device = track.device(probe_id(TrackId(1))).unwrap();
    let host = DeviceHost::new(device, &project.definitions);
    let pins = PathValues::default();
    let costs: Vec<[usize; 2]> = ["e0", "e127"]
        .iter()
        .map(|key| {
            let key = EntryKey((*key).into());
            let reference = EventRef {
                device: device.id,
                key: key.clone(),
            };
            [
                allocations(|| assert!(host.event(&key).is_some())),
                allocations(|| {
                    assert!(
                        track
                            .event_message(
                                &project.definitions,
                                &reference,
                                &pins,
                                crate::model::Draw::default,
                                &no_references
                            )
                            .is_some()
                    )
                }),
            ]
        })
        .collect();
    assert_eq!(costs[0][0], 0, "the lookup builds nothing");
    assert_eq!(costs[0], costs[1], "first and last cost the same");
}

/// A busy clip of 512 hits, 7 ticks apart, that each draw from a shuffle: all on one message lane
/// typed `/fire {shuffle(0..15)} {k}`, or (`on_row`) all on the last row of a Triggers device of
/// 128 rows holding the same message, the others plain. A send of either counts its sender's hits
/// before it, which is the shuffle's round and place.
fn shuffle_project(outputs: u64, on_row: bool) -> Project {
    let mut project = fanout_project(outputs);
    let list = DeviceId(900);
    let fire = "/fire {shuffle(0..15)} 7";
    let track = project.track_mut(TrackId(1)).unwrap();
    if on_row {
        let entries = (0..MAX_TRIGGER_ROWS)
            .map(|i| {
                let text = if i + 1 == MAX_TRIGGER_ROWS {
                    fire.to_owned()
                } else {
                    format!("/plain/{i} 1")
                };
                TriggerRow::parse(EntryKey(format!("t{i}")), "", &text).unwrap()
            })
            .collect();
        track.devices.push(Device::new(
            list,
            DeviceKind::Triggers(TriggersDevice {
                path: Path::default(),
                entries,
            }),
        ));
    }
    let hit = if on_row {
        HitRef::Event(EventRef {
            device: list,
            key: EntryKey(format!("t{}", MAX_TRIGGER_ROWS - 1)),
        })
    } else {
        HitRef::Message(MessageKey("m0".into()))
    };
    for slot in &mut track.slots {
        let clip = slot.clip.as_mut().unwrap();
        clip.lanes = if on_row {
            Vec::new()
        } else {
            vec![Lane::Message(
                MessageLane::parse(MessageKey("m0".into()), fire).unwrap(),
            )]
        };
        clip.events = (0..512)
            .map(|i| Event {
                position: BeatTime(i * 7),
                definition: hit.clone(),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            })
            .collect();
    }
    project.validate().unwrap();
    project
}

/// A shuffling Triggers row's sends against a shuffling message lane's, the same busy pattern and
/// outputs, measured in turn: a row counts its hits from an order the voice built at launch, as a
/// lane does, so its send costs what the lane's does. Printed for reference.
#[test]
fn shuffling_row_plan_cost() {
    for outputs in [1, 8] {
        let (lane, lane_max, lane_sends) = per_send(shuffle_project(outputs, false));
        let (row, row_max, row_sends) = per_send(shuffle_project(outputs, true));
        println!(
            "plan_cost shuffling row {outputs} outputs ({row_sends} sends): median {row:.2} us/send, max {row_max:.2} us/send; lane {lane:.2} us/send, max {lane_max:.2} us/send"
        );
        assert_eq!(row_sends, lane_sends);
        assert!(row_sends >= 100 * outputs as usize, "planned {row_sends}");
        if !cfg!(debug_assertions) {
            // Counting from the clip at each send cost about 4x the lane at 512 hits; the margin
            // leaves room for a busy machine.
            assert!(
                row < lane * 2.0,
                "row {row:.2} us/send, lane {lane:.2} us/send"
            );
        }
    }
}

/// A shuffling row's send counts from the voice's order: what it asks allocates no more for the
/// 500th hit of a busy clip than for the first, and a lane's the same.
#[test]
fn a_shuffling_rows_send_counts_without_gathering_its_hits() {
    for on_row in [false, true] {
        let mut planner =
            Planner::new(shuffle_project(1, on_row), Duration::from_millis(1000)).unwrap();
        planner.launch_at(TrackId(1), 0, BeatTime(0)).unwrap();
        let voice = &planner.voices[0];
        let clip = planner.project.clip(TrackId(1), 0).unwrap();
        let timeline = voice.timeline(clip);
        let hits = voice
            .lane_order(&clip.events[0].definition)
            .expect("the sender counts its hits");
        assert_eq!(hits.len(), 512);
        let counts: Vec<_> = [0, 500]
            .iter()
            .map(|&k| {
                let beat = clip.events[k].position;
                let mut count = 0;
                let allocated = allocations(|| {
                    count = voice
                        .lane_order(&clip.events[k].definition)
                        .map_or(0, |hits| timeline.dispatched_events(clip, hits, beat));
                });
                (count, allocated)
            })
            .collect();
        assert_eq!(counts, [(0, 0), (500, 0)], "on a row: {on_row}");
    }
}

/// Deterministic frame-wake planning cost: 256 drivers, one output, dense Draw Mode data.
/// No wall-clock measurement (the worker shares the machine with another build).
#[test]
fn dense_envelope_frame_wake_plan_cost() {
    use super::automation::Automation;
    for count in [256, 4096] {
        for shape in ["ramp", "flat", "long-flat"] {
            let mut project = project(0.0, true);
            project.outputs[0].id = TrackId(1000);
            let mut template = project.tracks[0].clone();
            template.route = Route::single(TrackId(1000));
            template.devices.clear();
            template.slots[1].clip = None;
            project.tracks = (1..=256)
                .map(|id| {
                    let mut track = template.clone();
                    track.id = TrackId(id);
                    let mut track = track.with_probe();
                    let clip = track.slots[0].clip.as_mut().unwrap();
                    clip.id = ClipId(id);
                    clip.events.clear();
                    clip.end = BeatTime(count * 2);
                    clip.loop_end = BeatTime(count * 2);
                    clip.lanes = vec![Lane::Envelope(AutomationEnvelope {
                        region: None,
                        target: ArgumentRef::probe_level(TrackId(id)),
                        points: (0..count)
                            .map(|i| {
                                Breakpoint::new(
                                    BeatTime(i * 2),
                                    match shape {
                                        "flat" => 0.0,
                                        "long-flat" => f64::from(i == count - 1),
                                        _ => (i % 2) as f64,
                                    },
                                )
                            })
                            .collect(),
                    })];
                    track
                })
                .collect();
            project.remove_unused_definitions();
            let mut planner = Planner::new(project, Duration::ZERO).unwrap();
            for id in 1..=256 {
                planner.launch_at(TrackId(id), 0, BeatTime::ZERO).unwrap();
            }
            let now = Instant::now();
            let mut clock = InternalClock::default();
            clock.play(now);
            let mut automation = Automation::default();
            automation.sync(&planner, &clock, now);
            let at = clock.instant_at(BeatTime(count)).unwrap();
            Automation::take_wake_search_cost();
            for id in 1..=256 {
                let target = ParameterRef {
                    track: TrackId(id),
                    device: DeviceRef::Chain(probe_id(TrackId(id))),
                    key: ParameterKey("level".into()),
                };
                let wake = automation.next_frame(&target, at, 0.0);
                if shape == "flat" {
                    assert_eq!(wake, None);
                } else if shape == "ramp" {
                    assert_eq!(wake, Some(at));
                } else {
                    assert_eq!(wake, clock.instant_at(BeatTime((count - 2) * 2)));
                }
            }
            let [comparisons, pairs] = Automation::take_wake_search_cost();
            let old_visits = 256 * 2 * (count - 1);
            println!(
                "plan_cost frame wake 256 drivers x {count} points ({shape}), one output: old {old_visits} pair visits; indexed {comparisons} search comparisons + {pairs} candidate pairs"
            );
            let log_bound = (count as usize).ilog2() as usize + 1;
            assert!(comparisons <= 256 * 2 * log_bound);
            assert!(pairs <= 256 * 2);
            if shape == "flat" {
                assert_eq!([comparisons, pairs], [0, 0]);
            }
        }
    }
}

// Count only the calling test thread, so concurrent tests cannot contaminate the probe.
struct CountingAllocator;
thread_local! {
    static ALLOCATIONS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}
fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(n) = count.get() {
            count.set(Some(n + 1));
        }
    });
}
#[global_allocator]
static TEST_ALLOCATOR: CountingAllocator = CountingAllocator;
unsafe impl std::alloc::GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        count_allocation();
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        count_allocation();
        unsafe { std::alloc::System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        count_allocation();
        unsafe { std::alloc::System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}
pub(crate) fn allocations(f: impl FnOnce()) -> usize {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ALLOCATIONS.with(|count| count.set(None));
        }
    }
    ALLOCATIONS.with(|count| assert!(count.replace(Some(0)).is_none()));
    let _reset = Reset;
    f();
    ALLOCATIONS.with(|count| count.get().unwrap())
}

/// Median microseconds per pass's `settle` and `plan()` with 8 voices playing: with no change to
/// come, with only a tempo change waiting in the clock, and with a whole scene waiting for its
/// beat, tempo and clips. The three take turns, so whatever slows the Mac slows them alike.
/// Printed for reference.
#[test]
fn plan_cost_while_a_scene_change_waits() {
    let mut project = large_project();
    project.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(8));
    project.scenes[1].tempo = Some(Tempo::new(126.0).unwrap());
    let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
    for track in 1..=8 {
        planner.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
    }
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let now = start + Duration::from_millis(1);
    let (mut queued, mut later) = (planner.clone(), clock.clone());
    queued.launch_scene(SceneId(2), &mut later, now).unwrap();
    let change = later.pending_change().unwrap();
    assert_eq!(change.beat, BeatTime(32 * 960));
    let mut changing = clock.clone();
    changing.schedule(change);
    let mut cases = [
        ("no change to come", planner.clone(), clock, vec![]),
        ("a tempo waits", planner, changing, vec![]),
        ("a scene waits", queued, later, vec![]),
    ];
    let turns = if cfg!(debug_assertions) { 30 } else { 5000 };
    for turn in 0..turns {
        for n in 0..cases.len() {
            let (_, planner, clock, samples) = &mut cases[(turn + n) % 3];
            let t = Instant::now();
            let settled = planner.settle(clock, now);
            let planned = planner.plan(clock, now);
            samples.push(t.elapsed().as_secs_f64() * 1e6);
            assert!(!settled);
            assert_eq!(planned.len(), 8);
        }
    }
    for (what, _, _, samples) in &mut cases {
        let (median, _) = median_max(samples);
        let at = |part: f64| samples[(part * samples.len() as f64) as usize];
        println!(
            "plan_cost {what}: median {median:.2} us, 10th {:.2}, 90th {:.2}, of {turns}",
            at(0.1),
            at(0.9)
        );
    }
}

/// Median microseconds per `plan()` with a clip on each of 8 tracks that launches itself again every
/// 1/16, by how early the tracks send. A follow action is carried out as far ahead as its track sends, so
/// at 1000 ms eight clips a track wait their turn. Printed for reference.
#[test]
fn chain_plan_cost_by_lead() {
    for early in [0.0, 100.0, 1000.0] {
        let mut project = large_project();
        for track in project.tracks.iter_mut().filter(|t| !t.is_group()) {
            track.delay_ms = -early;
            let clip = track.slots[0].clip.as_mut().unwrap();
            (clip.end, clip.loop_end) = (BeatTime(240), BeatTime(240));
            clip.events.truncate(3);
            clip.follow_actions.actions.enabled = true;
            clip.follow_actions.actions.action_a = FollowAction::PlayAgain;
            clip.follow_actions.linked = true;
        }
        let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
        for track in 1..=8 {
            planner.launch_at(TrackId(track), 0, BeatTime(0)).unwrap();
        }
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let (mut samples, mut voices, mut planned_len) = (Vec::new(), 0, 0);
        // Some seconds of playback, planned as the worker does: once nothing planned is left.
        let mut now = start;
        while now < start + Duration::from_secs(if cfg!(debug_assertions) { 2 } else { 20 }) {
            let t = Instant::now();
            let planned = planner.plan(&clock, now);
            samples.push(t.elapsed().as_secs_f64() * 1e6);
            planned_len = planned_len.max(planned.len());
            for event in &planned {
                now = now.max(event.at);
                planner.consume(event);
                voices = voices.max(planner.voices.len());
            }
            now += Duration::from_millis(1);
        }
        let (median, max) = median_max(&mut samples);
        println!(
            "plan_cost chains, {early} ms early ({voices} voices, {planned_len} events): median {median:.1} us, max {max:.1} us"
        );
        assert!(voices <= 8 * (early as usize / 125 + 3), "{voices} voices");
    }
}
