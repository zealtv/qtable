//! A stall that spans a scene's tempo change, on a real worker stepped by hand: what a parameter
//! holds outlives the clips that ended before the change and are handled after it.
use std::sync::mpsc;

use super::*;
use crate::clock::TransportChange;
use crate::model::*;

const TRACK: TrackId = TrackId(1);
const STORED: f64 = 0.3;
const DRIVEN: f64 = 0.8;
const LATE: f64 = 0.6;

fn level() -> FieldRef {
    ArgumentRef::probe_level(TRACK).on(TRACK)
}

/// At 120 BPM, a one-beat clip whose envelope sets Level to `DRIVEN`, and two tracks whose clips
/// play once, to 750 and 875 ms.
fn project(looping: bool) -> Project {
    let mut p = crate::scheduler::tests::project(0.0, false);
    p.tempo = Tempo::new(120.0).unwrap();
    p.tracks[0].set_probe_on(true);
    p.tracks[0].probe_mut().level = STORED;
    for clip in p.tracks[0].slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
        clip.events.clear();
    }
    for (id, end) in [(2, 1440), (3, 1680)] {
        let mut track = crate::scheduler::tests::copy_track(&p.tracks[0], TrackId(id));
        for (slot, clip) in (0..).zip(track.slots.iter_mut().filter_map(|s| s.clip.as_mut())) {
            clip.id = ClipId(10 * id + slot);
            clip.end = BeatTime(end);
            clip.loop_end = BeatTime(end);
        }
        p.tracks.push(track);
    }
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.looping = looping;
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef::probe_level(TRACK),
        points: vec![Breakpoint::new(BeatTime(0), DRIVEN)],
    }));
    p.validate().unwrap();
    p
}

/// Level after passes at each of `passes` (ms), and how many lifecycle events the last one took.
/// A scene sets 60 BPM from beat 2 (1000 ms). With `hand`, a hand overrides the envelope at
/// 100 ms.
fn level_after(
    looping: bool,
    hand: bool,
    passes: &'static [u64],
) -> (Option<(f64, AutomationState)>, usize) {
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project(looping),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let t0 = Instant::now();
            worker.clock.play(t0);
            for track in [1, 2, 3].map(TrackId) {
                worker.planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
            }
            worker.clock.schedule(TransportChange {
                beat: BeatTime(2 * 960),
                tempo: Some(Tempo::new(60.0).unwrap()),
                signature: None,
            });
            worker
                .stages
                .sync_automation(&worker.planner, &worker.clock, t0);
            if hand {
                worker.stages.sync_automation_control(
                    &worker.planner,
                    &worker.clock,
                    t0 + Duration::from_millis(100),
                    &[level()],
                    None,
                );
            }
            let mut handled = 0;
            for &ms in passes {
                handled = 0;
                let now = t0 + Duration::from_millis(ms);
                worker.open_pass(now);
                while worker.pending.front().is_some_and(|event| event.at <= now) {
                    let event = worker.pending.pop_front().unwrap();
                    handled += usize::from(!matches!(
                        event.action,
                        PlannedAction::Send { .. } | PlannedAction::Automate { .. }
                    ));
                    worker.dispatch_clip(event, false);
                    worker.open_pass(now);
                }
            }
            let at = t0 + Duration::from_millis(*passes.last().unwrap());
            let values = worker.stages.values().values(at);
            let level = values.iter().find(|v| v.field == level());
            let _ = results.send((level.map(|v| (v.value, v.state)), handled));
        },
    )
    .unwrap();
    let outcome = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    outcome
}

const IN_TIME: &[u64] = &[0, 600, 760, 900, 1100];
const STALLED: &[u64] = &[0, 600, 1100];

#[test]
fn a_held_value_outlives_a_stall_across_a_tempo_change() {
    let held = Some((DRIVEN, AutomationState::Held));
    assert_eq!(level_after(false, false, IN_TIME), (held, 0), "in time");
    assert_eq!(level_after(false, false, STALLED), (held, 2), "stalled");
}

#[test]
fn a_hands_override_outlives_a_stall_across_a_tempo_change() {
    let by_hand = Some((STORED, AutomationState::Overridden));
    assert_eq!(level_after(true, true, IN_TIME), (by_hand, 0), "in time");
    assert_eq!(level_after(true, true, STALLED), (by_hand, 2), "stalled");
}

/// Level of the clip that ends at 750 ms.
fn late_level() -> FieldRef {
    ArgumentRef::probe_level(TrackId(2)).on(TrackId(2))
}

/// `project`, the clip that ends at 750 ms driving its own Level from 0.2 up to `LATE`.
fn project_ending_late(looping: bool) -> Project {
    let mut p = project(looping);
    let point = |time, value| Breakpoint::new(BeatTime(time), value);
    p.tracks[1].set_probe_on(true);
    let clip = p.tracks[1].slots[0].clip.as_mut().unwrap();
    clip.lanes.retain(|lane| !matches!(lane, Lane::Envelope(_)));
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef::probe_level(TrackId(2)),
        points: vec![point(0, 0.2), point(1440, LATE)],
    }));
    p.validate().unwrap();
    p
}

/// Level, the late clip's level, and how many clips' ends were overdue.
type After = (
    Option<(f64, AutomationState)>,
    Option<(f64, AutomationState)>,
    usize,
);

/// Level once the worker's own loop has run after a stall from 600 to 1060 ms, in which a hand sent
/// `commands`. `passes` (ms) are stepped before the loop starts. With it, the level of the
/// clip that ends at 750 ms, and how many ends the loop finds overdue, which the commands may
/// overtake: only sends and runs hold a command back.
fn level_after_commands(
    hand: bool,
    passes: &'static [u64],
    commands: Vec<SchedulerCommand>,
) -> After {
    let (overdue, found) = mpsc::channel();
    let (sent, all_sent) = mpsc::channel();
    let handle = spawn_running(
        project_ending_late(hand),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            all_sent.recv().unwrap();
            let t0 = Instant::now() - Duration::from_millis(1060);
            worker.clock.play(t0);
            for track in [1, 2, 3].map(TrackId) {
                worker.planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
            }
            worker
                .stages
                .sync_automation(&worker.planner, &worker.clock, t0);
            if hand {
                worker.stages.sync_automation_control(
                    &worker.planner,
                    &worker.clock,
                    t0 + Duration::from_millis(100),
                    &[level()],
                    None,
                );
            }
            for &ms in passes {
                let now = t0 + Duration::from_millis(ms);
                worker.open_pass(now);
                while worker.pending.front().is_some_and(|event| event.at <= now) {
                    let event = worker.pending.pop_front().unwrap();
                    worker.dispatch_clip(event, false);
                    worker.open_pass(now);
                }
            }
            let now = Instant::now();
            worker.open_pass(now);
            let ends = worker.pending.iter().filter(|event| event.at <= now);
            let _ = overdue.send(
                ends.filter(|event| {
                    !matches!(
                        event.action,
                        PlannedAction::Send { .. } | PlannedAction::Automate { .. }
                    )
                })
                .count(),
            );
            worker.run();
        },
    )
    .unwrap();
    for command in commands {
        handle.send(command).unwrap();
    }
    sent.send(()).unwrap();
    let overdue = found.recv_timeout(Duration::from_secs(5)).unwrap();
    // Everything overdue goes at once; the values are published every 33 ms.
    std::thread::sleep(Duration::from_millis(200));
    let state = handle.snapshot.lock().unwrap();
    let value = |field: FieldRef| {
        let found = state.automation.iter().find(|v| v.field == field)?;
        Some(((found.value * 1e6).round() / 1e6, found.state))
    };
    (value(level()), value(late_level()), overdue)
}

/// A tempo change or a Play sent in a stall goes before the clip ends the stall left overdue. What
/// a parameter held before it is still held after them, and a clip that ended late leaves its end value.
#[test]
fn a_held_value_outlives_a_command_that_overtakes_a_late_clip_end() {
    let held = Some((DRIVEN, AutomationState::Held));
    let by_hand = Some((STORED, AutomationState::Overridden));
    type Commands = fn() -> Vec<SchedulerCommand>;
    let tempo: Commands = || vec![SchedulerCommand::SetTempo(Tempo::new(90.0).unwrap())];
    let cases: [(&str, bool, Commands, _); 5] = [
        ("no command", false, Vec::new, held),
        ("tempo", false, tempo, held),
        ("tempo, by hand", true, tempo, by_hand),
        ("play", false, || vec![SchedulerCommand::Play], held),
        (
            "stop and play",
            false,
            || vec![SchedulerCommand::Stop, SchedulerCommand::Play],
            held,
        ),
    ];
    let mut wrong = Vec::new();
    for (name, hand, commands, expected) in cases {
        for (when, passes, ends) in [
            ("in time", &[0, 600, 760, 900][..], 0),
            ("stalled", &[0, 600][..], 2),
        ] {
            let got = level_after_commands(hand, passes, commands());
            let expected = (expected, Some((LATE, AutomationState::Held)), ends);
            if got != expected {
                wrong.push(format!("{name}, {when}: {got:?}, not {expected:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The late ends after a tempo change sync where the command did: history never goes back.
#[test]
fn a_late_clip_end_moves_no_state_back_past_a_command() {
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project_ending_late(false),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let t0 = Instant::now();
            worker.clock.play(t0);
            for track in [1, 2, 3].map(TrackId) {
                worker.planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
            }
            worker
                .stages
                .sync_automation(&worker.planner, &worker.clock, t0);
            let now = t0 + Duration::from_millis(1060);
            let tempo = SchedulerCommand::SetTempo(Tempo::new(90.0).unwrap());
            worker.on_command(tempo.enqueued(now), now);
            let mut anchors = vec![worker.stages.values().anchor()];
            worker.open_pass(now);
            while worker.pending.front().is_some_and(|event| event.at <= now) {
                let event = worker.pending.pop_front().unwrap();
                worker.dispatch_clip(event, false);
                anchors.push(worker.stages.values().anchor());
                worker.open_pass(now);
            }
            let _ = results.send((now, anchors));
        },
    )
    .unwrap();
    let (now, anchors) = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert!(anchors.len() > 1, "the ends came after the command");
    assert!(anchors.iter().all(|&at| at == Some(now)), "{anchors:?}");
}

/// A stall over a scene's follow action, where the scene sets a tempo and its clip has an envelope on a
/// track 200 ms late. The follow action is carried out at its own beat, however late the pass that
/// does it, so the new clip's automation and the tempo start there. The delayed output, still sending
/// the beats before it, goes over from the old clip to the new on that beat. A stall longer than the
/// margin for late sends spends the follow action, and then nothing launches.
#[test]
fn automation_starts_on_the_beat_of_a_scene_follow_action_carried_out_late() {
    const DELAY: f64 = 200.0;
    let ms = Duration::from_millis;
    let mut project = crate::scheduler::tests::project(DELAY, true);
    project.tempo = Tempo::new(120.0).unwrap();
    project.tracks[0].set_probe_on(true);
    // The first clip holds Level at 0.5; the second takes it from 0 to 1 over its beat.
    for (slot, points) in [(0, [0.5, 0.5]), (1, [0.0, 1.0])] {
        let clip = project.tracks[0].slots[slot].clip.as_mut().unwrap();
        clip.events.clear();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: ArgumentRef::probe_level(TRACK),
            points: vec![
                Breakpoint::new(BeatTime(0), points[0]),
                Breakpoint::new(BeatTime(960), points[1]),
            ],
        }));
    }
    // At beat 1 (500 ms), on to the second scene, at 60 BPM.
    let follow = &mut project.scenes[0].follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = FollowAction::Jump(SceneId(2));
    follow.time = BeatTime(960);
    project.scenes[1].tempo = Some(Tempo::new(60.0).unwrap());
    project.validate().unwrap();

    // Each pass's instant in ms; the last is 0, 40 or 100 ms after the follow action's beat.
    for (passes, launches) in [
        (&[0, 500, 540][..], true),
        (&[0, 540][..], true),
        (&[0, 600][..], false),
    ] {
        let (results, outcome) = mpsc::channel();
        let handle = spawn_running(
            project.clone(),
            Duration::from_millis(12),
            measurements::Diagnostics::packets(false),
            |_, _| None,
            move |mut worker| {
                let t0 = Instant::now();
                worker
                    .planner
                    .launch_scene(SceneId(1), &mut worker.clock, t0)
                    .unwrap();
                worker
                    .stages
                    .sync_automation(&worker.planner, &worker.clock, t0);
                for &pass in passes {
                    let now = t0 + ms(pass);
                    worker.open_pass(now);
                    while worker.pending.front().is_some_and(|event| event.at <= now) {
                        let event = worker.pending.pop_front().unwrap();
                        worker.dispatch_clip(event, false);
                        worker.open_pass(now);
                    }
                }
                let target = ParameterRef::probe_level(TRACK);
                // What the delayed output sends for a beat's instant.
                let sent = |musical| {
                    let at = t0 + ms(musical) + Duration::from_secs_f64(DELAY / 1000.0);
                    let values = worker.stages.values().sample(&target, at, DELAY);
                    match values.map(|values| values.0[0].clone()) {
                        Some(parameter_controls::SendValue::Float(value)) => value,
                        _ => f32::NAN,
                    }
                };
                let anchor = worker.stages.values().anchor().map(|at| at - t0);
                let _ = results.send((anchor, [499, 500, 520, 539].map(sent)));
            },
        )
        .unwrap();
        let (anchor, sent) = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(handle);
        let (start, expected) = if launches {
            (500, [0.5, 0.0, 0.02, 0.039])
        } else {
            (0, [0.5; 4])
        };
        assert_eq!(anchor, Some(ms(start)), "{passes:?}");
        for (got, expected) in sent.iter().zip(expected) {
            assert!((got - expected).abs() < 1e-4, "{passes:?}: {sent:?}");
        }
    }
}
