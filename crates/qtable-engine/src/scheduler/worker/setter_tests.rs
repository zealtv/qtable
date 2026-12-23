//! A run on a real worker, a pass stepped by hand at chosen instants.
use std::sync::mpsc;

use super::*;
use crate::model::*;
use crate::scheduler::runs::tests::{TRACK, hit, level, message, project, row, with_lines};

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

/// What a receiver on a late output gets, in order, from a worker stepped by hand by `steps`: a
/// Triggers row and message lane 1 both write Gain.
fn received(steps: impl FnOnce(&mut Worker) + Send + 'static) -> Vec<String> {
    let line = "surface.gain += 0.25";
    let lines = [(message(1), line), (row(), line)];
    let mut p = with_lines(project(true, vec![hit(message(1), 0)]), &lines);
    let receiver = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = receiver.local_addr().unwrap();
    receiver
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    p.outputs[0].destination_mut().unwrap().port = address.port();
    p.outputs[0].delay_ms = 30.0;
    let (done, outcome) = mpsc::channel();
    let handle = spawn_running(
        p,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let project = Arc::clone(&worker.planner.project);
            worker.sender.insert_resolved(&project.outputs[0], address);
            let controls = parameter_controls::controls(&project);
            let begin = Instant::now();
            worker.stages.update(&project, controls, begin, true);
            steps(&mut worker);
            let _ = done.send(());
        },
    )
    .unwrap();
    outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    let mut buffer = [0; 1024];
    let mut next = || {
        let length = receiver.recv(&mut buffer).unwrap();
        match rosc::decoder::decode_udp(&buffer[..length]).unwrap().1 {
            OscPacket::Message(message) => message.addr,
            OscPacket::Bundle(_) => panic!("Bundle is off"),
        }
    };
    vec![next(), next()]
}

/// A turn between another frame's packets never looks at the controls by itself: the hit's gate
/// gives the turn to the control's message.
#[test]
fn a_turn_sends_the_written_control_before_the_hit() {
    let sent = received(|worker| {
        let start = Instant::now();
        worker
            .planner
            .launch(TRACK, 0, &mut worker.clock, start)
            .unwrap();
        worker
            .stages
            .sync_automation(&worker.planner, &worker.clock, start);
        std::thread::sleep(Duration::from_millis(35));
        worker.open_pass(Instant::now());
        for _ in 0..4 {
            worker.dispatch_turn(Instant::now());
        }
    });
    assert_eq!(sent, ["/gain", "/a"]);
}

/// A pressed row's lines, due with no look at the controls since they fell due.
#[test]
fn a_pressed_rows_line_waits_for_the_control_it_wrote() {
    let sent = received(|worker| {
        let HitRef::Event(event) = row() else {
            unreachable!()
        };
        let now = Instant::now();
        let press = SchedulerCommand::FireEvent(TRACK, event).enqueued(now);
        worker.on_command(press, now);
        std::thread::sleep(Duration::from_millis(35));
        assert!(worker.dispatch_oneshot());
        while worker.stages.sending() {
            worker.dispatch_turn(Instant::now());
        }
        assert!(worker.dispatch_oneshot());
    });
    assert_eq!(sent, ["/gain", "/row"]);
}
