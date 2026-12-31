//! Fast-forwarding past stale sends must match planning and dropping them one by one.
use super::tests::project;
use super::values::Values;
use super::*;
use crate::model::*;

const BOUND: Duration = Duration::from_millis(50);

fn playing(delay: f64, looping: bool) -> (Instant, InternalClock, Planner) {
    let mut planner = Planner::new(project(delay, looping), Duration::from_millis(12)).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    (start, clock, planner)
}

/// What the worker does without the shortcut: plan everything, drop what is stale.
fn drop_one_by_one(planner: &mut Planner, clock: &InternalClock, now: Instant) -> u64 {
    let mut dropped = 0;
    for event in planner.plan(clock, now) {
        let stale = now.saturating_duration_since(event.at) > BOUND;
        if stale && matches!(event.action, PlannedAction::Send { .. }) {
            dropped += 1;
            planner.consume(&event);
        }
    }
    dropped
}

fn upcoming(planner: &Planner, clock: &InternalClock, now: Instant) -> Vec<(Instant, u64, u64)> {
    planner
        .plan(clock, now)
        .iter()
        .map(|e| (e.at, e.voice, e.cursor))
        .collect()
}

#[test]
fn skipping_matches_dropping_for_looping_and_one_shot_clips_with_any_delay() {
    for looping in [true, false] {
        for delay in [0.0, -200.0, 300.0] {
            for stall_ms in [60, 400, 5_000, 61_234] {
                let (start, clock, mut slow) = playing(delay, looping);
                let mut fast = slow.clone();
                let now = start + Duration::from_millis(stall_ms);
                let expected = drop_one_by_one(&mut slow, &clock, now);
                let skipped = fast.skip_stale_sends(&clock, now, BOUND, &Values::default());
                let case = format!("looping {looping}, delay {delay}, stall {stall_ms} ms");
                assert_eq!(skipped, expected, "{case}");
                assert_eq!(
                    upcoming(&fast, &clock, now),
                    upcoming(&slow, &clock, now),
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn skipping_leaves_events_inside_the_bound_and_respects_stops() {
    let (start, clock, mut planner) = playing(0.0, true);
    // The 500 ms loop has events at 0, 250 and 250 ms.
    let now = start + Duration::from_millis(540);
    assert_eq!(
        planner.skip_stale_sends(&clock, now, BOUND, &Values::default()),
        3
    );
    assert_eq!(
        planner.skip_stale_sends(&clock, now, BOUND, &Values::default()),
        0
    );
    let now = start + Duration::from_millis(560);
    assert_eq!(
        planner.skip_stale_sends(&clock, now, BOUND, &Values::default()),
        1
    );
    // A pending stop at 250 ms ends the voice's sends, so later ones were never due.
    let (start, clock, mut planner) = playing(0.0, true);
    planner.stops.insert(
        TrackId(1),
        PendingStop {
            beat: BeatTime(480),
            scene: None,
            left: false,
            followed: None,
        },
    );
    let now = start + Duration::from_secs(10);
    assert_eq!(
        planner.skip_stale_sends(&clock, now, BOUND, &Values::default()),
        1
    );
}

#[test]
fn skipping_leaves_voices_with_tempo_deadlines_alone() {
    let (start, clock, mut planner) = playing(0.0, true);
    let id = planner.voices[0].id;
    planner
        .deadlines
        .insert((id, 0, crate::model::TrackId(201)), start);
    let now = start + Duration::from_secs(10);
    assert_eq!(
        planner.skip_stale_sends(&clock, now, BOUND, &Values::default()),
        0
    );
}

/// Track 1's one device, which the clip's hits are on.
fn device(planner: &Planner) -> DeviceId {
    planner.project.tracks[0].devices[0].id
}

/// As `drop_one_by_one`, asking Device On at each hit's beat as the worker does: what went by on a
/// device that was off would have sent nothing.
fn drop_what_would_send(
    planner: &mut Planner,
    clock: &InternalClock,
    now: Instant,
    values: &Values,
) -> u64 {
    let (device, mut dropped) = (device(planner), 0);
    for event in planner.plan(clock, now) {
        let stale = now.saturating_duration_since(event.at) > BOUND;
        if stale && let PlannedAction::Send { output, switch, .. } = &event.action {
            assert_eq!(*switch, Some((TrackId(1), device)));
            let delay = planner.project.send_delay_ms(TrackId(1), *output);
            dropped += u64::from(values.device_on(TrackId(1), device, event.at, delay));
            planner.consume(&event);
        }
    }
    dropped
}

#[test]
fn a_skipped_hit_on_a_device_that_is_off_is_no_drop() {
    for delay in [0.0, -200.0, 300.0] {
        for stall_ms in [400, 5_000, 61_234] {
            // Automation remembers a hand's earlier switch only for as long as a delay needs it.
            let by_hand = ("by hand", delay > 0.0);
            for (case, some) in [("off", false), ("switched by a lane", true), by_hand] {
                let (start, clock, mut fast) = playing(delay, true);
                let device = device(&fast);
                let mut values = Values::default();
                values.sync(&fast, &clock, start);
                let now = start + Duration::from_millis(stall_ms);
                let mut edited = (*fast.project).clone();
                // The hand turns it off in the stall: the hits before that would have gone.
                let at = match case {
                    "by hand" => start + Duration::from_millis(240),
                    _ => start,
                };
                if case == "switched by a lane" {
                    // On for the first half of each 960-tick loop, off for the second.
                    let clip = edited.tracks[0].slots[0].clip.as_mut().unwrap();
                    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                        region: None,
                        target: ArgumentRef {
                            device: DeviceRef::Chain(device),
                            parameter: ParameterKey(DEVICE_ON.into()),
                            field: FieldKey(DEVICE_ON_FIELD.into()),
                        },
                        points: vec![
                            Breakpoint::new(BeatTime(0), 1.0),
                            Breakpoint::new(BeatTime(240), 0.0),
                        ],
                    }));
                } else {
                    edited.tracks[0].devices[0].active = false;
                }
                fast.update_project(edited, &clock, at).unwrap();
                values.sync(&fast, &clock, at);
                let mut slow = fast.clone();
                let expected = drop_what_would_send(&mut slow, &clock, now, &values);
                let skipped = fast.skip_stale_sends(&clock, now, BOUND, &values);
                let case = format!("{case}, delay {delay}, stall {stall_ms} ms");
                assert_eq!(skipped, expected, "{case}");
                assert_eq!(skipped > 0, some, "{case}");
                assert_eq!(fast.late_drops.is_empty(), !some, "{case}");
                assert_eq!(
                    upcoming(&fast, &clock, now),
                    upcoming(&slow, &clock, now),
                    "{case}"
                );
            }
        }
    }
}

/// Too many to ask one by one: Device On at the last of them speaks for them all.
#[test]
fn a_stall_of_hours_counts_nothing_for_a_device_that_is_off() {
    for on in [true, false] {
        let (start, clock, mut planner) = playing(0.0, true);
        let mut project = (*planner.project).clone();
        project.tracks[0].devices[0].active = on;
        planner.update_project(project, &clock, start).unwrap();
        let mut values = Values::default();
        values.sync(&planner, &clock, start);
        let now = start + Duration::from_secs(4 * 3600);
        let skipped = planner.skip_stale_sends(&clock, now, BOUND, &values);
        assert_eq!(skipped > 2 * 4096, on, "{skipped}");
        assert_eq!(skipped == 0, !on, "{skipped}");
    }
}
