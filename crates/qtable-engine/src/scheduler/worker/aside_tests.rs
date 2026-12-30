//! A Send All through the real worker's `wait`, a pass at a time.
use std::sync::mpsc;

use super::*;
use crate::model::*;
use crate::scheduler::commands::aside::SEND_ALL_LIMIT;
use crate::scheduler::runs::tests::{TRACK, hit, message, project};

/// What `step` finds on the worker's thread, given the worker, a planned hit and when posting began, with
/// `posted` on the worker's channel from the start.
fn stepped<T: Send + 'static>(
    posted: Vec<SchedulerCommand>,
    step: impl FnOnce(Worker, VecDeque<DueEvent>, Instant) -> T + Send + 'static,
) -> T {
    let (go, ready) = mpsc::channel();
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project(true, vec![hit(message(1), 0)]),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let begun: Instant = ready.recv().unwrap();
            let due = begun + Duration::from_millis(3);
            let clock = &mut worker.clock;
            worker.planner.launch(TRACK, 0, clock, due).unwrap();
            let (planned, _) = worker.planner.plan_until(clock, due);
            let hit: VecDeque<_> = planned.into();
            assert!(next_send(&hit).is_some());
            let _ = results.send(step(worker, hit, begun));
        },
    )
    .unwrap();
    let begun = Instant::now();
    for command in posted {
        handle.send(command).unwrap();
    }
    go.send(begun).unwrap();
    let found = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    found
}

/// What the worker takes, up to a Send All or Shutdown. The hit is due 3 ms after posting began and goes
/// late, 8 ms after the first pass: no Send All has a gap before then.
fn taken(posted: Vec<SchedulerCommand>) -> Vec<&'static str> {
    let (taken, gone) = stepped(posted, |mut worker, hit, _| {
        let goes = Instant::now() + Duration::from_millis(8);
        let mut taken = Vec::new();
        loop {
            worker.pending = hit.clone();
            if Instant::now() > goes {
                worker.pending.clear();
            }
            let Some((envelope, arrived)) = worker.wait(Instant::now()).unwrap() else {
                continue;
            };
            let (name, last) = match envelope.command {
                SchedulerCommand::SendAll(_) => ("Send All", true),
                SchedulerCommand::SetFollowActionsEnabled(_) => ("follow actions", false),
                SchedulerCommand::Shutdown => ("Shutdown", true),
                // The resolver's own.
                _ => continue,
            };
            taken.push(name);
            if last {
                return (taken, Instant::now() > goes);
            }
            assert!(worker.on_command(envelope, arrived));
        }
    });
    assert!(
        gone || taken.last() == Some(&"Shutdown"),
        "it went before the hit"
    );
    taken
}

fn send_all() -> SchedulerCommand {
    SchedulerCommand::SendAll(DeviceId(90))
}

#[test]
fn a_command_behind_a_send_all_is_taken_first_and_shutdown_leaves_it() {
    let follow = || SchedulerCommand::SetFollowActionsEnabled(true);
    let shutdown = || SchedulerCommand::Shutdown;
    assert_eq!(
        taken(vec![send_all(), follow(), send_all()]),
        ["follow actions", "Send All"]
    );
    assert_eq!(
        taken(vec![send_all(), follow(), shutdown()]),
        ["follow actions", "Shutdown"]
    );
}

/// Whether the first pass past its limit takes a waiting Send All, with a command on the channel behind it
/// and the hit due `ahead` after that pass begins.
fn goes_past_its_limit(ahead: Duration) -> bool {
    let posted = vec![send_all(), SchedulerCommand::SetFollowActionsEnabled(true)];
    stepped(posted, move |mut worker, hit, begun| {
        let mut pass = |ahead| {
            let now = Instant::now();
            worker.pending = hit.clone();
            for event in &mut worker.pending {
                event.at = now + ahead;
            }
            let taken = worker.wait(now).unwrap();
            // Whether one waits.
            let waits = worker.aside.overdue(now + Duration::from_secs(1));
            (taken.map(|(envelope, _)| envelope.command), waits)
        };
        // The resolver's own commands may come first.
        while !pass(Duration::from_millis(3)).1 {
            assert!(begun.elapsed() < Duration::from_secs(1));
        }
        std::thread::sleep(SEND_ALL_LIMIT + Duration::from_millis(1));
        matches!(pass(ahead), (Some(SchedulerCommand::SendAll(_)), false))
    })
}

#[test]
fn past_its_limit_a_send_all_goes_before_the_next_command_but_behind_a_hit_already_due() {
    assert!(goes_past_its_limit(Duration::from_millis(3)));
    assert!(!goes_past_its_limit(Duration::ZERO));
}
