//! What the meter feed hears from the output stage: a frame's messages are parameters, a clip's
//! hits and the events a bundle held back are events, each with the track behind it, with the
//! Monitor's tap never switched on.
use super::*;
use crate::meter::{MeterReader, Meters, Moved, channel};

fn metered(rig: &mut Rig) -> MeterReader {
    let (tap, reader) = channel();
    rig.sender.set_meter(tap);
    reader
}

fn read(rig: &mut Rig, reader: &MeterReader, p: &Project) -> Meters {
    // Publish as the worker's pass would, a moment on.
    let later = Instant::now() + Duration::from_secs(1);
    rig.sender.publish_meter(later, false);
    reader.read(p, &Moved::default(), later)
}

#[test]
fn a_frame_counts_as_parameters_for_each_track_behind_its_messages() {
    let mut p = with_stage(many(3, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let reader = metered(&mut rig);
    rig.update(&p, 0);
    levels(&mut p, 0.5);
    rig.update(&p, 1);
    assert_eq!(rig.datagrams(&p, 20).len(), 1, "one bundle of three");
    let meters = read(&mut rig, &reader, &p);
    for track in [1, 2, 3] {
        let strip = meters.strip(TrackId(track)).expect("each track sent");
        assert_eq!((strip.events, strip.parameters), (0, 1), "track {track}");
    }
    let output = meters.strip(TrackId(100)).unwrap();
    assert_eq!((output.events, output.parameters), (0, 3));
}

#[test]
fn clip_events_count_as_events_plain_or_held_in_a_bundle() {
    for bundle in [false, true] {
        let p = with_stage(many(1, SendMode::Continuous), |stage| stage.bundle = bundle);
        let mut rig = Rig::new(&p);
        let reader = metered(&mut rig);
        let (tx, _rx) = mpsc::sync_channel(100);
        let mut tx = EventSink::new(tx);
        let due = Instant::now();
        for _ in 0..3 {
            rig.stages
                .event(
                    &mut rig.sender,
                    &mut tx,
                    &p.outputs[0],
                    &event_packet(1.0),
                    due,
                    due,
                    &|| Some(clip(1)),
                )
                .unwrap();
        }
        rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
        let meters = read(&mut rig, &reader, &p);
        let strip = meters.strip(TrackId(1)).expect("the track sent");
        assert_eq!(
            (strip.events, strip.parameters),
            (3, 0),
            "bundle {bundle}: held events reach the meter with their track"
        );
    }
}

#[test]
fn an_inactive_output_sends_nothing_and_the_meter_hears_nothing() {
    let mut p = many(1, SendMode::Continuous);
    p.outputs[0].mixer.active = false;
    let mut rig = Rig::new(&p);
    let reader = metered(&mut rig);
    let at = Instant::now();
    let (tx, _rx) = mpsc::sync_channel(100);
    rig.stages
        .event(
            &mut rig.sender,
            &mut EventSink::new(tx),
            &p.outputs[0],
            &event_packet(1.0),
            at,
            at,
            &|| Some(clip(1)),
        )
        .unwrap();
    assert!(read(&mut rig, &reader, &p).strips.is_empty());
}
