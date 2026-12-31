//! A late pass takes no Device On change of the old automation ahead of an overdue clip boundary:
//! the boundary's launch re-syncs automation, and a lane that is off from there turns the device
//! off at the boundary, not at a later change of the lane it replaces. Run on a real worker, a
//! pass stepped by hand at a chosen instant.
use std::sync::mpsc;

use super::*;
use crate::model::*;

const TRACK: TrackId = TrackId(1);
const DEVICE: DeviceId = DeviceId(900);

/// One track on a Pulse. Clip A's Device On lane is on, then off from beat 0.5 (250 ms at 120 BPM)
/// to beat 0.75, and A follows to clip B at tick 400 (208 ms); B's lane is off from its start.
fn project() -> Project {
    let mut project = crate::scheduler::tests::project(0.0, true);
    project.follow_actions_enabled = true;
    project.global_quantisation = GlobalQuantisation::None;
    let track = &mut project.tracks[0];
    track.devices.insert(
        0,
        Device {
            id: DEVICE,
            name: "Pulse".into(),
            active: true,
            expanded: false,
            kind: DeviceKind::Pulse(PulseDevice::default()),
        },
    );
    let lane = |points: &[(u32, f64)]| {
        Lane::Envelope(AutomationEnvelope {
            region: None,
            target: ArgumentRef {
                device: DeviceRef::Chain(DEVICE),
                parameter: ParameterKey(DEVICE_ON.into()),
                field: FieldKey(DEVICE_ON_FIELD.into()),
            },
            points: points
                .iter()
                .map(|&(time, value)| Breakpoint::new(BeatTime(time.into()), value))
                .collect(),
        })
    };
    for (slot, points) in [
        (
            0,
            &[(0, 1.0), (480, 1.0), (480, 0.0), (720, 0.0), (720, 1.0)][..],
        ),
        (1, &[(0, 0.0), (960, 0.0)][..]),
    ] {
        let clip = track.slots[slot].clip.as_mut().unwrap();
        clip.events.clear();
        clip.quantisation = LaunchQuantisation::None;
        clip.lanes.push(lane(points));
    }
    let a = track.slots[0].clip.as_mut().unwrap();
    a.follow_actions.actions.enabled = true;
    a.follow_actions.actions.action_a = FollowAction::Next;
    a.follow_actions.linked = false;
    a.follow_actions.time = BeatTime(400);
    project
}

/// Clip A launched at `t0`; a pass at 255 ms finds A's follow launch (due at 208 ms) overdue, and
/// its Device On off at 250 ms due too. The follow launch goes first: the pass applies none of
/// A's lane, so the wait for the off at 250 ms stands until the launch has re-synced automation
/// to B's lane, which is off from the boundary.
#[test]
fn a_late_pass_applies_no_old_lane_change_past_an_overdue_follow_launch() {
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project(),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let t0 = Instant::now();
            worker
                .planner
                .launch(TRACK, 0, &mut worker.clock, t0)
                .unwrap();
            worker
                .stages
                .sync_automation(&worker.planner, &worker.clock, t0);
            worker
                .streams
                .gate(&worker.planner.project, worker.stages.values(), true, t0);
            let before = worker.streams.turn_deadline().map(|at| at - t0);
            worker.open_pass(t0 + Duration::from_millis(255));
            let after = worker.streams.turn_deadline().map(|at| at - t0);
            let held = worker
                .pending
                .iter()
                .any(|event| matches!(event.action, PlannedAction::Follow { .. }));
            let _ = results.send((before, after, held));
        },
    )
    .unwrap();
    let (before, after, held) = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    let ms = |at: Option<Duration>| at.map(|at| at.as_secs_f64() * 1e3);
    assert!(held, "the follow launch is planned and overdue");
    assert!(
        ms(before).is_some_and(|ms| (ms - 250.0).abs() < 0.1),
        "A's lane turns the device off at 250 ms: {:?}",
        ms(before)
    );
    assert_eq!(
        ms(after).map(f64::round),
        Some(250.0),
        "the off at 250 ms, A's, waits for the launch at 208 ms: {:?}",
        ms(after)
    );
}

/// On a track 500 ms early, A's follow launch at 208 ms goes as soon as the clip is launched, for 292 ms
/// before then. Automation syncs to it at the launch, not before: A's lane turned the device on there,
/// and a reading from before it would turn the device off again.
#[test]
fn a_follow_action_due_before_the_last_command_syncs_at_the_command() {
    let mut project = project();
    project.tracks[0].delay_ms = -500.0;
    // Off by hand: the lane has it on from the launch.
    project.tracks[0].devices[0].active = false;
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let t0 = Instant::now();
            worker.on_command(SchedulerCommand::Launch(TRACK, 0).enqueued(t0), t0);
            let before = worker.streams.turn_deadline().map(|at| at - t0);
            let on = worker.streams.open();
            let plan = worker.planner.plan(&worker.clock, t0);
            let follow = |e: &DueEvent| matches!(e.action, PlannedAction::Follow { .. });
            let follow = plan.into_iter().find(follow).unwrap();
            let ahead = t0.saturating_duration_since(follow.at);
            let synced = worker.effective_floor.sync_at(&follow) == t0;
            worker.dispatch_clip(follow, false);
            let after = worker.streams.turn_deadline().map(|at| at - t0);
            let on = [on, worker.streams.open()];
            let _ = results.send((ahead, synced, before, after, on));
        },
    )
    .unwrap();
    let (ahead, synced, before, after, on) = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert!(ahead > Duration::from_millis(290), "{ahead:?}");
    assert!(synced);
    let ms = |at: Option<Duration>| at.map(|at| (at.as_secs_f64() * 1e3).round());
    // A's lane still holds, up to B's, which is off from its launch.
    assert_eq!((ms(before), ms(after)), (Some(250.0), Some(208.0)));
    assert_eq!(on, [true, true]);
}
