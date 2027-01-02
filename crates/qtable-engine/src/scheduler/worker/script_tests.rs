//! Scripts on a real worker: as it runs, heard on a socket, and a pass stepped by hand.
use super::*;
use crate::model::*;
use crate::scheduler::scripts::tests::{OUT, TRACK, project, rows};
use crate::scheduler::scripts::{LOOKS, Programs, Scripts};
use std::net::UdpSocket;
use std::sync::mpsc;

const FIRST: ClipId = ClipId(1);

fn programs(text: &str) -> Programs {
    [(FIRST, rows(text))].into_iter().collect()
}

/// A worker of `project` whose first clip plays `text`, given to `step` on its own thread, and a socket
/// that hears what it sends.
fn worked<T: Send + 'static>(
    mut project: Project,
    text: Option<&'static str>,
    step: impl FnOnce(Worker) -> T + Send + 'static,
) -> (SchedulerHandle, UdpSocket, mpsc::Receiver<T>) {
    let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = receiver.local_addr().unwrap();
    project.outputs[0].destination_mut().unwrap().port = address.port();
    let (done, outcome) = mpsc::channel();
    let handle = spawn_running(
        project,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let project = Arc::clone(&worker.planner.project);
            worker.sender.insert_resolved(&project.outputs[0], address);
            if let Some(text) = text {
                worker.planner.programs = programs(text);
                worker.scripts = Some(Scripts::spawn().unwrap());
            }
            let _ = done.send(step(worker));
        },
    )
    .unwrap();
    (handle, receiver, outcome)
}

/// Every address heard in `time`, and when, in ms from the first.
fn heard(receiver: &UdpSocket, time: Duration) -> Vec<(f64, String)> {
    let heard = heard_messages(receiver, time).into_iter();
    heard.map(|(at, message)| (at, message.addr)).collect()
}

/// Every message heard in `time`, and when, in ms from the first.
pub(super) fn heard_messages(receiver: &UdpSocket, time: Duration) -> Vec<(f64, rosc::OscMessage)> {
    let (begun, mut first) = (Instant::now(), None);
    let mut heard = Vec::new();
    let mut buffer = [0; 1024];
    while let Some(left) = time.checked_sub(begun.elapsed()).filter(|t| !t.is_zero()) {
        receiver.set_read_timeout(Some(left)).unwrap();
        let Ok(length) = receiver.recv(&mut buffer) else {
            break;
        };
        let now = Instant::now();
        let at = now.duration_since(*first.get_or_insert(now));
        let OscPacket::Message(message) = rosc::decoder::decode_udp(&buffer[..length]).unwrap().1
        else {
            panic!("Bundle is off");
        };
        heard.push((at.as_secs_f64() * 1000.0, message));
    }
    heard
}

/// Where Gain stands after a set changed by `change`, whose clip plays `text`, has run for `time`.
pub(super) fn sets(change: impl FnOnce(&mut Project), text: &str, time: Duration) -> Option<f64> {
    use crate::scheduler::runs::tests as runs;
    let mut p = runs::project(true, vec![]);
    p.clip_mut(TRACK, 0).unwrap().script = text.into();
    change(&mut p);
    let (handle, _receiver, outcome) = worked(p, None, move |mut worker| {
        let begun = Instant::now();
        worker
            .planner
            .launch(TRACK, 0, &mut worker.clock, begun)
            .unwrap();
        let (planner, clock) = (&worker.planner, &worker.clock);
        worker.stages.sync_automation(planner, clock, begun);
        while begun.elapsed() < time {
            let now = Instant::now();
            worker.open_pass(now);
            worker.ask_scripts(now);
            if let Some(event) = worker.pending.pop_front_if(|event| event.at <= now) {
                worker.dispatch_clip(event, false);
            }
        }
        let values = worker.stages.values().values(Instant::now());
        let gain = values.iter().find(|value| value.field == runs::level());
        gain.map(|value| value.value)
    });
    let found = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    found
}

#[test]
fn rows_are_heard_beside_the_clip_s_hits_until_the_track_stops() {
    let (handle, receiver, _) = worked(project(), Some("x in 1/4 /a 1"), Worker::run);
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    let went = heard(&receiver, Duration::from_millis(1200));
    handle.send(SchedulerCommand::StopTrack(TRACK)).unwrap();
    let after = heard(&receiver, Duration::from_millis(400));
    drop(handle);
    let times = |address: &str| -> Vec<f64> {
        let all = went.iter().filter(|(_, to)| to == address);
        all.map(|(at, _)| *at).collect()
    };
    assert_eq!(times("/hit").len(), 3, "{went:?}");
    let rows = times("/a");
    assert!((9..=10).contains(&rows.len()), "{went:?}");
    // The first waits for its answer; the others keep the time. A loaded machine may wake late.
    for (n, at) in rows.iter().enumerate().skip(1) {
        assert!((at - 125.0 * n as f64).abs() < 40.0, "{went:?}");
    }
    assert!(after.len() <= 2, "{after:?}");
}

#[test]
fn a_played_set_without_a_script_starts_no_thread_and_comes_to_none_of_this() {
    let (handle, receiver, outcome) = worked(project(), None, |worker| {
        LOOKS.set(0);
        worker.run();
        LOOKS.get()
    });
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    let went = heard(&receiver, Duration::from_millis(700));
    assert_eq!(went.len(), 2, "{went:?}");
    handle.send(SchedulerCommand::Shutdown).unwrap();
    let looks = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert_eq!(looks, 0);
}

/// Through the handle alone, as the engine plays it: a set that opens with a script, and one that is given
/// its first while it plays.
#[test]
fn a_script_in_the_set_or_given_by_an_edit_is_played() {
    for opens in [true, false] {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = receiver.local_addr().unwrap();
        let mut p = project();
        p.outputs[0].destination_mut().unwrap().port = address.port();
        let text = "x in 1/4 /a 1";
        let clip = |p: &mut Project| p.clip_mut(TRACK, 0).unwrap().script = text.into();
        if opens {
            clip(&mut p);
        }
        let mut handle = spawn_configured(
            p.clone(),
            Duration::from_millis(12),
            measurements::Diagnostics::packets(false),
        )
        .unwrap();
        handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
        if !opens {
            clip(&mut p);
            let project = crate::ingress::ValidatedProject::validate(p).unwrap();
            let command = handle.prepare(project, false);
            handle.send(command).unwrap();
        }
        let went = heard(&receiver, Duration::from_millis(600));
        let rows = went.iter().filter(|(_, to)| to == "/a").count();
        assert!(rows >= 3, "{opens}: {went:?}");
    }
}

/// What `step` finds of a worker that holds a script.
fn stepped<T: Send + 'static>(step: impl FnOnce(Worker) -> T + Send + 'static) -> T {
    let (handle, _receiver, outcome) = worked(project(), Some("x in 1/4 /a 1"), step);
    let found = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    found
}

fn event(at: Instant, action: PlannedAction) -> DueEvent {
    DueEvent {
        at,
        voice: 1,
        cursor: 0,
        action,
    }
}

fn message(at: Instant) -> DueEvent {
    event(
        at,
        PlannedAction::Script {
            output: Some(OUT),
            ramp: None,
        },
    )
}

fn hit(at: Instant) -> DueEvent {
    let action = PlannedAction::Send {
        output: OUT,
        packet: None,
        follows: None,
        refers: None,
        rehearsed: false,
        switch: None,
    };
    event(at, action)
}

fn us(us: u64) -> Duration {
    Duration::from_micros(us)
}

#[test]
fn a_message_stands_aside_for_a_hit_about_to_fall_due_but_not_for_a_stop() {
    let turns = stepped(|mut worker| {
        let now = Instant::now() + Duration::from_secs(1);
        let stop = |at| event(at, PlannedAction::StopTrack(TRACK));
        let mut turn = |pending: Vec<DueEvent>, index| {
            worker.pending = pending.into();
            worker.script_turn(index, now)
        };
        [
            // Nothing near: it goes.
            turn(vec![message(now)], 0),
            turn(vec![message(now), hit(now + us(300))], 0),
            // The hit is near: nothing goes until it does, and then it goes first.
            turn(vec![message(now), hit(now + us(200))], 0),
            turn(vec![message(now - us(200)), hit(now)], 0),
            turn(vec![message(now - us(20_000)), hit(now + us(200))], 0),
            // A stop may end its clip, so it goes before.
            turn(vec![message(now), stop(now + us(200))], 0),
            turn(
                vec![message(now), stop(now + us(100)), hit(now + us(200))],
                0,
            ),
            // Another event's turn is its own.
            turn(vec![hit(now), message(now)], 0),
        ]
    });
    assert_eq!(
        turns,
        [
            Some(0),
            Some(0),
            None,
            Some(1),
            None,
            Some(0),
            Some(0),
            Some(0)
        ]
    );
}

#[test]
fn a_message_starts_no_spin_and_holds_no_plan_back() {
    let found = stepped(|mut worker| {
        let now = Instant::now();
        let soon = now + us(500);
        worker.pending = vec![message(soon), hit(now + us(9_000))].into();
        worker.horizon = now + us(12_000);
        let first = (
            worker.next_spun().map(|event| event.at - now),
            worker.script_wake().map(|at| at - now),
            // The plan isn't blind: it holds a hit.
            worker.scripts_want_plan(false, now),
        );
        worker.pending.pop_back();
        let far = worker.scripts_want_plan(false, now);
        worker.horizon = now + us(6_000);
        let near = worker.scripts_want_plan(false, now);
        let mid_frame = worker.scripts_want_plan(true, now);
        (first, far, near, mid_frame)
    });
    let first = (Some(us(9_000)), Some(us(400)), false);
    assert_eq!(found, (first, false, true, false));
}

/// A hand's hit due just after a script's message: each once waited for the other.
#[test]
fn a_hand_s_hit_just_after_a_message_goes_and_then_the_message() {
    use crate::scheduler::runs::tests as runs;
    let p = runs::project(true, vec![runs::hit(runs::message(1), 0)]);
    let text = Some("x in 1/4 /b 1");
    let (handle, receiver, _) = worked(p, text, move |mut worker| {
        let now = Instant::now();
        worker
            .planner
            .launch(TRACK, 0, &mut worker.clock, now)
            .unwrap();
        // The first hit goes, and the answers come.
        let until = now + Duration::from_millis(60);
        while Instant::now() < until {
            let now = Instant::now();
            worker.open_pass(now);
            worker.ask_scripts(now);
            if let Some(event) = worker.pending.pop_front_if(|event| event.at <= now) {
                worker.dispatch_clip(event, false);
            }
        }
        let HitRef::Event(event) = runs::row() else {
            unreachable!()
        };
        // Pressed a little before the second message, 125 ms in, is due.
        let press = now + Duration::from_millis(125) - us(100);
        while Instant::now() < press {
            std::hint::spin_loop();
        }
        let pressed = Instant::now();
        let command = SchedulerCommand::FireEvent(TRACK, event).enqueued(pressed);
        worker.on_command(command, pressed);
        worker.run();
    });
    let went = heard(&receiver, Duration::from_millis(320));
    drop(handle);
    let order: Vec<_> = went.iter().map(|(_, to)| to.as_str()).collect();
    assert_eq!(order, ["/a", "/b", "/row", "/b", "/b"], "{went:?}");
}

#[test]
fn a_message_far_too_late_is_dropped_and_counted() {
    let found = stepped(|mut worker| {
        let begun = Instant::now();
        worker
            .planner
            .launch(TRACK, 0, &mut worker.clock, begun)
            .unwrap();
        while worker.planner.voices[0].script.as_ref().unwrap().is_empty() {
            worker.open_pass(begun);
            worker.ask_scripts(begun);
        }
        let mut first = message(Instant::now() - Duration::from_secs(1));
        first.voice = worker.planner.voices[0].id;
        worker.play_script(&first, (Some(OUT), None));
        let late = worker.late_sends.dropped();
        first.at = Instant::now();
        worker.play_script(&first, (Some(OUT), None));
        (late, worker.late_sends.dropped())
    });
    assert_eq!(found, (1, 1));
}

/// The marks of the watched clip's hits, each with the lines that went and the ms after the first it was due.
fn lit(handle: &SchedulerHandle) -> Vec<(u16, u16, u16, u64)> {
    let hits = handle.script_hits();
    let first = hits.first().map(|hit| hit.at);
    let since = |at: Instant| (at - first.unwrap_or(at)).as_secs_f64() * 1000.0;
    let hits = hits.iter().filter(|hit| hit.begins && hit.clip == FIRST);
    hits.map(|hit| (hit.line, hit.mark, hit.sent, since(hit.at).round() as u64))
        .collect()
}

#[test]
fn a_watched_clip_s_hits_are_told_and_no_other_s() {
    let mut p = project();
    let text = "x.(xx). in 1/2 /a 1\n  /b {surface.none}\n  /c 1";
    p.clip_mut(TRACK, 0).unwrap().script = text.into();
    let (handle, receiver, _) = worked(p, None, Worker::run);
    // Nobody watches: nothing is set down.
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    assert!(!heard(&receiver, Duration::from_millis(300)).is_empty());
    assert_eq!(lit(&handle), []);
    handle.light_script(Some(ClipId(99)));
    heard(&receiver, Duration::from_millis(300));
    assert_eq!(lit(&handle), []);
    handle.light_script(Some(FIRST));
    heard(&receiver, Duration::from_millis(600));
    let told = handle.script_hits();
    let text = crate::source::KeyId::of(text);
    let whole = |hit: &crate::activity::ScriptHit| {
        // The line that reads what isn't there sent nothing; those round it did.
        (hit.clip, hit.text, hit.line, hit.sent, hit.begins) == (FIRST, text, 1, 0b101, true)
    };
    assert!(told.len() >= 6 && told.iter().all(whole), "{told:?}");
    let marks: Vec<_> = told.iter().map(|hit| hit.mark).collect();
    let in_turn = marks.windows(2).all(|two| two[1] == (two[0] + 1) % 3);
    assert!(in_turn, "{marks:?}");
}

#[test]
fn a_hit_is_told_for_each_output_at_the_time_it_goes_there() {
    let late = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut p = project();
    let port = late.local_addr().unwrap().port();
    let mut output = Track::new_output(TrackId(202), "late", "127.0.0.1", port);
    output.delay_ms = 30.0;
    p.outputs.push(output);
    p.tracks[0].route = Route::Outputs(vec![OUT, TrackId(202)]);
    p.clip_mut(TRACK, 0).unwrap().script = "x in 1/4 /a 1".into();
    let (handle, receiver, _) = worked(p, None, Worker::run);
    handle.light_script(Some(FIRST));
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    heard(&receiver, Duration::from_millis(450));
    let times: Vec<_> = lit(&handle).iter().map(|hit| hit.3).collect();
    assert!(times.len() >= 6, "{times:?}");
    for (n, at) in times.iter().enumerate() {
        let want = n as u64 / 2 * 125 + n as u64 % 2 * 30;
        assert!(at.abs_diff(want) <= 1, "{times:?}");
    }
}

#[test]
fn a_row_that_only_sets_a_control_is_told_of_and_one_that_sends_nothing_is_not() {
    use crate::scheduler::runs::tests as runs;
    let played = |text: &'static str, change: fn(&mut Project)| {
        let mut p = runs::project(true, vec![]);
        p.clip_mut(TRACK, 0).unwrap().script = text.into();
        change(&mut p);
        let (handle, receiver, _) = worked(p, None, Worker::run);
        handle.light_script(Some(FIRST));
        handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
        heard(&receiver, Duration::from_millis(300));
        lit(&handle).iter().map(|hit| hit.2).collect::<Vec<_>>()
    };
    let none = |_: &mut Project| {};
    let sets = played("x in 1/4 surface.gain = 0.5", none);
    assert!(
        sets.len() >= 2 && sets.iter().all(|sent| *sent == 0),
        "{sets:?}"
    );
    // Setting and sending, it is told of as it sends.
    let both = played("x in 1/4 surface.gain = 0.5\n  /a 1", none);
    assert!(
        both.len() >= 2 && both.iter().all(|sent| *sent == 0b10),
        "{both:?}"
    );
    assert_eq!(played("x in 1/4 /a {surface.none}", none), []);
    let off = |p: &mut Project| p.outputs[0].mixer.active = false;
    assert_eq!(played("x in 1/4 /a 1", off), []);
}
