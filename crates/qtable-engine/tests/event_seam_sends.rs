//! The event seam's send half: one answer to "what does this hit send" (`Track::hit_message`)
//! serves the planner, the fire queue, prune and dispatch for every owner, a device's event or a
//! clip's own message lane. The test-only Probe, with `ping` set, owns one fixed-message event,
//! Ping (`/probe/ping 1`), and keeps no Surface: these tests show it plays from a clip and fires
//! by hand through the route's paths, track delay, output latency and Device On.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner};
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscPacket, OscType};
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const GROUP: TrackId = TrackId(100);
const OUT: TrackId = TrackId(201);
const OTHER: TrackId = TrackId(202);
const PROBE: DeviceId = DeviceId(5);
const BEAT: u64 = TICKS_PER_BEAT;

fn ping() -> EventRef {
    EventRef {
        device: PROBE,
        key: EntryKey(PROBE_PING.into()),
    }
}

fn ping_hit(position: u64) -> Event {
    Event {
        position: BeatTime(position),
        definition: ping().into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// At 480 BPM (a beat is 125 ms): a track "/track" holding a Probe that answers Ping, in a group
/// "/group" routed to two outputs on `port`, "/out" and "/other". Slot 0 holds an unlooped clip
/// of `beats` beats with a Ping in the middle of each.
fn set(port: u16, beats: u64) -> Project {
    let mut clip = Clip::new(
        ClipId(1),
        "Pings",
        BeatTime(beats * BEAT),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.looping = false;
    clip.events = (0..beats)
        .map(|beat| ping_hit(beat * BEAT + BEAT / 2))
        .collect();
    let mut track = Track::new(TRACK, "Track", 1).with_path("/track");
    track.route = Route::Group;
    track.group = Some(GROUP);
    track.devices.push(Device::new(
        PROBE,
        DeviceKind::Probe(ProbeDevice {
            ping: true,
            ..ProbeDevice::default()
        }),
    ));
    track.slots[0].clip = Some(clip);
    let mut group = Track::new_group(GROUP, "Group", 1).with_path("/group");
    group.route = Route::Outputs(vec![OUT, OTHER]);
    let project = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        tracks: vec![group, track],
        outputs: vec![
            Track::new_output(OUT, "Out", "127.0.0.1", port).with_path("/out"),
            Track::new_output(OTHER, "Other", "127.0.0.1", port).with_path("/other"),
        ],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

fn sends(events: &[DueEvent]) -> Vec<&DueEvent> {
    events
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
        .collect()
}

#[test]
fn the_probe_answers_what_its_hit_sends_and_a_message_lane_answers_with_no_device() {
    let mut p = set(9000, 1);
    let track = &p[TRACK];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let send = track
        .hit_message(
            &p.definitions,
            clip,
            &ping().into(),
            &NO_PINS,
            Draw::default,
            &no_references,
        )
        .unwrap();
    assert_eq!(*send.piece, OscAddress::Relative("/probe/ping".into()));
    assert_eq!(
        *send
            .arguments(&[], &Draw::default(), &no_references)
            .unwrap(),
        [OscArgument::Int(1)]
    );
    assert_eq!(send.switch, Some(PROBE));
    assert!(send.follows.is_none());
    // A missing key, or the Probe with Ping off, sends nothing.
    let missing = EventRef {
        device: PROBE,
        key: EntryKey("missing".into()),
    };
    assert!(
        track
            .hit_message(
                &p.definitions,
                clip,
                &missing.into(),
                &NO_PINS,
                Draw::default,
                &no_references
            )
            .is_none()
    );
    // A clip's own message lane answers through the same function, owned by no device.
    let lane = MessageLane::parse(MessageKey("m1".into()), "/cue 2").unwrap();
    p[TRACK].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .push(Lane::Message(lane));
    let track = &p[TRACK];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let send = track
        .hit_message(
            &p.definitions,
            clip,
            &HitRef::Message(MessageKey("m1".into())),
            &NO_PINS,
            Draw::default,
            &no_references,
        )
        .unwrap();
    assert_eq!(*send.piece, OscAddress::Relative("/cue".into()));
    assert_eq!(
        *send
            .arguments(&[], &Draw::default(), &no_references)
            .unwrap(),
        [OscArgument::Int(2)]
    );
    assert_eq!(send.switch, None);
    let DeviceKind::Probe(probe) = &mut p.device_mut(PROBE).unwrap().kind else {
        panic!("the Probe")
    };
    probe.ping = false;
    let track = &p[TRACK];
    let clip = track.slots[0].clip.as_ref().unwrap();
    assert!(
        track
            .hit_message(
                &p.definitions,
                clip,
                &ping().into(),
                &NO_PINS,
                Draw::default,
                &no_references
            )
            .is_none()
    );
}

#[test]
fn a_probe_hit_plans_through_the_routes_paths_track_delay_and_each_outputs_latency() {
    for delay in [-40.0_f64, 75.0] {
        let mut p = set(9000, 2);
        p[TRACK].delay_ms = delay;
        p.outputs[0].delay_ms = 150.0;
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planner = Planner::new(p, Duration::from_secs(4)).unwrap();
        planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
        let plan = planner.plan(&clock, start);
        assert_eq!(sends(&plan).len(), 4, "delay {delay}");
        for (output, prefix, latency) in [(OUT, "/out", 150.0), (OTHER, "/other", 0.0)] {
            let hits: Vec<_> = sends(&plan)
                .into_iter()
                .filter(|hit| {
                    matches!(hit.action, PlannedAction::Send { output: id, .. } if id == output)
                })
                .collect();
            assert_eq!(hits.len(), 2);
            for (hit, beat) in hits.iter().zip([BEAT / 2, BEAT + BEAT / 2]) {
                let PlannedAction::Send {
                    packet: Some(OscPacket::Message(message)),
                    follows: None,
                    refers: None,
                    switch: Some((TRACK, PROBE)),
                    ..
                } = &hit.action
                else {
                    panic!("a Probe hit is a packet gated by the Probe: {hit:?}");
                };
                assert_eq!(
                    *message,
                    OscMessage {
                        addr: format!("{prefix}/group/track/probe/ping"),
                        args: vec![OscType::Int(1)],
                    }
                );
                let musical = clock.instant_at(BeatTime(beat)).unwrap();
                let offset = Duration::from_secs_f64((delay + latency).abs() / 1000.0);
                let due = if delay + latency < 0.0 {
                    musical - offset
                } else {
                    musical + offset
                };
                assert_eq!(hit.at, due, "delay {delay}, latency {latency}");
            }
        }
    }
}

/// What the receiver heard, in order, over the next `span`.
fn heard(receiver: &TestReceiver, span: Duration) -> Vec<OscMessage> {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(mut more) = receiver.wait_for_messages(1, left) {
            all.extend(more.drain(..).map(|(_, message)| message));
        }
    }
    all
}

/// How many Pings went to the output whose path is `prefix`; each carries its fixed `1`. The
/// Probe's Level sends too, at its own address.
fn pings_to(messages: &[OscMessage], prefix: &str) -> usize {
    let address = format!("{prefix}/group/track/probe/ping");
    messages
        .iter()
        .filter(|m| m.addr == address)
        .inspect(|m| assert_eq!(m.args, [OscType::Int(1)], "{m:?}"))
        .count()
}

fn all_pings(messages: &[OscMessage]) -> usize {
    messages
        .iter()
        .filter(|m| m.addr.ends_with("/ping"))
        .count()
}

#[test]
fn a_probe_clip_plays_and_its_device_on_envelope_silences_bar_two() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), 12);
    p[TRACK].delay_ms = 60.0;
    let clip = p[TRACK].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: DeviceRef::Chain(PROBE),
            parameter: ParameterKey(DEVICE_ON.into()),
            field: FieldKey(DEVICE_ON_FIELD.into()),
        },
        region: None,
        points: [
            (0, 1.0),
            (4 * BEAT, 1.0),
            (4 * BEAT, 0.0),
            (8 * BEAT, 0.0),
            (8 * BEAT, 1.0),
        ]
        .into_iter()
        .map(|(time, value)| Breakpoint {
            time: BeatTime(time),
            value,
            curve: 0.0,
        })
        .collect(),
    }));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    let messages = heard(&receiver, Duration::from_millis(2_200));
    // Twelve hits on each output, less bar 2's four while the Probe is off.
    assert_eq!(pings_to(&messages, "/out"), 8);
    assert_eq!(pings_to(&messages, "/other"), 8);
    assert_eq!(all_pings(&messages), 16);
}

fn fire(engine: &mut Engine) {
    let revision = engine.project_revision();
    engine
        .execute(Command::FireEvent {
            track: TRACK,
            event: ping(),
        })
        .unwrap();
    assert_eq!(engine.project_revision(), revision);
}

#[test]
fn a_probe_event_fires_by_hand_while_stopped_after_its_delay_and_not_while_off() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), 1);
    p[TRACK].delay_ms = 300.0;
    let mut engine = Engine::new(p).unwrap();
    fire(&mut engine);
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(150))
            .is_err(),
        "a fire waits for the track's delay"
    );
    let messages = heard(&receiver, Duration::from_millis(900));
    assert_eq!(pings_to(&messages, "/out"), 1);
    assert_eq!(pings_to(&messages, "/other"), 1);
    assert_eq!(all_pings(&messages), 2);
    assert!(!engine.snapshot().playing);

    engine
        .execute(Command::Edit(ProjectEdit::SetDevicesActive {
            devices: vec![PROBE],
            active: false,
        }))
        .unwrap();
    fire(&mut engine);
    assert!(
        all_pings(&heard(&receiver, Duration::from_millis(700))) == 0,
        "a Probe that is off fires nothing"
    );
}

#[test]
fn a_queued_probe_fire_outlives_an_unrelated_edit_and_goes_with_its_device() {
    // Every project update prunes the fire queue. A fire whose event still resolves keeps its
    // place; one whose device was removed is cancelled, and undoing the removal before it was
    // due doesn't bring it back.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), 1);
    p[TRACK].delay_ms = 400.0;
    let mut engine = Engine::new(p).unwrap();
    fire(&mut engine);
    engine
        .execute(Command::Edit(ProjectEdit::RenameTrack {
            track: TRACK,
            name: "Renamed".into(),
        }))
        .unwrap();
    assert_eq!(
        all_pings(&heard(&receiver, Duration::from_millis(900))),
        2,
        "an edit that leaves the event in place keeps the queued fire"
    );

    fire(&mut engine);
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![PROBE],
        }))
        .unwrap();
    engine.execute(Command::Undo).unwrap();
    assert!(engine.project().device(PROBE).is_some());
    assert_eq!(
        all_pings(&heard(&receiver, Duration::from_millis(900))),
        0,
        "the queued fire was pruned with its event"
    );
}
