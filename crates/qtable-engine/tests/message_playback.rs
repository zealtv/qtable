//! Clip-owned messages share the hit timeline, routing and delivery path with Surface hits.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_engine::scheduler::{self, DueEvent, PlannedAction, Planner, SchedulerCommand};
use qtable_engine::sent::SentScope;
use qtable_engine::source::Source;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscPacket, OscType};
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const GROUP: TrackId = TrackId(100);
const OUT: TrackId = TrackId(201);

fn project() -> Project {
    let mut clip = Clip::new(ClipId(7), "Messages", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.lanes.push(Lane::Message(
        MessageLane::parse(
            MessageKey("m1".into()),
            "/cue -7 1.25 \"two words\" true false",
        )
        .unwrap(),
    ));
    clip.events = [0, 480]
        .into_iter()
        .map(|position| Event {
            position: BeatTime(position),
            definition: HitRef::Message(MessageKey("m1".into())),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    let mut track = Track::new(TRACK, "Track", 1).with_path("/track");
    track.route = Route::Group;
    track.group = Some(GROUP);
    track.slots[0].clip = Some(clip);
    let mut group = Track::new_group(GROUP, "Group", 1).with_path("/group");
    group.route = Route::single(OUT);
    Project {
        tracks: vec![group, track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000).with_path("/out")],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    }
}

fn clip_mut(project: &mut Project) -> &mut Clip {
    project[TRACK].slots[0].clip.as_mut().unwrap()
}

fn retype(project: &mut Project, text: &str) {
    clip_mut(project).lanes[0] =
        Lane::Message(MessageLane::parse(MessageKey("m1".into()), text).unwrap());
}

fn rig(project: Project) -> (Instant, InternalClock, Planner) {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(4)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    (start, clock, planner)
}

fn sends(events: &[DueEvent]) -> Vec<&DueEvent> {
    events
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
        .collect()
}

fn message(event: &DueEvent) -> &OscMessage {
    let PlannedAction::Send {
        packet: Some(OscPacket::Message(message)),
        follows: None,
        refers: None,
        switch: None,
        ..
    } = &event.action
    else {
        panic!(
            "a message hit needs a packet, no Target following and no Device On switch: {event:?}"
        );
    };
    message
}

fn arguments() -> Vec<OscType> {
    vec![
        OscType::Int(-7),
        OscType::Float(1.25),
        OscType::String("two words".into()),
        OscType::Bool(true),
        OscType::Bool(false),
    ]
}

#[test]
fn message_paths_compose_without_a_surface_and_preserve_types_or_bare_bangs() {
    for (text, address, args) in [
        (
            "/cue -7 1.25 \"two words\" true false",
            "/out/group/track/cue",
            arguments(),
        ),
        (
            "abs /cue -7 1.25 \"two words\" true false",
            "/cue",
            arguments(),
        ),
        ("/bang", "/out/group/track/bang", vec![]),
    ] {
        let mut project = project();
        retype(&mut project, text);
        // Resolve by clip-local key, even when another message precedes this lane.
        clip_mut(&mut project).lanes.insert(
            0,
            Lane::Message(MessageLane::parse(MessageKey("m2".into()), "abs /decoy 123").unwrap()),
        );
        let (start, clock, planner) = rig(project);
        let plan = planner.plan(&clock, start);
        assert_eq!(sends(&plan).len(), 2);
        for hit in sends(&plan) {
            assert_eq!(message(hit).addr, address);
            assert_eq!(message(hit).args, args);
        }
    }
}

#[test]
fn message_deadlines_include_track_delay_and_each_output_latency() {
    for delay in [-100.0, 75.0] {
        let mut project = project();
        project[TRACK].delay_ms = delay;
        project.outputs[0].delay_ms = 150.0;
        let second =
            Track::new_output(TrackId(202), "Second", "127.0.0.1", 9001).with_path("/other");
        project.outputs.push(second);
        project[GROUP].route = Route::Outputs(vec![OUT, TrackId(202)]);
        // Keep negative offsets away from the launch floor.
        for hit in &mut clip_mut(&mut project).events {
            hit.position.0 += 240;
        }
        let (start, clock, planner) = rig(project);
        let plan = planner.plan(&clock, start);
        assert_eq!(sends(&plan).len(), 4);
        for (output, prefix, latency) in [(OUT, "/out", 150.0), (TrackId(202), "/other", 0.0)] {
            let hits: Vec<_> = sends(&plan).into_iter().filter(|hit| {
                matches!(hit.action, PlannedAction::Send { output: id, .. } if id == output)
            }).collect();
            assert_eq!(hits.len(), 2);
            for (hit, musical_ms) in hits.iter().zip([125.0, 375.0]) {
                assert_eq!(message(hit).addr, format!("{prefix}/group/track/cue"));
                assert_eq!(
                    hit.at,
                    start + Duration::from_secs_f64((musical_ms + delay + latency) / 1000.0)
                );
            }
        }
    }
}

#[test]
fn quantised_stop_keeps_delayed_message_tails_and_excludes_boundary_hits() {
    for (delay, latency) in [(600.0, 0.0), (0.0, 600.0), (200.0, 400.0)] {
        let mut project = project();
        project[TRACK].delay_ms = delay;
        project.outputs[0].delay_ms = latency;
        clip_mut(&mut project).looping = true;
        let (start, clock, mut planner) = rig(project);
        planner
            .request_stop(TRACK, &clock, start + Duration::from_millis(100))
            .unwrap();
        let plan = planner.plan(&clock, start);
        let hits = sends(&plan);
        assert_eq!(hits.len(), 8);
        for (index, hit) in hits.iter().enumerate() {
            assert_eq!(message(hit).addr, "/out/group/track/cue");
            assert_eq!(
                hit.at,
                start + Duration::from_millis(600 + index as u64 * 250)
            );
        }
        for event in plan {
            planner.consume(&event);
        }
        assert!(
            planner
                .plan(&clock, start + Duration::from_secs(3))
                .is_empty()
        );
    }
}

#[test]
fn message_delivery_obeys_track_group_and_output_activators_and_solo() {
    let mut base = project();
    base.tracks.push(Track::new(TrackId(2), "Other", 1));
    for (strip, solo) in [
        (TRACK, false),
        (GROUP, false),
        (OUT, false),
        (TrackId(2), true),
    ] {
        let (start, clock, mut planner) = rig(base.clone());
        assert_eq!(
            message(sends(&planner.plan(&clock, start))[0]).args,
            arguments()
        );
        let mut muted = base.clone();
        if solo {
            muted[strip].mixer.solo = true;
        } else {
            muted[strip].mixer.active = false;
        }
        planner.update_project(muted, &clock, start).unwrap();
        assert!(
            sends(&planner.plan(&clock, start)).is_empty(),
            "strip {strip:?}, solo={solo}"
        );
        planner.update_project(base.clone(), &clock, start).unwrap();
        assert_eq!(
            message(sends(&planner.plan(&clock, start))[0]).args,
            arguments()
        );
    }
    for strip in [TRACK, GROUP] {
        let mut soloed = base.clone();
        soloed[strip].mixer.solo = true;
        let (start, clock, planner) = rig(soloed);
        assert_eq!(
            message(sends(&planner.plan(&clock, start))[0]).args,
            arguments()
        );
    }
}

#[test]
fn retyping_a_playing_message_changes_the_next_hit_without_replaying_consumed_hits() {
    let mut project = project();
    let original_hits = clip_mut(&mut project).events.clone();
    let (start, clock, mut planner) = rig(project.clone());
    let planned = planner.plan(&clock, start);
    let hits = sends(&planned);
    assert_eq!(message(hits[0]).args, arguments());
    planner.consume(hits[0]);
    retype(&mut project, "abs /new text 9.0");
    assert_eq!(clip_mut(&mut project).events, original_hits);
    planner
        .update_project(project, &clock, start + Duration::from_millis(50))
        .unwrap();
    let plan = planner.plan(&clock, start + Duration::from_millis(50));
    let hits = sends(&plan);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].at, start + Duration::from_millis(250));
    assert_eq!(message(hits[0]).addr, "/new");
    assert_eq!(
        message(hits[0]).args,
        [OscType::String("text".into()), OscType::Float(9.0)]
    );
}

#[test]
fn mixed_surface_and_message_hits_go_in_lane_order_and_device_off_leaves_messages_sending() {
    for on in [true, false] {
        let receiver = TestReceiver::bind().unwrap();
        let mut project = project();
        project.outputs[0].destination_mut().unwrap().port = receiver.addr().port();
        let target = project
            .hit(
                TRACK,
                BeatTime::ZERO,
                OscAddress::Relative("/target-hit".into()),
                vec![OscArgument::Int(42)],
            )
            .unwrap();
        project[TRACK].devices[0].active = on;
        project[TRACK].devices[0].surface_mut().unwrap().path = Path::new("/device").unwrap();
        let clip = clip_mut(&mut project);
        // Added around the message's hit, on its beat: the device's lane is above it, so both
        // its hits go first.
        clip.events.truncate(1);
        clip.events.insert(0, target.clone());
        clip.events.push(target);
        let mut engine = Engine::new(project).unwrap();
        let _watch = engine.watch_sent();
        engine
            .execute(Command::LaunchClip {
                track: TRACK,
                slot: 0,
            })
            .unwrap();
        let count = if on { 3 } else { 1 };
        let received = receiver
            .wait_for_messages(count, Duration::from_secs(3))
            .unwrap();
        let addresses: Vec<_> = received.iter().map(|(_, m)| m.addr.as_str()).collect();
        if on {
            assert_eq!(
                addresses,
                [
                    "/out/group/track/device/target-hit",
                    "/out/group/track/device/target-hit",
                    "/out/group/track/cue"
                ]
            );
            assert_eq!(received[0].1.args, [OscType::Int(42)]);
        } else {
            assert_eq!(addresses, ["/out/group/track/cue"]);
        }
        assert_eq!(received[count - 1].1.args, arguments());
        engine.execute(Command::Stop).unwrap();
        engine.poll_events();
        let logged = engine.sent_recent(&SentScope::All, 20);
        assert!(logged.iter().any(|m| m.address == "/out/group/track/cue"
            && m.source == Source::clip(TRACK, ClipId(7), 0)));
        assert!(
            receiver
                .wait_for_messages(1, Duration::from_millis(50))
                .is_err()
        );
    }
}

#[test]
fn retyping_rebuilds_a_workers_pending_message_packet() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project();
    project.outputs[0].destination_mut().unwrap().port = receiver.addr().port();
    // A long lookahead deliberately caches both hits before the edit arrives.
    let handle = scheduler::spawn(project.clone(), Duration::from_secs(1)).unwrap();
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    let first = receiver
        .wait_for_messages(1, Duration::from_secs(3))
        .unwrap();
    assert_eq!(first[0].1.addr, "/out/group/track/cue");
    retype(&mut project, "abs /changed 99");
    handle
        .send(SchedulerCommand::UpdateProject(project))
        .unwrap();
    let second = receiver
        .wait_for_messages(1, Duration::from_secs(3))
        .unwrap();
    assert_eq!(second[0].1.addr, "/changed");
    assert_eq!(second[0].1.args, [OscType::Int(99)]);
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(50))
            .is_err()
    );
}
