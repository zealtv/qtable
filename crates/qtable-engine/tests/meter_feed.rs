//! The meter feed through the engine: always on, a count per strip from the first send, the
//! tables only for the kind chosen, and groups, Outputs and Main summing what reaches them.
use qtable_engine::engine::{Command, Engine};
use qtable_engine::meter::{MAX_ADDRESSES, MeterKind, Meters};
use qtable_engine::model::*;
use qtable_engine::sent::MessageKind;
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const OUT: TrackId = TrackId(1001);
const GROUP: TrackId = TrackId(100);
const MAIN: TrackId = TrackId(0);

/// A one-bar clip of sixteenths, each step to its own address when `spread`, else one.
fn sixteenths(definitions: &mut Definitions, id: u64, route: Route, spread: bool) -> Track {
    let mut track = Track::new(TrackId(id), "hits", 2);
    track.route = route;
    let mut events = Vec::new();
    for step in 0..16u64 {
        let address = if spread {
            format!("/hit/{id}/{step:02}")
        } else {
            format!("/hit/{id}")
        };
        let definition =
            track.ensure_event(definitions, OscAddress::Relative(address), &[], || {
                DeviceId(id)
            });
        events.push(Event {
            position: BeatTime(step * 240),
            definition: definition.into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        });
    }
    let mut clip = Clip::new(ClipId(id), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = events;
    track.slots[0].clip = Some(clip);
    track
}

/// Tracks 1 and 2 in a group sent to OUT; track 3 alone, sent to Main. All to one receiver.
fn project(port: u16, spread: bool) -> Project {
    let mut definitions = Definitions::default();
    let mut group = Track::new_group(GROUP, "group", 2);
    group.route = Route::single(OUT);
    let mut one = sixteenths(&mut definitions, 1, Route::Group, spread);
    let mut two = sixteenths(&mut definitions, 2, Route::Group, spread);
    one.group = Some(GROUP);
    two.group = Some(GROUP);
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
            group,
            one,
            two,
            sixteenths(&mut definitions, 3, Route::single(MAIN), spread),
        ],
        outputs: vec![Track::new_output(OUT, "rx", "127.0.0.1", port)],
        definitions,
        ..Project::default()
    };
    project.main.destination_mut().unwrap().port = port;
    project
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

/// The snapshot's meters once `done` holds of them, or after three seconds.
fn meters_until(engine: &Engine, done: impl Fn(&Meters) -> bool) -> Meters {
    let by = Instant::now() + Duration::from_secs(3);
    loop {
        let meters = engine.snapshot().meters;
        if done(&meters) || Instant::now() > by {
            return meters;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn sent(meters: &Meters, strip: TrackId) -> u64 {
    meters.strip(strip).map_or(0, |m| m.events + m.parameters)
}

#[test]
fn the_meter_counts_from_the_first_send_with_nobody_watching() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), false)).unwrap();
    assert_eq!(engine.meter_kind(), MeterKind::PeakFlow, "the default");
    assert!(engine.snapshot().meters.strips.is_empty(), "idle: nothing");
    play(&mut engine);
    let meters = meters_until(&engine, |m| sent(m, TrackId(1)) >= 4 && sent(m, MAIN) >= 4);
    assert_eq!(meters.kind, MeterKind::PeakFlow);
    let one = meters.strip(TrackId(1)).expect("track 1 sent");
    assert!(
        one.events >= 4 && one.parameters == 0,
        "clip hits are events"
    );
    assert!(one.last_send.is_some());
    // Peak and flow draws from counts alone: no tables.
    assert!(one.bands.is_empty() && one.other.is_none() && one.marks.is_empty());
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn groups_outputs_and_main_sum_what_reaches_them() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), false)).unwrap();
    play(&mut engine);
    engine.poll_events();
    let all =
        |m: &Meters| sent(m, TrackId(1)) >= 4 && sent(m, TrackId(2)) >= 4 && sent(m, MAIN) >= 4;
    meters_until(&engine, all);
    engine.execute(Command::Stop).unwrap();
    // Let the last sends publish, then read a settled snapshot.
    std::thread::sleep(Duration::from_millis(100));
    let meters = engine.snapshot().meters;
    let (one, two, three) = (
        sent(&meters, TrackId(1)),
        sent(&meters, TrackId(2)),
        sent(&meters, TrackId(3)),
    );
    assert!(one > 0 && two > 0 && three > 0);
    assert_eq!(
        sent(&meters, GROUP),
        one + two,
        "a group sums its descendants"
    );
    assert_eq!(
        sent(&meters, OUT),
        one + two,
        "OUT receives the group's tracks"
    );
    assert_eq!(sent(&meters, MAIN), three, "Main receives track 3");
}

#[test]
fn address_bands_bound_a_strip_at_sixteen_and_fold_the_rest_into_other() {
    let receiver = TestReceiver::bind().unwrap();
    // Each track sends 16 addresses of its own: a track fits, the group's 32 don't.
    let mut engine = Engine::new(project(receiver.addr().port(), true)).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    play(&mut engine);
    let meters = meters_until(&engine, |m| {
        m.kind == MeterKind::AddressBands && sent(m, TrackId(1)) >= 20 && sent(m, TrackId(2)) >= 20
    });
    engine.execute(Command::Stop).unwrap();
    let one = meters.strip(TrackId(1)).unwrap();
    assert_eq!(one.bands.len(), 16, "a track's own sixteen all fit");
    assert!(one.other.is_none());
    assert!(one.bands.iter().all(|b| b.kind == MessageKind::Event));
    assert!(
        one.bands.windows(2).all(|w| w[0].address <= w[1].address),
        "sorted by address"
    );
    let group = meters.strip(GROUP).unwrap();
    assert_eq!(
        group.bands.len(),
        MAX_ADDRESSES,
        "32 addresses: the bound holds"
    );
    let other = group.other.as_ref().expect("past sixteen the rest folds");
    assert!(other.count > 0);
    let kept: u64 = group.bands.iter().map(|b| b.count).sum();
    assert_eq!(kept + other.count, group.events, "the fold loses nothing");
    assert!(group.marks.is_empty(), "bands keep no raster");
}

#[test]
fn raster_gathers_marks_only_while_it_is_the_kind_in_use() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), false)).unwrap();
    engine.set_meter_kind(MeterKind::RasterScope);
    play(&mut engine);
    let meters = meters_until(&engine, |m| {
        m.strip(TrackId(1)).is_some_and(|s| s.marks.len() >= 4)
    });
    let one = meters.strip(TrackId(1)).unwrap();
    assert!(one.marks.len() >= 4);
    assert_eq!(one.bands.len(), 1, "one address, one row");
    assert!(
        one.marks
            .iter()
            .all(|m| m.row == 0 && m.kind == MessageKind::Event)
    );
    // Back to Peak and flow: the tables go, the counts stay.
    engine.set_meter_kind(MeterKind::PeakFlow);
    let after = meters_until(&engine, |m| {
        m.kind == MeterKind::PeakFlow && m.strip(TrackId(1)).is_some_and(|s| s.marks.is_empty())
    });
    let one = after.strip(TrackId(1)).unwrap();
    assert!(one.bands.is_empty() && one.marks.is_empty());
    assert!(one.events >= 4);
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn a_message_in_the_monitors_log_carries_its_kind_too() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), false)).unwrap();
    let _watch = engine.watch_sent();
    play(&mut engine);
    let by = Instant::now() + Duration::from_secs(3);
    loop {
        engine.poll_events();
        let newest = engine.sent_recent(&qtable_engine::sent::SentScope::All, 1);
        if let Some(message) = newest.first() {
            assert_eq!(message.kind, MessageKind::Event);
            break;
        }
        assert!(Instant::now() < by, "nothing was logged");
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn the_meter_kind_survives_loading_a_project() {
    let receiver = TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    let mut engine = Engine::new(project(port, true)).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    engine
        .execute(Command::LoadProject(project(port, true)))
        .unwrap();
    assert_eq!(
        engine.meter_kind(),
        MeterKind::AddressBands,
        "New and Open keep the choice"
    );
    // And the new scheduler gathers by it: bands appear without choosing again.
    play(&mut engine);
    let meters = meters_until(&engine, |m| {
        m.strip(TrackId(1)).is_some_and(|s| !s.bands.is_empty())
    });
    engine.execute(Command::Stop).unwrap();
    assert_eq!(meters.kind, MeterKind::AddressBands);
    assert!(!meters.strip(TrackId(1)).unwrap().bands.is_empty());
}

#[test]
fn a_focused_strip_lists_its_addresses_under_peak_and_flow_and_only_it() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), true)).unwrap();
    assert_eq!(engine.meter_kind(), MeterKind::PeakFlow);
    // The popup of the group is open: its lanes (tracks 1 and 2) keep a table.
    engine.set_meter_focus(Some(GROUP));
    play(&mut engine);
    let meters = meters_until(&engine, |m| {
        m.strip(GROUP).is_some_and(|g| g.events >= 24) && sent(m, TrackId(3)) >= 4
    });
    let group = meters.strip(GROUP).unwrap();
    assert_eq!(meters.kind, MeterKind::PeakFlow);
    assert_eq!(group.bands.len(), MAX_ADDRESSES, "the bound holds");
    assert!(group.other.is_some(), "32 addresses past sixteen fold");
    assert!(group.bands.windows(2).all(|w| w[0].address <= w[1].address));
    assert!(group.recent > 0 && group.recent_events == group.recent);
    // Track 3 is another strip's lane: counts, no table.
    let three = meters.strip(TrackId(3)).unwrap();
    assert!(three.events >= 4 && three.bands.is_empty() && three.other.is_none());
    // Closed: the tables go, the counts stay.
    engine.set_meter_focus(None);
    let after = meters_until(&engine, |m| {
        m.strip(GROUP).is_some_and(|g| g.bands.is_empty())
    });
    let group = after.strip(GROUP).unwrap();
    assert!(group.bands.is_empty() && group.other.is_none());
    assert!(group.events >= 24);
    engine.execute(Command::Stop).unwrap();
}
