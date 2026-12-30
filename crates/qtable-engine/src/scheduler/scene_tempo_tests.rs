//! A scene's tempo and signature apply at the beat its clips start (Live 12 manual, Session
//! View, read 2026-12-10), the beat runs on unbroken, and a new signature starts a bar grid there.
use super::*;
use crate::model::*;

const BAR_4_4: u64 = 3840;
/// 7/8: seven eighths, three and a half beats.
const BAR_7_8: u64 = 3360;

fn tempo(bpm: f64) -> Tempo {
    Tempo::new(bpm).unwrap()
}

fn signature(numerator: u16, denominator: u16) -> TimeSignature {
    TimeSignature::new(numerator, denominator).unwrap()
}

/// Scene A (120, 4/4) and scene B (90, 7/8), one clip each with hits at 0 and half a beat,
/// launched on the global one-bar grid.
fn project() -> Project {
    let mut project = tests::project(0.0, true);
    project.scenes[0].tempo = Some(tempo(120.0));
    project.scenes[0].time_signature = Some(signature(4, 4));
    project.scenes[1].tempo = Some(tempo(90.0));
    project.scenes[1].time_signature = Some(signature(7, 8));
    project
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn launching_b_changes_tempo_and_signature_at_its_boundary_and_bars_follow() {
    let start = Instant::now();
    let mut planner = Planner::new(project(), ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(clock.settle(start), "a launch from stop applies at once");
    assert_eq!(clock.tempo(), tempo(120.0));

    // Half a second in (beat 1), B waits for the next bar, at beat 4.
    planner
        .launch_scene(SceneId(2), &mut clock, start + ms(500))
        .unwrap();
    let change = clock
        .pending_change()
        .expect("B's change waits for its boundary");
    assert_eq!(change.beat, BeatTime(BAR_4_4));
    assert_eq!(
        planner
            .voices
            .iter()
            .find(|v| v.slot == 1)
            .map(|v| v.launch),
        Some(BeatTime(BAR_4_4)),
        "the change waits for the beat B's clips start"
    );
    assert_eq!(clock.tempo(), tempo(120.0), "not when pressed");
    assert_eq!(clock.instant_at(BeatTime(BAR_4_4)), Some(start + ms(2000)));

    // Planned before the boundary, B's hit half a beat after it is timed at 90 BPM: a third
    // of a second after the bar, not a quarter.
    let plan = planner.plan(&clock, start + ms(1900));
    let hit = plan
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
        .map(|e| e.at)
        .find(|at| *at > start + ms(2000))
        .expect("B's second hit is in the plan");
    let expected = start + ms(2000) + Duration::from_nanos(333_333_334);
    assert!(
        hit.max(expected) - hit.min(expected) <= Duration::from_nanos(2),
        "{:?}",
        hit - start
    );

    assert!(!clock.settle(start + ms(2000) - Duration::from_nanos(1)));
    assert!(clock.settle(start + ms(2000)));
    assert_eq!(clock.tempo(), tempo(90.0));
    assert_eq!(clock.time_signature(), signature(7, 8));
    // The beat runs on: two seconds at 90 BPM are three beats past the bar.
    assert_eq!(
        clock.beat_at(start + ms(4000)),
        Some(BeatTime(BAR_4_4 + 3 * 960))
    );

    // The next 7/8 bar starts three and a half beats after B's: a launch during it waits for
    // that bar, not for the 4/4 grid's beat 8.
    let launch = planner
        .launch(TrackId(1), 0, &mut clock, start + ms(2500))
        .unwrap();
    assert_eq!(launch, BeatTime(BAR_4_4 + BAR_7_8));
    assert_eq!(
        clock.meter_at(launch).bar_at(launch),
        (2, BeatTime::ZERO),
        "the third bar: one of 4/4, one of 7/8"
    );
}

#[test]
fn a_follow_action_from_b_to_a_changes_them_back() {
    let start = Instant::now();
    let mut project = project();
    project.scenes[1].follow_actions.actions.enabled = true;
    project.scenes[1].follow_actions.actions.action_a = FollowAction::Jump(SceneId(1));
    project.scenes[1].follow_actions.time = BeatTime(BAR_7_8);
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(2), &mut clock, start).unwrap();
    assert!(clock.settle(start));
    assert_eq!(
        (clock.tempo(), clock.time_signature()),
        (tempo(90.0), signature(7, 8))
    );

    // One 7/8 bar at 90 BPM: three and a half beats, 2 1/3 seconds.
    let due = clock.instant_at(BeatTime(BAR_7_8)).unwrap();
    assert_eq!(due - start, Duration::from_nanos(2_333_333_334));
    let plan = planner.plan(&clock, due - ms(100));
    let follow = plan
        .iter()
        .position(|e| matches!(e.action, PlannedAction::SceneFollow { .. }))
        .expect("the scene follow action is planned");
    assert_eq!(plan[follow].at, due);
    // A's hit half a beat after the jump is planned at 120 BPM, a quarter second on.
    let a_hit = plan[follow..]
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }) && e.at > due)
        .map(|e| e.at)
        .next()
        .expect("A's second hit follows in the same plan");
    assert_eq!(a_hit - due, ms(250));

    for event in &plan[..=follow] {
        planner.consume(event);
    }
    planner.adopt_transport_change(&mut clock);
    assert_eq!(planner.last_triggered_scene, Some(SceneId(1)));
    let change = clock
        .pending_change()
        .expect("A's change waits for its beat");
    assert_eq!(change.beat, BeatTime(BAR_7_8));
    assert!(clock.settle(due));
    assert_eq!(
        (clock.tempo(), clock.time_signature()),
        (tempo(120.0), signature(4, 4))
    );
    assert_eq!(clock.meter_at(BeatTime(BAR_7_8)).origin, BeatTime(BAR_7_8));
    // The new 4/4 grid counts from the jump: a launch just after it waits a whole 4/4 bar.
    let launch = planner
        .launch(TrackId(1), 1, &mut clock, due + ms(10))
        .unwrap();
    assert_eq!(launch, BeatTime(BAR_7_8 + BAR_4_4));
}

#[test]
fn a_scene_with_neither_changes_nothing_and_withdraws_a_waiting_change() {
    let start = Instant::now();
    let mut project = project();
    project.scenes[0].tempo = None;
    project.scenes[0].time_signature = None;
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::new(tempo(100.0), signature(3, 4));
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(!clock.settle(start));
    assert_eq!(clock.pending_change(), None);
    assert_eq!(
        (clock.tempo(), clock.time_signature()),
        (tempo(100.0), signature(3, 4))
    );
    assert_eq!(clock.scene_set().changes, 0);

    // B waits for the next 3/4 bar; launching A before it replaces B's launch and its change.
    planner
        .launch_scene(SceneId(2), &mut clock, start + ms(100))
        .unwrap();
    assert!(clock.pending_change().is_some());
    planner
        .launch_scene(SceneId(1), &mut clock, start + ms(200))
        .unwrap();
    assert_eq!(clock.pending_change(), None);
    assert!(!clock.settle(start + ms(5000)));
    assert_eq!(clock.tempo(), tempo(100.0));
}

#[test]
fn a_scene_launched_by_hand_for_later_withdraws_a_change_before_it() {
    let start = Instant::now();
    let mut project = project();
    // Scene A starts on the next four bars, scene B on the next bar, with a tempo only: a signature
    // would start A's grid at its own beat.
    project.scenes[1].time_signature = None;
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.quantisation = LaunchQuantisation::Value(QuantisationValue::Bars(4));
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(clock.settle(start));
    for (at, scene) in [(100, 2), (200, 1)] {
        let at = start + ms(at);
        planner
            .launch_scene(SceneId(scene), &mut clock, at)
            .unwrap();
    }
    let change = clock.pending_change().unwrap();
    assert_eq!(change.beat, BeatTime(4 * BAR_4_4));
    assert_eq!(clock.tempo_at(BeatTime(BAR_4_4)), tempo(120.0));
    // The planner takes it on the nanosecond it falls due.
    let due = start + ms(8000);
    assert!(!planner.settle(&mut clock, due - Duration::from_nanos(1)));
    assert!(planner.settle(&mut clock, due));
}

#[test]
fn a_scene_launched_while_stopped_changes_the_transport_at_once() {
    let start = Instant::now();
    let mut project = project();
    // A row of no clips leaves the transport stopped, and still sets tempo and signature.
    project.tracks[0].slots[1].clip = None;
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(2), &mut clock, start).unwrap();
    assert!(!clock.is_playing());
    assert_eq!(
        (clock.tempo(), clock.time_signature()),
        (tempo(90.0), signature(7, 8))
    );
    assert_eq!(clock.scene_set().changes, 1);
}

#[test]
fn a_launch_whose_grid_crosses_a_waiting_signature_change_starts_on_its_bar() {
    let start = Instant::now();
    let mut project = project();
    project.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(2));
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .quantisation = LaunchQuantisation::Value(QuantisationValue::Bars(4));
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(clock.settle(start));
    // B waits for the two-bar line at beat 8.
    planner
        .launch_scene(SceneId(2), &mut clock, start + ms(500))
        .unwrap();
    assert_eq!(clock.pending_change().unwrap().beat, BeatTime(2 * BAR_4_4));
    // A four-bar launch would wait for beat 16 on the 4/4 grid; the 7/8 grid begins at beat 8.
    let launch = planner
        .launch(TrackId(1), 0, &mut clock, start + ms(750))
        .unwrap();
    assert_eq!(launch, BeatTime(2 * BAR_4_4));
}

#[test]
fn a_delayed_hit_from_before_a_scene_change_still_sends_at_its_time() {
    // Hits on the beat, half a beat and three quarters of a beat after it. The hit three
    // quarters into the bar's last beat is 125 ms before B's change at beat 4 (two seconds in,
    // at 120 BPM): with a 150 ms delay it sends 25 ms after the change, once the clock runs
    // from the change on and has no instant for its beat. The planner keeps its deadline across
    // the change, as it does across a tempo set by hand. A negative delay sends B's first hits
    // before the change, by the change's instants.
    for delay in [150.0, 0.0, -100.0] {
        let mut project = project();
        project.tracks[0].delay_ms = delay;
        for slot in &mut project.tracks[0].slots[..2] {
            let clip = slot.clip.as_mut().unwrap();
            for (event, position) in clip.events.iter_mut().zip([0, 480, 720]) {
                event.position = BeatTime(position);
            }
        }
        project.validate().unwrap();
        let start = Instant::now();
        // The worker's base look-ahead.
        let mut planner = Planner::new(project, ms(12)).unwrap();
        let mut clock = InternalClock::default();
        planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
        // Run the worker's order at each millisecond: settle a change that has come due, then
        // send what is due.
        let mut sent = Vec::new();
        for step in 0..2_800 {
            let now = start + ms(step);
            if step == 500 {
                planner.launch_scene(SceneId(2), &mut clock, now).unwrap();
            }
            planner.settle(&mut clock, now);
            for event in planner.plan(&clock, now) {
                if event.at > now {
                    break;
                }
                if let PlannedAction::Send {
                    packet: Some(OscPacket::Message(message)),
                    ..
                } = &event.action
                {
                    sent.push((event.at - start, message.addr.clone(), event.voice));
                }
                planner.consume(&event);
                planner.adopt_transport_change(&mut clock);
            }
        }
        assert_eq!(clock.tempo(), tempo(90.0), "delay {delay}: B's tempo took");
        let near = |at: Duration, expected: f64| {
            let expected = Duration::from_secs_f64((expected + delay) / 1000.0);
            at.max(expected) - at.min(expected) <= Duration::from_micros(1)
        };
        // A's last beat (from 1,500 ms) and B's first (from 2,000 ms, a beat now 667 ms long).
        let around: Vec<_> = sent
            .iter()
            .filter(|(at, ..)| {
                near_or_after(*at, 1_500.0 + delay) && !near_or_after(*at, 2_600.0 + delay)
            })
            .collect();
        let expected = [
            (1_500.0, "/e0"),
            (1_750.0, "/e1"),
            (1_875.0, "/e2"),
            (2_000.0, "/e0"),
            (2_000.0 + 1_000.0 / 3.0, "/e1"),
            (2_500.0, "/e2"),
        ];
        assert_eq!(
            around.len(),
            expected.len(),
            "delay {delay}: every hit sends, A's last ones too: {around:?}"
        );
        for ((at, address, _), (time, want)) in around.iter().zip(expected) {
            assert_eq!(address, want, "delay {delay}: {around:?}");
            assert!(near(*at, time), "delay {delay}: {address} at {at:?}");
        }
        assert_ne!(around[2].2, around[3].2, "the last of A's voice, then B's");
    }
}

/// Whether `at` is at or after `ms` milliseconds, within a microsecond.
fn near_or_after(at: Duration, ms: f64) -> bool {
    at + Duration::from_micros(1) >= Duration::from_secs_f64(ms / 1000.0)
}
