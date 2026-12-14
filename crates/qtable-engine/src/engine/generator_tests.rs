//! Through the engine: loading a set stops the
//! old scheduler's generator thread after each live stream's End reaches the receiver once; and
//! a watch of the points feed reads each stream's view.
//! Here rather than with the generator host's own tests because it drives `Engine`, which the
//! scheduler may not name.
use std::time::{Duration, Instant};

use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};

use super::*;
use crate::generator::{PointsView, Random, StreamId};
use crate::model::*;
use crate::points::ViewRead;

const MS: fn(u64) -> Duration = Duration::from_millis;

/// One clip track with a Pulse (seed 5) and the path `/g0`, routed to one output, the receiver.
fn project(receiver: &TestReceiver) -> Project {
    let mut track = Track::new(TrackId(1), "T0", 1);
    track.path = Path::new("/g0").unwrap();
    track.route = Route::Outputs(vec![TrackId(100)]);
    track.devices.push(Device {
        id: DeviceId(10),
        name: "Pulse".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Pulse(PulseDevice {
            seed: 5,
            ..PulseDevice::default()
        }),
    });
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(
            TrackId(100),
            "Out",
            "127.0.0.1",
            receiver.addr().port(),
        )],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

/// Every message received until `quiet` passes with none, or `most` has elapsed.
fn collect(receiver: &TestReceiver, quiet: Duration, most: Duration) -> Vec<(Instant, OscMessage)> {
    let start = Instant::now();
    let mut got = Vec::new();
    while start.elapsed() < most {
        match receiver.wait_for_messages(1, quiet) {
            Ok(mut messages) => got.append(&mut messages),
            Err(_) => break,
        }
    }
    got
}

/// Loading a set stops the old generator thread with its scheduler, after each live
/// stream's End reaches the receiver once; the new scheduler's thread starts its stream afresh
/// (no block of the old one reaches it); dropping the engine leaves no thread.
#[test]
fn a_load_or_drop_ends_the_generator_thread_after_the_ends_reach_the_receiver_once() {
    let receiver = TestReceiver::bind().unwrap();
    let project = project(&receiver);
    let mut engine = Engine::new(project.clone()).unwrap();
    let mut threads = Vec::new();
    for load in 0..3 {
        threads.push(engine.generator_thread());
        engine.execute(Command::Play).unwrap();
        let got = collect(&receiver, MS(150), MS(400));
        let first = got
            .iter()
            .find(|(_, m)| m.addr == "/g0/pulse/level")
            .unwrap_or_else(|| panic!("load {load}: no stream"));
        let OscType::Float(draw) = first.1.args[1] else {
            panic!("a draw, not {:?}", first.1.args);
        };
        assert_eq!(
            draw,
            Random::new(5).next_f64() as f32,
            "load {load}: the stream starts afresh"
        );
        if load < 2 {
            engine
                .execute(Command::LoadProject(project.clone()))
                .unwrap();
        } else {
            drop(std::mem::replace(
                &mut engine,
                Engine::new(Project::default()).unwrap(),
            ));
        }
        let goodbye = collect(&receiver, MS(300), MS(2_000));
        let ends = goodbye
            .iter()
            .filter(|(_, m)| m.addr == "/g0/pulse/beat" && m.args[..] == [OscType::Int(0)])
            .count();
        assert_eq!(ends, 1, "load {load}: the End once");
        assert!(
            goodbye.iter().all(|(_, m)| m.addr != "/g0/pulse/level"),
            "load {load}: no value after the End"
        );
        assert_eq!(
            threads[load].strong_count(),
            0,
            "load {load}: the thread ended"
        );
    }
}

/// A load doesn't keep its caller (the GUI's update loop) waiting while the old scheduler sends
/// its generators' Ends through a +1000 ms route: it returns at once, and the End still reaches
/// the receiver once, a second later, from the old scheduler.
#[test]
fn a_load_returns_without_waiting_for_the_old_schedulers_delayed_ends() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project(&receiver);
    project.outputs[0].delay_ms = 1000.0;
    let mut engine = Engine::new(project.clone()).unwrap();
    let thread = engine.generator_thread();
    engine.execute(Command::Play).unwrap();
    std::thread::sleep(MS(300));
    let loading = Instant::now();
    engine.execute(Command::LoadProject(project)).unwrap();
    let took = loading.elapsed();
    assert!(took < MS(500), "the load took {took:?}");
    let goodbye = collect(&receiver, MS(1_500), MS(3_000));
    let ends: Vec<_> = goodbye
        .iter()
        .filter(|(_, m)| m.addr == "/g0/pulse/beat" && m.args[..] == [OscType::Int(0)])
        .map(|(at, _)| at.saturating_duration_since(loading))
        .collect();
    assert_eq!(ends.len(), 1, "the End once");
    assert!(ends[0] >= MS(1000), "at its delayed time: {:?}", ends[0]);
    std::thread::sleep(MS(500));
    assert_eq!(thread.strong_count(), 0, "the old generator thread ended");
}

/// A quit soon after a load still sends the old set's Ends: dropping the engine waits for the
/// replaced scheduler stopping on its own thread, so the End through a +1000 ms route has
/// reached the receiver by the time the drop returns, and the old generator thread has ended.
#[test]
fn dropping_the_engine_soon_after_a_load_waits_for_the_old_schedulers_ends() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project(&receiver);
    project.outputs[0].delay_ms = 1000.0;
    let mut engine = Engine::new(project.clone()).unwrap();
    let thread = engine.generator_thread();
    engine.execute(Command::Play).unwrap();
    std::thread::sleep(MS(300));
    let loading = Instant::now();
    engine.execute(Command::LoadProject(project)).unwrap();
    drop(engine);
    let dropped = Instant::now();
    assert_eq!(thread.strong_count(), 0, "the old generator thread ended");
    let got = collect(&receiver, MS(200), MS(3_000));
    let ends: Vec<_> = got
        .iter()
        .filter(|(_, m)| m.addr == "/g0/pulse/beat" && m.args[..] == [OscType::Int(0)])
        .map(|(at, _)| *at)
        .collect();
    assert_eq!(ends.len(), 1, "the End once");
    // The receiver stamps a message on its own thread; allow it a moment behind the send.
    assert!(
        ends[0] <= dropped + MS(50),
        "the End reached the receiver as the drop returned, not later ({:?} after it)",
        ends[0].saturating_duration_since(dropped)
    );
    assert!(
        dropped - loading >= MS(1000),
        "the drop waited out the delay"
    );
}

/// One clip track (path `/g0`) with a Particles device as it comes (three points, Update and End
/// on), routed to the receiver.
fn particles_project(receiver: &TestReceiver) -> Project {
    let mut project = project(receiver);
    project.tracks[0].devices[0] = Device {
        id: DeviceId(10),
        name: "Particles".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Particles(Box::default()),
    };
    project
}

/// Loading another set while the Particles track is muted or its device off (decided 2026-12-04)
/// sends each point's End once, and nothing else: the points were frozen, and still end.
#[test]
fn a_load_while_muted_or_off_sends_each_points_end_once() {
    let closes = [
        (
            "muted",
            crate::edit::ProjectEdit::SetActive {
                strips: vec![TrackId(1)],
                active: false,
            },
        ),
        (
            "device off",
            crate::edit::ProjectEdit::SetDevicesActive {
                devices: vec![DeviceId(10)],
                active: false,
            },
        ),
    ];
    for (case, close) in closes {
        let receiver = TestReceiver::bind().unwrap();
        let project = particles_project(&receiver);
        let mut engine = Engine::new(project.clone()).unwrap();
        let thread = engine.generator_thread();
        engine.execute(Command::Play).unwrap();
        let playing = collect(&receiver, MS(150), MS(400));
        let id = |message: &OscMessage| match message.args.first() {
            Some(OscType::Int(id)) => *id,
            other => panic!("{case}: an id, not {other:?}"),
        };
        let points: std::collections::BTreeSet<_> = playing
            .iter()
            .filter(|(_, m)| m.addr == "/g0/pt")
            .map(|(_, m)| id(m))
            .collect();
        assert_eq!(points.len(), 3, "{case}: the points move");
        engine.execute(Command::Edit(close)).unwrap();
        // What was on its way when the valve closed has arrived once this is quiet.
        collect(&receiver, MS(150), MS(1_000));
        assert!(
            receiver.wait_for_messages(1, MS(200)).is_err(),
            "{case}: frozen"
        );
        engine
            .execute(Command::LoadProject(project.clone()))
            .unwrap();
        let goodbye = collect(&receiver, MS(300), MS(2_000));
        let mut ends: Vec<_> = goodbye
            .iter()
            .filter(|(_, m)| m.addr == "/g0/pt/clear")
            .map(|(_, m)| id(m))
            .collect();
        ends.sort();
        assert_eq!(
            ends,
            points.into_iter().collect::<Vec<_>>(),
            "{case}: each End once"
        );
        assert_eq!(goodbye.len(), ends.len(), "{case}: nothing else");
        std::thread::sleep(MS(300));
        assert_eq!(
            thread.strong_count(),
            0,
            "{case}: the old generator thread ended"
        );
    }
}

/// The newest view of `stream`, read as a display would (again on a miss), once its tick passes
/// `after`; panics after a second without one.
fn view_after(engine: &Engine, stream: StreamId, after: Option<u64>) -> PointsView {
    let start = Instant::now();
    while start.elapsed() < MS(1000) {
        if let ViewRead::View(view) = engine.points_view(stream)
            && after.is_none_or(|after| view.tick() > after)
        {
            return view;
        }
        std::thread::sleep(MS(5));
    }
    panic!("no view of {stream:?} after tick {after:?}");
}

/// Through the engine and its threads: no view while nothing watches; a watch reads the
/// stream's points (the default three) as its ticks move on; a load carries the watch to the new
/// scheduler's thread; the last watch dropped and a poll, and no view reads again.
#[test]
fn the_engine_reads_a_streams_points_only_while_watched() {
    let receiver = TestReceiver::bind().unwrap();
    let project = particles_project(&receiver);
    let stream = StreamId {
        track: TrackId(1),
        device: DeviceId(10),
    };
    let mut engine = Engine::new(project.clone()).unwrap();
    engine.execute(Command::Play).unwrap();
    assert!(!collect(&receiver, MS(100), MS(300)).is_empty());
    engine.poll_events();
    assert_eq!(engine.points_view(stream), ViewRead::Empty, "unwatched");
    assert_eq!(
        engine.scheduler.views().slots(),
        0,
        "nothing written unwatched"
    );

    let watch = engine.watch_points();
    let first = view_after(&engine, stream, None);
    assert_eq!(first.points().len(), 3);
    view_after(&engine, stream, Some(first.tick()));

    engine.execute(Command::LoadProject(project)).unwrap();
    engine.execute(Command::Play).unwrap();
    let loaded = view_after(&engine, stream, None);
    assert_eq!(
        loaded.points().len(),
        3,
        "the new scheduler's stream, watched"
    );

    drop(watch);
    engine.poll_events();
    assert_eq!(
        engine.points_view(stream),
        ViewRead::Empty,
        "the watch dropped"
    );
    engine.execute(Command::Stop).unwrap();
}
