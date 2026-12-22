//! The Monitor device through the engine: what each track kind's Monitor sees, that the send
//! tap runs while the set holds a Monitor that is on and stops when the last one goes or is
//! turned off (also across a load and across undo and redo), its stored settings and filter,
//! and its place in the chain and the file.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const OUT_A: TrackId = TrackId(1001);
const OUT_B: TrackId = TrackId(1002);
const GROUP: TrackId = TrackId(10);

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

/// Tracks 1 and 2 in group 10 send to output A; track 3, outside the group, to output B.
fn project(port: u16) -> Project {
    let mut definitions = Definitions::default();
    let mut project = Project {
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
            sixteenths(&mut definitions, 1, OUT_A),
            sixteenths(&mut definitions, 2, OUT_A),
            sixteenths(&mut definitions, 3, OUT_B),
        ],
        outputs: vec![
            Track::new_output(OUT_A, "a", "127.0.0.1", port),
            Track::new_output(OUT_B, "b", "127.0.0.1", port),
        ],
        definitions,
        ..Project::default()
    };
    project.insert_group(
        Track::new_group(GROUP, "group", 2),
        &[TrackId(1), TrackId(2)],
    );
    project.validate().unwrap();
    project
}

fn add_monitor(engine: &mut Engine, track: TrackId) -> DeviceId {
    let known = |engine: &Engine| -> Vec<DeviceId> {
        let track = engine.project().track(track).unwrap();
        track.devices.iter().map(|device| device.id).collect()
    };
    let old = known(engine);
    engine
        .execute(Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Monitor,
            at: None,
        }))
        .unwrap();
    let new: Vec<_> = known(engine)
        .into_iter()
        .filter(|id| !old.contains(id))
        .collect();
    assert_eq!(new.len(), 1);
    assert!(matches!(
        engine.project().device(new[0]).unwrap().1.kind,
        DeviceKind::Monitor(_)
    ));
    new[0]
}

fn play(engine: &mut Engine) {
    for track in [1, 2, 3] {
        engine
            .execute(Command::LaunchClip {
                track: TrackId(track),
                slot: 0,
            })
            .unwrap();
    }
    engine.execute(Command::Play).unwrap();
}

/// Poll until `done` holds, or three seconds pass.
fn until(engine: &Engine, done: impl Fn(&Engine) -> bool) {
    let by = Instant::now() + Duration::from_secs(3);
    while !done(engine) && Instant::now() < by {
        engine.poll_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.poll_events();
}

fn addresses(engine: &Engine, monitor: DeviceId) -> Vec<String> {
    engine
        .monitor_table(monitor, Instant::now())
        .unwrap()
        .into_iter()
        .map(|row| row.address)
        .collect()
}

/// Everything the log holds, whatever any Monitor asks.
fn logged(engine: &Engine) -> u64 {
    engine
        .sent_table(&qtable_engine::sent::SentScope::All, Instant::now())
        .iter()
        .map(|row| row.count)
        .sum()
}

fn count(engine: &Engine, monitor: DeviceId) -> u64 {
    engine
        .monitor_table(monitor, Instant::now())
        .unwrap()
        .iter()
        .map(|row| row.count)
        .sum()
}

#[test]
fn each_track_kind_sees_its_own_slice_of_what_was_sent() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let on_track = add_monitor(&mut engine, TrackId(1));
    let on_group = add_monitor(&mut engine, GROUP);
    let on_output_a = add_monitor(&mut engine, OUT_A);
    let on_output_b = add_monitor(&mut engine, OUT_B);
    let main = engine.project().main.id;
    let on_main = add_monitor(&mut engine, main);
    // A second Monitor in the same chain is allowed and sees the same.
    let second_on_track = add_monitor(&mut engine, TrackId(1));
    assert_ne!(on_track, second_on_track);
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| {
        [on_track, on_group, on_output_a, on_output_b, on_main]
            .iter()
            .all(|monitor| count(engine, *monitor) >= 4)
    });

    assert_eq!(addresses(&engine, on_track), ["/hit/1"], "a Track: its own");
    assert_eq!(
        addresses(&engine, second_on_track),
        ["/hit/1"],
        "a second Monitor in the chain"
    );
    assert_eq!(
        addresses(&engine, on_group),
        ["/hit/1", "/hit/2"],
        "a Group: its descendants, not track 3"
    );
    assert_eq!(
        addresses(&engine, on_output_a),
        ["/hit/1", "/hit/2"],
        "an Output: what went to it"
    );
    assert_eq!(addresses(&engine, on_output_b), ["/hit/3"]);
    assert_eq!(
        addresses(&engine, on_main),
        ["/hit/1", "/hit/2", "/hit/3"],
        "Main: everything"
    );

    let log: Vec<_> = engine
        .monitor_recent(on_group, 1000)
        .unwrap()
        .into_iter()
        .map(|sent| (sent.address, sent.track))
        .collect();
    assert!(!log.is_empty());
    assert!(
        log.iter().all(|(address, track)| match address.as_str() {
            "/hit/1" => *track == Some(TrackId(1)),
            "/hit/2" => *track == Some(TrackId(2)),
            _ => false,
        }),
        "the log holds the Group's messages only: {log:?}"
    );
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn the_tap_runs_while_the_set_holds_a_monitor_and_stops_after_the_last_one() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    engine.poll_events();
    play(&mut engine);
    receiver
        .wait_for_messages(4, Duration::from_secs(3))
        .unwrap();
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "no Monitor, no tap");

    let monitor = add_monitor(&mut engine, TrackId(1));
    let other = add_monitor(&mut engine, TrackId(2));
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(
        count(&engine, monitor) >= 2,
        "a Monitor switches the tap on"
    );

    // Removing one of two leaves the tap on.
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![monitor],
        }))
        .unwrap();
    let before = count(&engine, other);
    until(&engine, |engine| count(engine, other) > before);
    assert!(count(&engine, other) > before, "still on for the other");

    // A watcher holds the tap on after the last Monitor goes, and releasing it ends it.
    let watch = engine.watch_sent();
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![other],
        }))
        .unwrap();
    assert!(!engine.project().has_monitor());
    let held = logged(&engine);
    until(&engine, |engine| logged(engine) > held);
    assert!(logged(&engine) > held, "a watcher keeps it on");
    drop(watch);
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "no Monitor, no watcher: off");
    engine.execute(Command::Stop).unwrap();
}

fn set_active(engine: &mut Engine, device: DeviceId, active: bool) {
    engine
        .execute(Command::Edit(ProjectEdit::SetDevicesActive {
            devices: vec![device],
            active,
        }))
        .unwrap();
}

/// Play until the receiver has heard `more` further messages, polling the engine meanwhile.
fn hear(engine: &Engine, receiver: &TestReceiver, heard: &mut usize, more: usize) {
    receiver
        .wait_for_messages(*heard + more, Duration::from_secs(3))
        .unwrap();
    *heard += more;
    engine.poll_events();
}

#[test]
fn an_off_monitor_does_not_run_the_tap_and_turning_it_on_does() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    set_active(&mut engine, monitor, false);
    assert!(engine.project().has_monitor());
    assert!(!engine.device_on(monitor));
    engine.poll_events();
    play(&mut engine);
    let mut heard = 0;
    hear(&engine, &receiver, &mut heard, 8);
    std::thread::sleep(Duration::from_millis(50));
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "Device Off: the tap stays off");

    set_active(&mut engine, monitor, true);
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(count(&engine, monitor) >= 2, "Device On switches it on");

    set_active(&mut engine, monitor, false);
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "Device Off again: off, log emptied");
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn loading_a_set_with_a_monitor_and_undoing_or_redoing_its_add_switch_the_tap() {
    let receiver = TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    let mut engine = Engine::new(project(port)).unwrap();

    // A set that holds a Monitor, loaded into a running engine.
    let mut with_monitor = project(port);
    with_monitor
        .track_mut(TrackId(1))
        .unwrap()
        .devices
        .push(NewDevice::Monitor.build(DeviceId(900), &mut Definitions::default()));
    with_monitor.validate().unwrap();
    engine.execute(Command::LoadProject(with_monitor)).unwrap();
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| count(engine, DeviceId(900)) >= 2);
    assert!(count(&engine, DeviceId(900)) >= 2, "a loaded Monitor reads");
    engine.execute(Command::Stop).unwrap();

    // Adding one, undoing the add (off) and redoing it (on).
    let mut engine = Engine::new(project(port)).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(count(&engine, monitor) >= 2);
    engine.execute(Command::Undo).unwrap();
    assert!(!engine.project().has_monitor());
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "undo of the add: off, log empty");
    engine.execute(Command::Redo).unwrap();
    assert!(engine.project().has_monitor());
    until(&engine, |engine| logged(engine) >= 2);
    assert!(logged(&engine) >= 2, "redo: on again");
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn the_filter_narrows_the_table_and_the_log_and_a_set_with_monitors_saves_and_loads() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let monitor = add_monitor(&mut engine, GROUP);
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| addresses(engine, monitor).len() == 2);
    assert_eq!(addresses(&engine, monitor), ["/hit/1", "/hit/2"]);

    let settings = MonitorDevice {
        view: MonitorView::Log,
        filter: "/hit/2".into(),
        paused: true,
    };
    engine
        .execute(Command::Edit(ProjectEdit::SetMonitor {
            device: monitor,
            settings: settings.clone(),
        }))
        .unwrap();
    assert_eq!(addresses(&engine, monitor), ["/hit/2"]);
    until(&engine, |engine| {
        engine.monitor_recent(monitor, 3).unwrap().len() == 3
    });
    let log = engine.monitor_recent(monitor, 3).unwrap();
    assert_eq!(log.len(), 3, "the limit counts what the filter keeps");
    assert!(log.iter().all(|sent| sent.address == "/hit/2"));
    engine.execute(Command::Stop).unwrap();

    // The settings are stored with the device and survive a save and a load.
    let path = std::env::temp_dir().join(format!("qtable-monitor-{}.ron", std::process::id()));
    file::save(&path, engine.project()).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(
        saved.contains(&format!("version: {}", qtable_engine::file::FORMAT_VERSION))
            && saved.contains("Monitor(")
            && saved.contains("paused: true")
    );
    let loaded = file::load(&path).unwrap();
    assert_eq!(&loaded, engine.project());
    let (_, device) = loaded.device(monitor).unwrap();
    assert_eq!(device.kind, DeviceKind::Monitor(settings));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn only_a_monitor_answers_the_monitor_queries_and_the_edit() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::AddDevice {
            track: TrackId(1),
            kind: NewDevice::Surface,
            at: None,
        }))
        .unwrap();
    let target = engine.project().track(TrackId(1)).unwrap().devices[0].id;
    assert!(engine.monitor_table(target, Instant::now()).is_none());
    assert!(engine.monitor_recent(target, 10).is_none());
    assert!(
        engine
            .monitor_table(DeviceId(999), Instant::now())
            .is_none()
    );
    let before = engine.project().clone();
    assert!(
        engine
            .execute(Command::Edit(ProjectEdit::SetMonitor {
                device: target,
                settings: MonitorDevice::default(),
            }))
            .is_err()
    );
    assert_eq!(engine.project(), &before);

    // A Monitor goes after the Surface (Processors follow Surfaces), and undo removes it.
    let monitor = add_monitor(&mut engine, TrackId(1));
    let chain: Vec<_> = engine
        .project()
        .track(TrackId(1))
        .unwrap()
        .devices
        .iter()
        .map(|device| device.id)
        .collect();
    assert_eq!(chain.last(), Some(&monitor), "Processors follow Targets");
    assert!(chain.contains(&target));
    engine.execute(Command::Undo).unwrap();
    assert!(!engine.project().has_monitor());
}

#[test]
fn the_v13_fixture_loads_with_its_monitors_and_saves_its_own_bytes() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v13-monitors.ron"
    );
    let source = std::fs::read_to_string(path).unwrap();
    let project = file::load(path).unwrap();
    project.validate().unwrap();
    assert!(project.has_monitor());
    let settings = |id| match &project.device(DeviceId(id)).unwrap().1.kind {
        DeviceKind::Monitor(settings) => settings.clone(),
        other => panic!("not a Monitor: {other:?}"),
    };
    assert_eq!(
        settings(1),
        MonitorDevice {
            view: MonitorView::Log,
            filter: "/hit".into(),
            paused: false,
        }
    );
    assert_eq!(
        settings(2),
        MonitorDevice::default(),
        "defaults are not written"
    );
    assert_eq!(settings(6).filter, "/main");
    assert!(!project.device(DeviceId(5)).unwrap().1.active);
    // One on each track kind: Track, Group, Output and Main.
    for (id, track) in [(1, 1), (3, 10), (4, 1001)] {
        assert_eq!(project.device(DeviceId(id)).unwrap().0.id, TrackId(track));
    }
    assert_eq!(project.device(DeviceId(6)).unwrap().0.id, project.main.id);
    let again =
        std::env::temp_dir().join(format!("qtable-v13-monitors-{}.ron", std::process::id()));
    file::save(&again, &project).unwrap();
    assert_eq!(std::fs::read_to_string(&again).unwrap(), source);
    std::fs::remove_file(again).unwrap();
}

#[test]
fn pause_is_a_stored_setting_that_one_undo_takes_back() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    let settings = |engine: &Engine| match &engine.project().device(monitor).unwrap().1.kind {
        DeviceKind::Monitor(settings) => settings.clone(),
        other => panic!("not a Monitor: {other:?}"),
    };
    assert!(!settings(&engine).paused, "a new Monitor is not paused");

    engine
        .execute(Command::Edit(ProjectEdit::SetMonitor {
            device: monitor,
            settings: MonitorDevice {
                paused: true,
                ..settings(&engine)
            },
        }))
        .unwrap();
    assert!(settings(&engine).paused);

    // A paused Monitor reopens paused, as the expanded flag does.
    let path =
        std::env::temp_dir().join(format!("qtable-monitor-pause-{}.ron", std::process::id()));
    file::save(&path, engine.project()).unwrap();
    let loaded = file::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(&loaded, engine.project());

    engine.execute(Command::Undo).unwrap();
    assert!(!settings(&engine).paused, "undo unpauses");
    engine.execute(Command::Redo).unwrap();
    assert!(settings(&engine).paused, "redo pauses again");
}
