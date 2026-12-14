//! Device On as the gate's third term (decided 2026-12-11), on the pure stream and on the shell
//! over a project's automation: an envelope turns it at its beat's own instant and keeps the
//! delayed tail; a command turns it when it applies and discards what is stamped but its Ends.
//! Blocks are fed by hand; no generator thread runs.
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::tests::{END, EVENT, ID, OUT, VALUE, block, ended_stream_with, project, send_all};
use super::*;
use crate::generator::RunTime;
use crate::model::*;

const MS: fn(u64) -> Duration = Duration::from_millis;
use StreamClass::{Event as E, Value as V};

/// An ended stream through a +150 ms route, open at `t0`, holding ticks 0 to 5, one every 40 ms
/// of run time, each carrying its number as a value, an event and an End.
fn ticking(t0: Instant) -> Stream {
    let mut stream = ended_stream_with(&[(OUT, 150.0)]);
    stream.gate(true, true, true, t0);
    for k in 0..6u64 {
        let k32 = k as i32;
        stream.arrive(
            block(
                k,
                MS(40 * k),
                MS(40 * (k + 1)),
                &[(VALUE, k32), (EVENT, 100 + k32), (END, 200 + k32)],
            ),
            t0,
        );
    }
    stream
}

/// Each tick's messages, sent at its due time plus the route's 150 ms, from `from` to `to`
/// (wall offsets from `t0`, in 1 ms steps).
fn sent_between(stream: &mut Stream, t0: Instant, from: u64, to: u64) -> Vec<(u64, i32, bool)> {
    let mut sent = Vec::new();
    for ms in from..=to {
        let now = t0 + MS(ms);
        stream.stamp(now);
        sent.extend(
            send_all(stream, 0, now, None)
                .into_iter()
                .map(|(tick, n, class)| (tick, n, class == V)),
        );
    }
    sent
}

fn whole(tick: u64) -> [(u64, i32, bool); 3] {
    let k = tick as i32;
    [
        (tick, k, true),
        (tick, 100 + k, false),
        (tick, 200 + k, false),
    ]
}

/// An envelope turns the device off at 120 ms of run time, the instant tick 3 falls due: ticks 0
/// to 2 still go, 150 ms late as the route has them (the delayed tail); tick 3, due at the beat,
/// waits; nothing goes while off; run time stands at 120 ms; and turned on again at 1 s, the
/// points carry on from there: tick 3 at once, tick 4 40 ms later.
#[test]
fn an_envelope_off_keeps_the_tail_freezes_at_its_beat_and_resumes_from_there() {
    let t0 = Instant::now();
    let mut stream = ticking(t0);
    let mut sent = sent_between(&mut stream, t0, 0, 119);
    assert!(stream.switch(false, t0 + MS(120)), "the run clock moved");
    assert_eq!(
        stream.run_time(t0 + MS(900)),
        RunTime::from_duration(MS(120))
    );
    sent.extend(sent_between(&mut stream, t0, 120, 999));
    let tail: Vec<_> = (0..3).flat_map(whole).collect();
    assert_eq!(
        sent, tail,
        "ticks 0 to 2, whole; nothing at or after the beat"
    );
    assert!(stream.switch(true, t0 + MS(1_000)));
    let resumed = sent_between(&mut stream, t0, 1_000, 1_190);
    let expected: Vec<_> = [3, 4].into_iter().flat_map(whole).collect();
    assert_eq!(resumed, expected);
    // Tick 3 was stamped at the opening, 1 s; tick 4 40 ms after.
    let mut stream = ticking(t0);
    stream.switch(false, t0 + MS(120));
    stream.switch(true, t0 + MS(1_000));
    assert_eq!(sent_between(&mut stream, t0, 120, 1_149), tail);
    assert_eq!(sent_between(&mut stream, t0, 1_150, 1_150), whole(3));
    assert!(sent_between(&mut stream, t0, 1_151, 1_189).is_empty());
    assert_eq!(sent_between(&mut stream, t0, 1_190, 1_190), whole(4));
}

/// A command (the hand switch, a mapping, Re-Enable Automation, an edit) turns the device off when
/// it applies, at 120 ms: what is stamped and waiting out the 150 ms route goes but for its Ends,
/// and a block stamped late behind it passes its Ends only.
#[test]
fn a_command_off_discards_the_tail_but_its_ends() {
    let t0 = Instant::now();
    let mut stream = ticking(t0);
    let mut sent = sent_between(&mut stream, t0, 0, 119);
    stream.gate(true, true, false, t0 + MS(120));
    sent.extend(sent_between(&mut stream, t0, 120, 999));
    assert_eq!(
        sent,
        [
            (0, 200, false),
            (1, 201, false),
            (2, 202, false),
            (3, 203, false)
        ],
        "the Ends of the ticks stamped by the command, the one due at it included"
    );
    // A block from before the closing, arriving late (the generator overran).
    let mut stream = ended_stream_with(&[(OUT, 150.0)]);
    stream.gate(true, true, true, t0);
    for k in 0..2u64 {
        let k32 = k as i32;
        let messages = [(VALUE, k32), (EVENT, 100 + k32), (END, 200 + k32)];
        stream.arrive(block(k, MS(40 * k), MS(40 * (k + 1)), &messages), t0);
    }
    stream.stamp(t0 + MS(50));
    stream.gate(true, true, false, t0 + MS(120));
    stream.arrive(
        block(2, MS(80), MS(120), &[(VALUE, 2), (EVENT, 102), (END, 202)]),
        t0 + MS(200),
    );
    stream.stamp(t0 + MS(200));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(400), None),
        [(0, 200, E), (1, 201, E), (2, 202, E)]
    );
}

/// A block whose run time fell before an envelope's off, arriving late (the generator overran),
/// goes whole, as part of the tail.
#[test]
fn a_late_block_from_before_an_envelope_off_goes_whole() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.switch(false, t0 + MS(120));
    stream.arrive(
        block(2, MS(80), MS(120), &[(VALUE, 2), (EVENT, 102), (END, 202)]),
        t0 + MS(200),
    );
    stream.stamp(t0 + MS(200));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(200), None),
        [(2, 2, V), (2, 102, E), (2, 202, E)]
    );
}

/// A command applied while an envelope holds the device off, one that leaves it off (an unrelated
/// edit, a launch elsewhere), doesn't cut the tail.
#[test]
fn an_unrelated_command_during_the_tail_doesnt_cut_it() {
    let t0 = Instant::now();
    let mut stream = ticking(t0);
    let mut sent = sent_between(&mut stream, t0, 0, 119);
    stream.switch(false, t0 + MS(120));
    sent.extend(sent_between(&mut stream, t0, 120, 129));
    stream.gate(true, true, false, t0 + MS(130));
    sent.extend(sent_between(&mut stream, t0, 130, 999));
    let tail: Vec<_> = (0..3).flat_map(whole).collect();
    assert_eq!(sent, tail);
    assert_eq!(stream.routes[0].counts.discarded, 0);
}

/// Off at the instant the gate opens (a clip launching on the beat the transport starts, its
/// lane off there): the tick due at the beat, tick 0, the points' Start, isn't stamped; it goes
/// when the device comes on.
#[test]
fn off_at_the_launch_beat_sends_no_start() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(40), &[(VALUE, 0), (EVENT, 100)]), t0);
    stream.switch(false, t0);
    for ms in 0..500 {
        stream.stamp(t0 + MS(ms));
        assert!(
            send_all(&mut stream, 0, t0 + MS(ms), None).is_empty(),
            "{ms} ms"
        );
    }
    stream.switch(true, t0 + MS(500));
    stream.stamp(t0 + MS(500));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(500), None),
        [(0, 0, V), (0, 100, E)]
    );
}

/// Off and on again inside one tick's period: the tick falls due later by the off span, 10 ms,
/// and nothing is lost.
#[test]
fn on_and_off_inside_one_tick_loses_only_the_off_span() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(1, MS(40), MS(80), &[(VALUE, 1)]), t0);
    stream.arrive(block(2, MS(80), MS(120), &[(VALUE, 2)]), t0);
    stream.switch(false, t0 + MS(50));
    stream.switch(true, t0 + MS(60));
    let mut sent = Vec::new();
    for ms in 0..=100 {
        stream.stamp(t0 + MS(ms));
        for (tick, ..) in send_all(&mut stream, 0, t0 + MS(ms), None) {
            sent.push((tick, ms));
        }
    }
    assert_eq!(sent, [(1, 40), (2, 90)]);
}

/// Removed while an envelope holds it off: the removal is a command, so the stream goes behind a
/// closed gate (decided 2026-12-04): the held tick's End and the last block's Ends, nothing else.
#[test]
fn a_stream_removed_while_an_envelope_holds_it_off_sends_its_ends_only() {
    let t0 = Instant::now();
    let mut stream = ticking(t0);
    let mut sent = sent_between(&mut stream, t0, 0, 119);
    stream.switch(false, t0 + MS(120));
    sent.extend(sent_between(&mut stream, t0, 120, 499));
    let removed = t0 + MS(500);
    stream.depart(removed);
    let mut last = block(5, MS(200), MS(240), &[(EVENT, 7), (END, 8)]);
    last.last = true;
    assert!(stream.arrive(last, removed).is_none());
    let mut after = Vec::new();
    for ms in 500..=800 {
        after.extend(send_all(&mut stream, 0, t0 + MS(ms), None));
    }
    let tail: Vec<_> = (0..3).flat_map(whole).collect();
    assert_eq!(sent, tail, "the tail went before the removal");
    assert_eq!(
        after,
        [(3, 203, E), (4, 204, E), (5, 205, E), (5, 8, E)],
        "the held ticks' Ends, then the last block's"
    );
}

// The shell, over automation.

/// The streams' project with a Device On lane on the Pulse's one-beat looping clip: on, off from
/// beat 0.5 to 0.75, on again; at 120 BPM, off from 250 ms to 375 ms of every 500 ms. Returns the
/// project and its value snapshot with the clip launched at `t0`.
fn lane(t0: Instant) -> (Project, Arc<Values>) {
    let mut project = project(0.0);
    // A generator leads the chain, ahead of the probe (category order).
    let pulse = project.tracks[0].devices.pop().unwrap();
    project.tracks[0].devices.insert(0, pulse);
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(ID.device),
            parameter: ParameterKey(DEVICE_ON.into()),
            field: FieldKey(DEVICE_ON_FIELD.into()),
        },
        points: [(0, 1.0), (480, 1.0), (480, 0.0), (720, 0.0), (720, 1.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .to_vec(),
    }));
    let mut planner = crate::scheduler::Planner::new(project.clone(), MS(20)).unwrap();
    let mut clock =
        crate::clock::InternalClock::new(planner.project.tempo, planner.project.time_signature);
    planner.launch(ID.track, 0, &mut clock, t0).unwrap();
    let mut stages = crate::scheduler::output_stage::OutputStages::new(
        &planner.project,
        crate::scheduler::parameter_controls::controls(&planner.project),
        t0,
    );
    stages.sync_automation(&planner, &clock, t0);
    (project, Arc::clone(stages.values()))
}

fn near(a: Option<Instant>, b: Instant) -> bool {
    a.is_some_and(|a| a.max(b) - a.min(b) < Duration::from_micros(5))
}

/// A pass that runs late, at 400 ms, past both of the lane's changes: it applies the off at
/// 250 ms and the on at 375 ms, in order and each at its own beat, before it stamps anything, so
/// no tick due at or after the off beat is stamped before it, and run time has lost just the off
/// span. Each stream's next sampling is its lane's next change.
#[test]
fn a_late_pass_applies_each_change_at_its_beat_before_it_stamps() {
    let t0 = Instant::now();
    let (project, values) = lane(t0);
    let (blocks, queue) = channel();
    let mut streams = Streams::new(queue);
    streams.update(&project, t0);
    streams.gate(&project, &values, true, t0);
    assert!(
        near(streams.turn_deadline(), t0 + MS(250)),
        "the off at 250 ms caps the wait: {:?}",
        streams.turn_deadline().map(|at| at - t0)
    );
    for k in 0..12u64 {
        blocks
            .try_send(block(k, MS(40 * k), MS(40 * (k + 1)), &[(VALUE, k as i32)]))
            .unwrap();
    }
    let late = t0 + MS(400);
    assert!(streams.turn(&values, late), "two clock changes");
    for _ in 0..3 {
        streams.receive(late);
    }
    let stream = &mut streams.live[0];
    assert_eq!(stream.run_time(late), RunTime::from_duration(MS(275)));
    // Ticks 0 to 6 were stamped at their own instants, before the off; tick 7, due at 280 ms of
    // run time, falls due at 405 ms.
    let sent: Vec<_> = send_all(stream, 0, late, None)
        .into_iter()
        .map(|(tick, ..)| tick)
        .collect();
    assert_eq!(sent, [6], "older values superseded, none past the off beat");
    assert!(near(stream.deadline(), t0 + MS(405)));
    assert!(
        near(streams.turn_deadline(), t0 + MS(750)),
        "the next off: {:?}",
        streams.turn_deadline().map(|at| at - t0)
    );
}

/// A pass whose clip boundary is overdue (its automation sync not yet run) stamps only what fell
/// due before it: the boundary may turn the device off there.
#[test]
fn a_pass_stamps_nothing_due_at_or_after_an_overdue_boundary() {
    let t0 = Instant::now();
    let mut project = project(0.0);
    project.tracks[0].slots[0].clip = None;
    let (blocks, queue) = channel();
    let mut streams = Streams::new(queue);
    streams.update(&project, t0);
    streams.gate_stored(&project, true, t0);
    for k in 0..4u64 {
        blocks
            .try_send(block(k, MS(40 * k), MS(40 * (k + 1)), &[(EVENT, k as i32)]))
            .unwrap();
    }
    streams.receive_until(t0 + MS(130), Some(t0 + MS(80)));
    let stream = &mut streams.live[0];
    let sent: Vec<_> = send_all(stream, 0, t0 + MS(130), None)
        .into_iter()
        .map(|(tick, ..)| tick)
        .collect();
    assert_eq!(sent, [0, 1], "tick 2, due at the boundary, waits for it");
    streams.receive(t0 + MS(130));
    let sent: Vec<_> = send_all(&mut streams.live[0], 0, t0 + MS(130), None)
        .into_iter()
        .map(|(tick, ..)| tick)
        .collect();
    assert_eq!(sent, [2, 3]);
}

/// A command applied at an instant before a Device On change the pass has already taken (held
/// back behind a bar line's clip events, or a value change timed when it was enqueued) reads
/// Device On from that change, not from before it: the lane turns the device on again at 375 ms,
/// the pass takes it and stamps tick 7 at 405 ms, and a command applied at 370 ms, where the lane
/// is still off, neither cuts the stamped tick nor freezes the run clock.
#[test]
fn a_command_before_a_change_already_taken_keeps_what_was_stamped() {
    let t0 = Instant::now();
    let (project, values) = lane(t0);
    let (blocks, queue) = channel();
    let mut streams = Streams::new(queue);
    streams.update(&project, t0);
    streams.gate(&project, &values, true, t0);
    for k in 0..12u64 {
        blocks
            .try_send(block(k, MS(40 * k), MS(40 * (k + 1)), &[(EVENT, k as i32)]))
            .unwrap();
    }
    let pass = t0 + MS(400);
    assert!(streams.turn(&values, pass));
    for _ in 0..3 {
        streams.receive(pass);
    }
    let sent: Vec<_> = send_all(&mut streams.live[0], 0, pass, None)
        .into_iter()
        .map(|(tick, ..)| tick)
        .collect();
    assert_eq!(sent, [0, 1, 2, 3, 4, 5, 6]);
    let pass = t0 + MS(410);
    streams.turn(&values, pass);
    streams.receive(pass);
    streams.gate(&project, &values, true, t0 + MS(370));
    let stream = &mut streams.live[0];
    let sent: Vec<_> = send_all(stream, 0, pass, None)
        .into_iter()
        .map(|(tick, ..)| tick)
        .collect();
    assert_eq!(sent, [7], "tick 7, stamped after the on, survives");
    assert_eq!(
        stream.run_time(t0 + MS(500)),
        RunTime::from_duration(MS(375)),
        "the run clock still runs from the on at 375 ms"
    );
    assert!(
        near(streams.turn_deadline(), t0 + MS(750)),
        "the next off: {:?}",
        streams.turn_deadline().map(|at| at - t0)
    );
}
