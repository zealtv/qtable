//! A run on a real worker, a pass stepped by hand at chosen instants.
use std::sync::mpsc;

use super::*;
use crate::model::*;
use crate::scheduler::runs::tests::{TRACK, hit, level, message, project, with_lines};

/// The clip counts Gain up on its first beat, on two outputs, one of them late. The worker writes
/// once, both outputs' values hear it, and what the write replaced goes to the reaper.
#[test]
fn a_due_run_writes_once_for_every_output() {
    let lines = [(message(1), "surface.gain += 0.25")];
    let mut p = with_lines(project(true, vec![hit(message(1), 0)]), &lines);
    let second = TrackId(202);
    p.outputs
        .push(Track::new_output(second, "Out 2", "127.0.0.1", 9001));
    p.outputs[1].delay_ms = 30.0;
    p.tracks[0].route = Route::Outputs(vec![TrackId(201), second]);
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        p,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let t0 = Instant::now();
            let project = Arc::clone(&worker.planner.project);
            let controls = parameter_controls::controls(&project);
            worker.stages.update(&project, controls, t0, false);
            worker
                .planner
                .launch(TRACK, 0, &mut worker.clock, t0)
                .unwrap();
            worker
                .stages
                .sync_automation(&worker.planner, &worker.clock, t0);
            let mut runs = 0;
            for ms in [0, 40, 510, 550] {
                let now = t0 + Duration::from_millis(ms);
                worker.open_pass(now);
                while worker.pending.front().is_some_and(|event| event.at <= now) {
                    let event = worker.pending.pop_front().unwrap();
                    runs += usize::from(matches!(event.action, PlannedAction::Run { .. }));
                    worker.dispatch_clip(event, false);
                    worker.open_pass(now);
                }
            }
            let level = |ms| {
                let at = t0 + Duration::from_millis(ms);
                let values = worker.stages.values().values(at);
                values.iter().find(|v| v.field == level()).map(|v| v.value)
            };
            let _ = results.send((runs, level(20), level(520)));
        },
    )
    .unwrap();
    let outcome = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert_eq!(outcome, (2, Some(0.25), Some(0.5)));
}

/// A knob's move plans nothing again, and still the worker forgets what it rehearsed for an output that
/// sends early: the next early send starts from the value the hand gave.
#[test]
fn a_knobs_move_forgets_a_rehearsal() {
    let p = project(true, vec![hit(message(1), 0)]);
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        p,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let read = vec![Some(0.5)];
            let beat = (1, BeatTime::ZERO);
            worker.carries.hold(beat, &Arc::default(), read, true);
            let held = worker.carries.rehearsed();
            let project = (*worker.planner.project).clone();
            let edit = crate::ingress::ValueEdit::for_test(project, vec![level()]);
            let command = SchedulerCommand::UpdateParameters(edit);
            let now = Instant::now();
            worker.on_command(command.enqueued(now), now);
            let _ = results.send((held, worker.carries.rehearsed()));
        },
    )
    .unwrap();
    let outcome = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert_eq!(outcome, (1, 0));
}
