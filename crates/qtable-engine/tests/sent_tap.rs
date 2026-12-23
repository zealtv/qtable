//! The sent-message tap through the engine: off until watched, then every message the
//! scheduler sends shows in the log with its output and the track that played it, for clip
//! events on a plain output and on a Bundle On output, and for the one-shot of `FireEvent`.
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_engine::sent::SentScope;
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const OUT: TrackId = TrackId(1001);

/// A one-bar clip of sixteenths on `output`, sent to `/hit/<id>`.
fn sixteenths(definitions: &mut Definitions, id: u64, output: TrackId) -> Track {
    let mut track = Track::new(TrackId(id), "hits", 2);
    track.route = Route::single(output);
    let definition = track.ensure_event(
        definitions,
        OscAddress::Relative(format!("/hit/{id}")),
        &[],
        || DeviceId(id),
    );
    let mut clip = Clip::new(ClipId(id), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = (0..16)
        .map(|step| Event {
            position: BeatTime(step * 240),
            definition: definition.clone().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    track.slots[0].clip = Some(clip);
    track
}

fn project(port: u16, bundle: bool) -> Project {
    let mut definitions = Definitions::default();
    let mut output = Track::new_output(OUT, "rx", "127.0.0.1", port);
    output.output.as_mut().unwrap().stage.bundle = bundle;
    Project {
        tempo: Tempo::new(240.0).unwrap(),
        scenes: (1..=2)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("scene {id}"),
                follow_actions: SceneFollowActions::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        tracks: vec![
            sixteenths(&mut definitions, 1, OUT),
            sixteenths(&mut definitions, 2, OUT),
        ],
        outputs: vec![output],
        definitions,
        ..Project::default()
    }
}

/// Poll the engine until `done` holds of the table's total count, or three seconds pass.
fn until(engine: &Engine, done: impl Fn(&Engine) -> bool) {
    let by = Instant::now() + Duration::from_secs(3);
    while !done(engine) && Instant::now() < by {
        engine.poll_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.poll_events();
}

fn total(engine: &Engine, scope: &SentScope) -> u64 {
    engine
        .sent_table(scope, Instant::now())
        .iter()
        .map(|row| row.count)
        .sum()
}

fn play(engine: &mut Engine) {
    for track in [1, 2] {
        engine
            .execute(Command::LaunchClip {
                track: TrackId(track),
                slot: 0,
            })
            .unwrap();
    }
    engine.execute(Command::Play).unwrap();
}

#[test]
fn nothing_is_logged_until_someone_watches_then_every_track_shows_with_its_own_address() {
    for bundle in [false, true] {
        let receiver = TestReceiver::bind().unwrap();
        let mut engine = Engine::new(project(receiver.addr().port(), bundle)).unwrap();
        engine.poll_events();
        play(&mut engine);
        receiver
            .wait_for_messages(4, Duration::from_secs(3))
            .unwrap();
        engine.poll_events();
        assert_eq!(total(&engine, &SentScope::All), 0, "off by default");

        let watch = engine.watch_sent();
        let after = total(&engine, &SentScope::All);
        until(&engine, |engine| {
            total(engine, &SentScope::Tracks(vec![TrackId(2)])) >= 4
        });
        let one = engine.sent_table(&SentScope::Tracks(vec![TrackId(1)]), Instant::now());
        let two = engine.sent_table(&SentScope::Tracks(vec![TrackId(2)]), Instant::now());
        assert!(
            one.iter().all(|row| row.output == OUT),
            "the output is named, bundle {bundle}"
        );
        assert_eq!(
            one.iter().map(|r| r.address.as_str()).collect::<Vec<_>>(),
            ["/hit/1"],
            "bundle {bundle}: {one:?}"
        );
        assert_eq!(
            two.iter().map(|r| r.address.as_str()).collect::<Vec<_>>(),
            ["/hit/2"]
        );
        assert!(one[0].count >= 1 && one[0].rate > 0.0);
        assert!(total(&engine, &SentScope::Output(OUT)) > after);
        let newest = engine.sent_recent(&SentScope::All, 1);
        assert_eq!(newest.len(), 1);
        assert!(newest[0].track.is_some(), "bundle {bundle}: {newest:?}");
        assert_eq!(engine.sent_dropped(), 0);

        // The filtered read's limit counts what it keeps: the newest two lines hold both
        // tracks' hits, or one track's twice, never two of each.
        until(&engine, |engine| {
            total(engine, &SentScope::Tracks(vec![TrackId(1)])) >= 2
        });
        for address in ["/hit/1", "/hit/2"] {
            let kept = engine.sent_recent_matching(&SentScope::All, 2, |sent| sent == address);
            let kept: Vec<_> = kept.iter().map(|sent| sent.address.as_str()).collect();
            assert_eq!(kept, [address; 2], "bundle {bundle}");
        }

        drop(watch);
        engine.poll_events();
        assert_eq!(
            total(&engine, &SentScope::All),
            0,
            "unwatched, the log empties"
        );
        engine.execute(Command::Stop).unwrap();
    }
}

/// A measurement, not a check: how late sends leave with nothing watching the sent log and with
/// a watcher (a Monitor device on, or the left column's Monitor view open), which copies each
/// message on the scheduler's thread. Sixteen tracks hit together every 62.5 ms. The two arms
/// take turns, so a drift in the machine falls on both. Takes about a minute; run it in release,
/// on mains power, with nothing else running:
/// `cargo test -p qtable-engine --release --test sent_tap measure_ -- --ignored --nocapture`.
/// Lateness is taken just before each send call.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn measure_send_lateness_with_and_without_a_watcher() {
    use qtable_engine::scheduler::{self, SchedulerCommand, SchedulerEvent};
    const RUN: Duration = Duration::from_secs(5);
    let mut arms = [Vec::new(), Vec::new()];
    for watched in [false, true, true, false, true, false, false, true] {
        let receiver = TestReceiver::bind().unwrap();
        let mut project = project(receiver.addr().port(), false);
        for id in 3..=16 {
            let track = sixteenths(&mut project.definitions, id, OUT);
            project.tracks.push(track);
        }
        let handle =
            scheduler::spawn_with_diagnostics(project, Duration::from_millis(5), true).unwrap();
        handle.tap_sent(watched);
        for id in 1..=16 {
            handle
                .send(SchedulerCommand::Launch(TrackId(id), 0))
                .unwrap();
        }
        // The first launch starts the transport; the others join at the next bar.
        let start = Instant::now() + Duration::from_millis(1500);
        let mut late = Vec::new();
        while start.elapsed() < RUN {
            std::thread::sleep(Duration::from_millis(33));
            handle.drain_sent();
            for event in handle.events.try_iter() {
                match event {
                    SchedulerEvent::Sent { due, lateness } if due > start => {
                        late.push(lateness.as_secs_f64() * 1e6)
                    }
                    SchedulerEvent::EventsDropped { count } => panic!("{count} lost diagnostics"),
                    _ => {}
                }
            }
        }
        let logged = handle.with_sent(|log| log.table(&SentScope::All, Instant::now()).len());
        assert_eq!(logged, if watched { 16 } else { 0 });
        let [p50, p99, max] = spread(&mut late);
        println!(
            "{}: {} sends, late by p50 {p50:.1} p99 {p99:.1} max {max:.1} us",
            if watched { "watched  " } else { "unwatched" },
            late.len()
        );
        arms[usize::from(watched)].extend(late);
    }
    for (name, mut late) in ["unwatched", "watched  "].into_iter().zip(arms) {
        let [p50, p99, max] = spread(&mut late);
        println!(
            "all {name}: {} sends, late by p50 {p50:.1} p99 {p99:.1} max {max:.1} us",
            late.len()
        );
    }
}

fn spread(values: &mut [f64]) -> [f64; 3] {
    values.sort_by(f64::total_cmp);
    let last = values.len() - 1;
    [values.len() / 2, values.len() * 99 / 100, last].map(|at| values[at.min(last)])
}
