//! What the tap copies from the output stage: the track behind each message, for frames, plain
//! clip events and the events a bundle held back.
use super::*;
use crate::sent::{SentLog, SentScope, channel};
use std::cell::Cell;

fn tapped(rig: &mut Rig, on: bool) -> SentLog {
    let (tap, log) = channel(crate::sent::QUEUE);
    log.switch().set(on);
    rig.sender.set_tap(tap);
    log
}

fn sent(log: &mut SentLog) -> Vec<(String, Option<TrackId>)> {
    log.drain();
    log.recent(&SentScope::All, usize::MAX)
        .into_iter()
        .rev()
        .map(|sent| (sent.address, sent.track))
        .collect()
}

#[test]
fn a_frame_copies_each_message_with_the_control_behind_it() {
    let mut p = with_stage(many(3, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, true);
    rig.update(&p, 0);
    levels(&mut p, 0.5);
    rig.update(&p, 1);
    assert_eq!(rig.datagrams(&p, 20).len(), 1, "one bundle");
    log.drain();
    let sources: Vec<_> = log
        .recent(&SentScope::All, usize::MAX)
        .into_iter()
        .rev()
        .map(|sent| sent.source)
        .collect();
    let levels: Vec<_> = (1..=3)
        .map(|track| ParameterRef::probe_level(TrackId(track)).source())
        .collect();
    assert_eq!(sources, levels, "each value names the Level it is");
}

#[test]
fn a_frame_copies_each_message_with_the_parameter_track_behind_it() {
    let mut p = with_stage(many(3, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, true);
    rig.update(&p, 0);
    levels(&mut p, 0.5);
    rig.update(&p, 1);
    assert_eq!(rig.datagrams(&p, 20).len(), 1, "one bundle");
    assert_eq!(
        sent(&mut log),
        [
            ("/level".into(), Some(TrackId(1))),
            ("/level".into(), Some(TrackId(2))),
            ("/level".into(), Some(TrackId(3))),
        ]
    );
}

#[test]
fn a_plain_clip_event_copies_with_its_track_and_asks_for_it_only_while_tapped() {
    let p = many(1, SendMode::Continuous);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, false);
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut tx = EventSink::new(tx);
    let asked = Cell::new(0);
    let mut hit = |rig: &mut Rig| {
        let at = Instant::now();
        rig.stages
            .event(
                &mut rig.sender,
                &mut tx,
                &p.outputs[0],
                &event_packet(1.0),
                at,
                at,
                &|| {
                    asked.set(asked.get() + 1);
                    Some(clip(7))
                },
            )
            .unwrap();
    };
    hit(&mut rig);
    assert_eq!(asked.get(), 0, "tap off: the send does no lookup for it");
    assert!(sent(&mut log).is_empty());
    log.switch().set(true);
    hit(&mut rig);
    assert_eq!(asked.get(), 1);
    assert_eq!(sent(&mut log), [("/event".into(), Some(TrackId(7)))]);
}

#[test]
fn held_bundle_events_flush_with_the_track_each_came_from() {
    let p = with_stage(many(1, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, true);
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut tx = EventSink::new(tx);
    let due = Instant::now();
    for (value, source) in [(1.0, Some(clip(4))), (2.0, Some(clip(5))), (3.0, None)] {
        rig.stages
            .event(
                &mut rig.sender,
                &mut tx,
                &p.outputs[0],
                &event_packet(value),
                due,
                due,
                &|| source,
            )
            .unwrap();
    }
    assert!(sent(&mut log).is_empty(), "held events have not left");
    rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
    assert_eq!(rig.read().len(), 1, "one bundle");
    assert_eq!(
        sent(&mut log),
        [
            ("/event".into(), Some(TrackId(4))),
            ("/event".into(), Some(TrackId(5))),
            ("/event".into(), None),
        ]
    );
}

#[test]
fn a_held_event_with_no_source_flushes_as_the_outputs_own_and_the_others_keep_theirs() {
    let p = with_stage(many(1, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, true);
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut tx = EventSink::new(tx);
    let due = Instant::now();
    for source in [Some(clip(4)), None, Some(clip(5))] {
        rig.stages
            .event(
                &mut rig.sender,
                &mut tx,
                &p.outputs[0],
                &event_packet(1.0),
                due,
                due,
                &|| source,
            )
            .unwrap();
    }
    rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
    log.drain();
    let sources: Vec<_> = log
        .recent(&SentScope::All, 10)
        .into_iter()
        .rev()
        .map(|message| message.source)
        .collect();
    assert_eq!(
        sources,
        [clip(4), Source::Output(p.outputs[0].id), clip(5)],
        "a send no site named is the Output's own, in its place in the bundle"
    );
}

#[test]
fn a_plain_clip_event_copies_with_the_clip_the_site_named() {
    let p = many(1, SendMode::Continuous);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, true);
    let (tx, _rx) = mpsc::sync_channel(100);
    let at = Instant::now();
    rig.stages
        .event(
            &mut rig.sender,
            &mut EventSink::new(tx),
            &p.outputs[0],
            &event_packet(1.0),
            at,
            at,
            &|| Some(clip(7)),
        )
        .unwrap();
    log.drain();
    let copies = log.recent(&SentScope::All, 10);
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].source, clip(7));
    assert_eq!(copies[0].track, Some(TrackId(7)));
}

#[test]
fn a_held_event_always_asks_for_its_track_so_a_late_tap_still_names_it() {
    let p = with_stage(many(1, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, false);
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut tx = EventSink::new(tx);
    let due = Instant::now();
    let asked = Cell::new(0);
    let mut hold = |rig: &mut Rig| {
        rig.stages
            .event(
                &mut rig.sender,
                &mut tx,
                &p.outputs[0],
                &event_packet(1.0),
                due,
                due,
                &|| {
                    asked.set(asked.get() + 1);
                    Some(clip(7))
                },
            )
            .unwrap();
    };
    hold(&mut rig);
    assert_eq!(asked.get(), 1, "the meters want every send's track");
    log.switch().set(true);
    hold(&mut rig);
    assert_eq!(asked.get(), 2);
    rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
    // The tap went on while the first was held, and both carry their track.
    assert_eq!(
        sent(&mut log),
        [
            ("/event".into(), Some(TrackId(7))),
            ("/event".into(), Some(TrackId(7)))
        ]
    );
}

#[test]
fn holding_events_reuses_the_track_list_once_it_has_grown() {
    let p = with_stage(many(1, SendMode::Continuous), |stage| stage.bundle = true);
    let mut rig = Rig::new(&p);
    let mut log = tapped(&mut rig, false);
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut tx = EventSink::new(tx);
    let due = Instant::now();
    let output = p.outputs[0].id;
    let hold = |rig: &mut Rig, tx: &mut EventSink| {
        for _ in 0..3 {
            rig.stages
                .event(
                    &mut rig.sender,
                    tx,
                    &p.outputs[0],
                    &event_packet(1.0),
                    due,
                    due,
                    &|| Some(clip(7)),
                )
                .unwrap();
        }
    };
    hold(&mut rig, &mut tx);
    rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
    let room = |rig: &Rig| {
        rig.stages
            .stages
            .iter()
            .find(|s| s.output == output)
            .map(|s| (s.held_sources.len(), s.held_sources.capacity()))
            .unwrap()
    };
    let (len, capacity) = room(&rig);
    assert_eq!(len, 0);
    assert!(capacity >= 3, "the flush kept the list's room");
    hold(&mut rig, &mut tx);
    assert_eq!(room(&rig), (3, capacity), "holding again allocated nothing");
    rig.stages.flush_events(&p, &mut rig.sender, &mut tx, None);
    assert_eq!(sent(&mut log), [], "nothing is logged while the tap is off");
}
