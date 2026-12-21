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
                .map(|&(time, value)| Breakpoint {
                    time: BeatTime(time.into()),
                    value,
                    curve: 0.0,
                })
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
