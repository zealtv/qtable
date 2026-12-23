use super::*;
use crate::model::*;

fn sig(n: u16, d: u16) -> TimeSignature {
    TimeSignature::new(n, d).unwrap()
}

#[test]
fn hand_meter_applies_at_once_keeps_beats_and_pending_scene_and_changes_new_bar_launches() {
    let start = Instant::now();
    let mut project = super::super::tests::project(0.0, true);
    project.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    project.scenes[1].time_signature = Some(sig(7, 8));
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut stages = output_stage::OutputStages::new(
        &planner.project,
        parameter_controls::controls(&planner.project),
        start,
    );
    let mut sender = OscSender::new().unwrap();
    let (queue, events) = mpsc::sync_channel(64);
    let mut tx = EventSink::new(queue);
    let (commands, _rx) = CommandSender::channel();
    let resolver = Resolver::spawn(commands).unwrap();
    let reaper = reaper::Reaper::spawn().unwrap();
    let mut oneshots = oneshots::Queue::default();
    let mut streams = streams::Streams::new(streams::channel().1);
    let now = start + Duration::from_millis(2500); // beat 5
    let before = clock.beat_at(now).unwrap();
    let meter = clock.meter_at(before);
    assert_eq!(meter.bar_at(before), (1, BeatTime(960)));
    // A scene already waiting on beat 8 keeps that beat, despite the new grid.
    planner.launch_scene(SceneId(2), &mut clock, now).unwrap();
    let pending = clock.pending_change().unwrap();
    assert_eq!(pending.beat, BeatTime(7680));
    let command = SchedulerCommand::SetTimeSignature(sig(3, 4));
    assert_eq!(policy(&command), Policy::Epoch);
    assert!(apply(
        command,
        now,
        &mut planner,
        &mut clock,
        &mut stages,
        Io {
            sender: &mut sender,
            tx: &mut tx,
            resolver: &resolver,
            reaper: &reaper,
            oneshots: &mut oneshots,
            streams: &mut streams,
            activity: &Default::default(),
        }
    ));
    assert_eq!(clock.beat_at(now), Some(before));
    assert_eq!(planner.project.time_signature, sig(3, 4));
    let changed = clock.meter_at(before);
    assert_eq!(changed.signature, sig(3, 4));
    assert_eq!(
        (changed.origin, changed.bars_before),
        (meter.origin, meter.bars_before)
    );
    assert_eq!(changed.bar_at(before), (1, BeatTime(1920))); // 2.3.1 in 3/4
    assert_eq!(clock.pending_change(), Some(pending));
    assert_eq!(
        planner.launch(TrackId(1), 0, &mut clock, now).unwrap(),
        BeatTime(5760)
    );
    assert!(planner.settle(&mut clock, start + Duration::from_secs(4)));
    assert_eq!(
        clock.time_signature(),
        sig(7, 8),
        "waiting scene still wins"
    );
    assert!(
        events
            .try_iter()
            .all(|event| !matches!(event, SchedulerEvent::Error(_)))
    );

    // After a scene starts its own bar, a hand edit keeps that bar's origin and count too.
    let origin = clock.meter_at(BeatTime(7680));
    clock.set_time_signature(sig(5, 4));
    let changed = clock.meter_at(BeatTime(7680));
    assert_eq!(
        (changed.origin, changed.bars_before),
        (origin.origin, origin.bars_before)
    );
}
