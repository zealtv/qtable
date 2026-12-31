//! A Monitor on a track sees what sits to its left (decided 2026-12-21): the clip's own messages
//! and what the devices before it send, never what a device at or after its place sends, each as it
//! reached the Monitor at the place it had then (2026-12-29). Played
//! through the engine over UDP: a clip hitting a Triggers row, a Surface event and its own message,
//! a bang by hand, and a move across the Monitor.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const LIST: DeviceId = DeviceId(7);
const BETWEEN: DeviceId = DeviceId(8);
const TARGET: DeviceId = DeviceId(9);
const LAST: DeviceId = DeviceId(10);
const BEAT: u64 = TICKS_PER_BEAT;

fn hit(at: u64, definition: HitRef) -> Event {
    Event {
        position: BeatTime(at),
        definition,
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// At 480 BPM, one track whose chain is Triggers (row `/row 1`), Monitor, Surface (event
/// `/target`), Monitor. Its looping one-beat clip hits the row, the Surface's event and its own
/// message `/own 1`, a quarter of a beat apart.
fn project(port: u16) -> Project {
    let mut definitions = Definitions::default();
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(OUT);
    let mut list = TriggersDevice::default();
    let entry = TriggerRow::parse(list.fresh_key(), "", "/row 1").unwrap();
    let row = EventRef {
        device: LIST,
        key: entry.key.clone(),
    };
    list.entries.push(entry);
    track
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    let target = track.ensure_event(
        &mut definitions,
        OscAddress::Relative("/target".into()),
        &[],
        || TARGET,
    );
    track.devices.insert(
        1,
        NewDevice::Monitor.build(BETWEEN, &mut Definitions::default()),
    );
    track
        .devices
        .push(NewDevice::Monitor.build(LAST, &mut Definitions::default()));
    let mut clip = Clip::new(ClipId(1), "Cues", BeatTime(BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), "/own 1").unwrap(),
    ));
    clip.events = vec![
        hit(0, row.into()),
        hit(BEAT / 4, target.into()),
        hit(BEAT / 2, HitRef::Message(MessageKey("m1".into()))),
    ];
    track.slots[0].clip = Some(clip);
    let project = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", port)],
        scenes: vec![Scene::new(SceneId(1), "A")],
        definitions,
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

fn chain(engine: &Engine) -> Vec<DeviceId> {
    engine.project()[TRACK]
        .devices
        .iter()
        .map(|d| d.id)
        .collect()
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

fn table(engine: &Engine, monitor: DeviceId) -> Vec<String> {
    engine
        .monitor_table(monitor, Instant::now())
        .unwrap()
        .into_iter()
        .map(|row| row.address)
        .collect()
}

fn log(engine: &Engine, monitor: DeviceId) -> Vec<String> {
    let mut seen: Vec<_> = engine
        .monitor_recent(monitor, 1000)
        .unwrap()
        .into_iter()
        .map(|sent| sent.address)
        .collect();
    seen.sort();
    seen.dedup();
    seen
}

#[test]
fn a_monitor_between_two_sources_shows_the_left_one_and_the_clips_own_messages() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    assert_eq!(chain(&engine), [LIST, BETWEEN, TARGET, LAST]);
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    engine.execute(Command::Play).unwrap();
    until(&engine, |engine| table(engine, LAST).len() == 3);

    assert_eq!(
        table(&engine, LAST),
        ["/own", "/row", "/target"],
        "the whole track"
    );
    assert_eq!(
        table(&engine, BETWEEN),
        ["/own", "/row"],
        "not the Target to its right"
    );
    assert_eq!(log(&engine, BETWEEN), ["/own", "/row"]);
    assert_eq!(log(&engine, LAST), ["/own", "/row", "/target"]);

    // A bang by hand on the Surface names the Surface too: still not shown between.
    engine.execute(Command::Stop).unwrap();
    engine
        .execute(Command::FireEvent {
            track: TRACK,
            event: EventRef {
                device: TARGET,
                key: engine.project().definition_of(TARGET).unwrap().events[0]
                    .key
                    .clone(),
            },
        })
        .unwrap();
    let fired = |engine: &Engine| {
        engine
            .monitor_recent(LAST, 1)
            .unwrap()
            .first()
            .is_some_and(|sent| {
                matches!(sent.source, qtable_engine::source::Source::Control { .. })
            })
    };
    until(&engine, fired);
    assert!(fired(&engine), "the bang reached the last Monitor");
    assert_eq!(table(&engine, BETWEEN), ["/own", "/row"]);

    // The Surface moved to the Monitor's left: what it sends from then on reaches the Monitor, and
    // what it sent before the move, which never did, doesn't show.
    engine
        .execute(Command::Edit(ProjectEdit::MoveDevice {
            device: TARGET,
            before: Some(BETWEEN),
        }))
        .unwrap();
    assert_eq!(chain(&engine), [LIST, TARGET, BETWEEN, LAST]);
    engine.poll_events();
    assert_eq!(table(&engine, BETWEEN), ["/own", "/row"]);
    engine.execute(Command::Play).unwrap();
    until(&engine, |engine| table(engine, BETWEEN).len() == 3);
    assert_eq!(table(&engine, BETWEEN), ["/own", "/row", "/target"]);
    // Moved to the far left, only the clip's own messages reach the Monitor. It keeps its record:
    // the other rows stand still.
    engine
        .execute(Command::Edit(ProjectEdit::MoveDevice {
            device: BETWEEN,
            before: Some(LIST),
        }))
        .unwrap();
    // What left before the move was applied has reached it by then.
    std::thread::sleep(Duration::from_millis(100));
    engine.poll_events();
    let counts = |engine: &Engine| -> Vec<(String, u64)> {
        let rows = engine.monitor_table(BETWEEN, Instant::now()).unwrap();
        rows.into_iter()
            .map(|row| (row.address, row.count))
            .collect()
    };
    let moved = counts(&engine);
    until(&engine, |engine| counts(engine)[0].1 >= moved[0].1 + 3);
    let later = counts(&engine);
    assert_eq!(later[0].0, "/own");
    assert!(later[0].1 >= moved[0].1 + 3, "{later:?}");
    assert_eq!(later[1..], moved[1..], "nothing else reaches it");
    assert_eq!(table(&engine, LAST), ["/own", "/row", "/target"]);
}

/// A deleted device's messages stay in every Monitor. A new device never takes its id, so they
/// don't pass for the new one's; a device an undo brings back starts with no rows.
#[test]
fn a_new_device_never_takes_over_a_deleted_devices_rows() {
    let receiver = TestReceiver::bind().unwrap();
    let mut set = project(receiver.addr().port());
    // The list holds the highest id, which the next device made would take were ids given out again.
    const HIGH: DeviceId = DeviceId(11);
    set[TRACK].devices[0].id = HIGH;
    for event in &mut set[TRACK].slots[0].clip.as_mut().unwrap().events {
        if let HitRef::Event(reference) = &mut event.definition
            && reference.device == LIST
        {
            reference.device = HIGH;
        }
    }
    let mut engine = Engine::new(set).unwrap();
    let edit = |engine: &mut Engine, edit: ProjectEdit| {
        engine.execute(Command::Edit(edit)).unwrap();
    };
    let fire = |engine: &mut Engine| {
        engine
            .execute(Command::FireEvent {
                track: TRACK,
                event: EventRef {
                    device: HIGH,
                    key: EntryKey("t1".into()),
                },
            })
            .unwrap();
    };
    let bang = engine.project()[TRACK].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .events[1]
        .definition
        .event()
        .unwrap()
        .clone();
    engine.poll_events();
    fire(&mut engine);
    engine
        .execute(Command::FireEvent {
            track: TRACK,
            event: bang,
        })
        .unwrap();
    until(&engine, |e| table(e, LAST).len() == 2);
    assert_eq!(table(&engine, LAST), ["/row", "/target"]);

    let remove = ProjectEdit::RemoveDevices {
        devices: vec![HIGH],
    };
    edit(&mut engine, remove.clone());
    assert_eq!(
        table(&engine, LAST),
        ["/row", "/target"],
        "a deleted device's rows stay"
    );
    edit(
        &mut engine,
        ProjectEdit::AddDevice {
            track: TRACK,
            kind: NewDevice::Triggers,
            at: Some(ChainGap::Before(BETWEEN)),
        },
    );
    assert_ne!(chain(&engine)[0], HIGH, "the id is not given out again");
    assert_eq!(
        table(&engine, LAST),
        ["/row", "/target"],
        "they are still the deleted device's"
    );

    // Undone twice, the old list is back, and shows only what it sends from here.
    engine.execute(Command::Undo).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(chain(&engine)[0], HIGH);
    assert_eq!(table(&engine, LAST), ["/target"]);
    assert_eq!(log(&engine, LAST), ["/target"]);
    fire(&mut engine);
    until(&engine, |e| table(e, LAST).len() == 2);
    assert_eq!(table(&engine, LAST), ["/row", "/target"]);
    edit(&mut engine, remove);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(table(&engine, LAST), ["/target"]);
}
