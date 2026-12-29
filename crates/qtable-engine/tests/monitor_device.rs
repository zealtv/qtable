//! The Monitor device through the engine: what each track kind's Monitor sees at its own place, that
//! it records while it is on and leaves the socket's tap to its watchers, when its record goes and
//! when it stays (an edit, a stop, off, undo and redo, a load), its stored settings and filter, and
//! its place in the chain and the file.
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
    // A second Monitor in the same chain is allowed. After the first, which changes nothing, it
    // sees the same, on every kind of track.
    let second_on_track = add_monitor(&mut engine, TrackId(1));
    assert_ne!(on_track, second_on_track);
    let seconds: Vec<_> = [(on_group, GROUP), (on_output_a, OUT_A), (on_main, main)]
        .into_iter()
        .map(|(first, track)| (first, add_monitor(&mut engine, track)))
        .chain([(on_track, second_on_track)])
        .collect();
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

    for (first, second) in seconds {
        assert_eq!(addresses(&engine, first), addresses(&engine, second));
        assert_eq!(
            engine.monitor_recent(first, 1000),
            engine.monitor_recent(second, 1000),
            "message for message"
        );
    }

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
fn a_monitor_reads_its_place_and_leaves_the_sockets_tap_to_its_watchers() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    let other = add_monitor(&mut engine, TrackId(2));
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| {
        count(engine, monitor) >= 2 && count(engine, other) >= 2
    });
    assert!(count(&engine, monitor) >= 2 && count(&engine, other) >= 2);
    assert_eq!(logged(&engine), 0, "a Monitor in a chain needs no tap");

    // Removing one leaves the other reading.
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![monitor],
        }))
        .unwrap();
    let before = count(&engine, other);
    until(&engine, |engine| count(engine, other) > before);
    assert!(count(&engine, other) > before, "the other still reads");

    // A watcher runs the tap, Monitor or none, and releasing it ends it.
    let watch = engine.watch_sent();
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![other],
        }))
        .unwrap();
    assert!(!engine.project().has_monitor());
    let held = logged(&engine);
    until(&engine, |engine| logged(engine) > held);
    assert!(logged(&engine) > held, "a watcher runs it");
    drop(watch);
    engine.poll_events();
    assert_eq!(logged(&engine), 0, "no watcher: off");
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
fn an_off_monitor_records_nothing_and_turning_it_on_starts_it_empty() {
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
    assert_eq!(count(&engine, monitor), 0, "Device Off: nothing");

    set_active(&mut engine, monitor, true);
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(count(&engine, monitor) >= 2, "Device On: it reads");

    set_active(&mut engine, monitor, false);
    until(&engine, |engine| count(engine, monitor) == 0);
    assert_eq!(count(&engine, monitor), 0, "Device Off again: forgotten");
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn a_monitor_its_clips_lane_turns_on_keeps_the_launch() {
    // Polled as fast as can be, while the published Device On still says off.
    for _ in 0..3 {
        let receiver = TestReceiver::bind().unwrap();
        let mut set = project(receiver.addr().port());
        let mut monitor = NewDevice::Monitor.build(DeviceId(50), &mut set.definitions);
        monitor.active = false;
        let track = set.track_mut(TrackId(1)).unwrap();
        track.devices.push(monitor);
        let clip = track.slots[0].clip.as_mut().unwrap();
        clip.events.truncate(1);
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: ArgumentRef {
                device: DeviceRef::Chain(DeviceId(50)),
                parameter: ParameterKey(DEVICE_ON.into()),
                field: FieldKey(DEVICE_ON_FIELD.into()),
            },
            points: vec![Breakpoint::new(BeatTime(0), 1.0)],
        }));
        let mut engine = Engine::new(set).unwrap();
        engine
            .execute(Command::LaunchClip {
                track: TrackId(1),
                slot: 0,
            })
            .unwrap();
        engine.execute(Command::Play).unwrap();
        let launched = Instant::now();
        while launched.elapsed() < Duration::from_millis(200) {
            engine.poll_events();
            std::thread::sleep(Duration::from_micros(500));
        }
        assert_eq!(count(&engine, DeviceId(50)), 1, "the launch's one hit");
        engine.execute(Command::Stop).unwrap();
    }
}

#[test]
fn a_monitors_record_outlives_edits_and_stops() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| count(engine, monitor) >= 2);
    engine.execute(Command::Stop).unwrap();
    // What was on its way when the stop was asked for has gone by then.
    std::thread::sleep(Duration::from_millis(100));
    engine.poll_events();
    let held = count(&engine, monitor);
    assert!(held >= 2, "a stop keeps it");

    // An edit elsewhere, one of its own, and a move along the chain of a device beside it.
    let other = add_monitor(&mut engine, TrackId(1));
    engine
        .execute(Command::Edit(ProjectEdit::SetMonitor {
            device: monitor,
            settings: MonitorDevice {
                view: MonitorView::Log,
                ..MonitorDevice::default()
            },
        }))
        .unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![other],
        }))
        .unwrap();
    engine.poll_events();
    assert_eq!(count(&engine, monitor), held, "edits keep it");

    // Another set, or this one opened again, starts it empty.
    let same = engine.project().clone();
    engine.execute(Command::LoadProject(same)).unwrap();
    engine.poll_events();
    assert_eq!(count(&engine, monitor), 0, "a load forgets it");
}

#[test]
fn a_loaded_monitor_reads_and_one_undone_and_redone_starts_empty() {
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

    // Adding one, undoing the add and redoing it.
    let mut engine = Engine::new(project(port)).unwrap();
    let monitor = add_monitor(&mut engine, TrackId(1));
    engine.poll_events();
    play(&mut engine);
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(count(&engine, monitor) >= 2);
    engine.execute(Command::Undo).unwrap();
    assert!(!engine.project().has_monitor());
    engine.poll_events();
    assert!(engine.monitor_table(monitor, Instant::now()).is_none());
    engine.execute(Command::Redo).unwrap();
    assert!(engine.project().has_monitor());
    assert_eq!(count(&engine, monitor), 0, "redo: empty");
    until(&engine, |engine| count(engine, monitor) >= 2);
    assert!(count(&engine, monitor) >= 2, "and it reads again");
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
