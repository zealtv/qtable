//! Every sent message names what sent it: a parameter its control, a clip event its clip and the
//! device whose event it hit, an event pressed by hand its control. The Monitor's copy
//! (`SentMessage::source`) and each band of the meter feed carry it, through the real worker and
//! a real socket.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::meter::{Band, MeterKind};
use qtable_engine::model::*;
use qtable_engine::sent::{SentMessage, SentScope};
use qtable_engine::source::Source;
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(2);

/// One track to one Output: a one-event clip in slot 0 (not looping), and a probe whose Level
/// is a parameter control of the track.
fn project(receiver: &TestReceiver) -> (Project, EventRef) {
    let mut track = Track::new(TRACK, "Track", 1).with_probe();
    track.route = Route::single(OUT);
    track.set_probe_on(true);
    track.path = Path::new("/track").unwrap();
    let mut clip = Clip::new(ClipId(7), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let mut definitions = Definitions::default();
    let hit = track.hit(
        &mut definitions,
        BeatTime::ZERO,
        OscAddress::Relative("/cue".into()),
        vec![OscArgument::Float(0.5)],
        || DeviceId(1),
    );
    clip.events.push(hit.clone());
    track.slots[0].clip = Some(clip);
    let mut output = Track::new_output(OUT, "Out", "127.0.0.1", receiver.addr().port())
        .with_path("/out")
        .with_probe();
    output.set_probe_on(false);
    (
        Project {
            tracks: vec![track],
            outputs: vec![output],
            scenes: vec![Scene {
                id: SceneId(1),
                name: "Scene".into(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            }],
            definitions,
            ..Project::default()
        },
        hit.definition.event().unwrap().clone(),
    )
}

/// The Monitor's log once a message at `address` is in it, or after three seconds.
fn logged(engine: &mut Engine, address: &str) -> Option<SentMessage> {
    let by = Instant::now() + Duration::from_secs(3);
    loop {
        engine.poll_events();
        let found = engine
            .sent_recent(&SentScope::All, 200)
            .into_iter()
            .find(|message| message.address == address);
        if found.is_some() || Instant::now() > by {
            return found;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The band for `address` on `strip`, once the feed has published one.
fn band(engine: &Engine, strip: TrackId, address: &str) -> Option<Band> {
    let by = Instant::now() + Duration::from_secs(3);
    loop {
        let found = engine.snapshot().meters.strip(strip).and_then(|meter| {
            meter
                .bands
                .iter()
                .find(|band| &*band.address == address)
                .cloned()
        });
        if found.is_some() || Instant::now() > by {
            return found;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_clip_event_names_its_clip_in_the_log_and_the_meter_feed() {
    let receiver = TestReceiver::bind().unwrap();
    let (p, event) = project(&receiver);
    let mut engine = Engine::new(p).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    let _watch = engine.watch_sent();
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    engine.execute(Command::Play).unwrap();
    // The hit plays the Surface's event, so its source names the Surface too: a track Monitor
    // leaves out what a device to its right sends (decided 2026-12-21).
    let clip = Source::hit(TRACK, ClipId(7), 0, Some(event.device));
    assert!(clip.is_device(TRACK, event.device));
    let message = logged(&mut engine, "/out/track/cue").expect("the clip's event was logged");
    assert_eq!(message.source, clip);
    assert_eq!(message.track, Some(TRACK));
    let band = band(&engine, TRACK, "/out/track/cue").expect("the feed has a band for it");
    assert_eq!(band.source, clip);
    engine.execute(Command::Stop).unwrap();
}

#[test]
fn a_parameter_send_names_its_control_in_the_log_and_the_meter_feed() {
    let receiver = TestReceiver::bind().unwrap();
    let (p, _) = project(&receiver);
    let mut engine = Engine::new(p).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    let _watch = engine.watch_sent();
    engine
        .execute(Command::Edit(ProjectEdit::set_level(TRACK, 0.4)))
        .unwrap();
    let level = ParameterRef::probe_level(TRACK).source();
    let message = logged(&mut engine, "/out/track/level").expect("the Level's send was logged");
    assert_eq!(message.source, level);
    assert_eq!(message.track, Some(TRACK));
    assert!(matches!(message.source, Source::Parameter { .. }));
    let band = band(&engine, TRACK, "/out/track/level").expect("the feed has a band for it");
    assert_eq!(band.source, level);
}

#[test]
fn an_event_pressed_by_hand_names_its_control() {
    let receiver = TestReceiver::bind().unwrap();
    let (p, event) = project(&receiver);
    let mut engine = Engine::new(p).unwrap();
    engine.set_meter_kind(MeterKind::AddressBands);
    let _watch = engine.watch_sent();
    engine
        .execute(Command::FireEvent {
            track: TRACK,
            event: event.clone(),
        })
        .unwrap();
    let control = Source::control(TRACK, &event);
    let message = logged(&mut engine, "/out/track/cue").expect("the press was logged");
    assert_eq!(message.source, control);
    assert_eq!(message.track, Some(TRACK));
    assert_ne!(message.source, Source::clip(TRACK, ClipId(7), 0));
    let band = band(&engine, TRACK, "/out/track/cue").expect("the feed has a band for it");
    assert_eq!(band.source, control);
}
