//! Unit tests of the stream ingress: the pure stream and route (supersession, offsets, new routes,
//! Stop's tail, the watchdog, a declaration edit), and the shell over a project (a closed valve, a
//! path edit, the Budget, the End on removal, Bundle and unresolved outputs). Blocks are fed by
//! hand; no generator thread runs.
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use rosc::{OscPacket, OscType};

use super::stream::{FINAL_WAIT, STALL, Stream};
use super::*;
use crate::generator::{Block, Faults, Message, RunTime, StreamId};
use crate::model::*;
use crate::scheduler::output_stage::StreamBudget;
use crate::scheduler::output_stage::budget::TokenBucket;
use crate::scheduler::{parameter_controls, reaper::Reaper};

pub(super) const TRACK: TrackId = TrackId(1);
pub(super) const DEVICE: DeviceId = DeviceId(77);
pub(super) const ID: StreamId = StreamId {
    track: TRACK,
    device: DEVICE,
};
pub(super) const OUT: TrackId = TrackId(201);
/// Pulse's outputs: `level` (a value) and `beat` (an event).
pub(super) const VALUE: u8 = 0;
pub(super) const EVENT: u8 = 1;
/// The End `ended_stream_with` adds.
pub(super) const END: u8 = 2;
pub(super) const MS: fn(u64) -> Duration = Duration::from_millis;

pub(super) fn decl() -> StreamDecl {
    PulseDevice::default().stream()
}

/// Tick `tick`'s block, due at run time `at`, the next expected at `next`; each message is
/// (output, a number it carries as its one argument).
pub(super) fn block(tick: u64, at: Duration, next: Duration, messages: &[(u8, i32)]) -> Block {
    Block {
        stream: ID,
        epoch: 0,
        tick,
        at: RunTime::from_duration(at),
        next: RunTime::from_duration(next),
        messages: messages
            .iter()
            .map(|&(output, n)| Message {
                output,
                args: vec![OscArgument::Int(n)],
            })
            .collect(),
        faults: Faults::default(),
        last: false,
    }
}

/// A pure stream with routes to `routes` (output, send delay in ms).
pub(super) fn stream_with(routes: &[(TrackId, f64)]) -> Stream {
    let mut stream = Stream::new(ID, decl(), 0);
    stream.set_routes(
        routes
            .iter()
            .map(|&(output, delay)| (output, delay, vec![Some("/v".into()), Some("/e".into())]))
            .collect(),
    );
    stream
}

/// What route `r` may send at `now`, everything: (tick, the message's number, class).
pub(super) fn send_all(
    stream: &mut Stream,
    r: usize,
    now: Instant,
    budget: Option<&mut StreamBudget<'_>>,
) -> Vec<(u64, i32, StreamClass)> {
    send_some(stream, r, now, usize::MAX, budget)
}

/// Up to `most` messages route `r` may send at `now`.
pub(super) fn send_some(
    stream: &mut Stream,
    r: usize,
    now: Instant,
    most: usize,
    mut budget: Option<&mut StreamBudget<'_>>,
) -> Vec<(u64, i32, StreamClass)> {
    let classes = stream.classes.clone();
    let ends = stream.ends.clone();
    let route = &mut stream.routes[r];
    let mut sent = Vec::new();
    while sent.len() < most
        && let Some(class) = route.peek(now, &classes, &ends, budget.as_deref_mut())
    {
        let (stamped, message) = route.message().unwrap();
        let OscArgument::Int(n) = message.args[0] else {
            panic!("an Int");
        };
        sent.push((stamped.block.tick, n, class));
        route.advance(class, now, budget.as_deref_mut());
    }
    sent
}

use StreamClass::{Event as E, Value as V};

#[test]
fn values_of_older_due_ticks_are_superseded_and_every_event_still_goes_in_order() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    for k in 0..3u64 {
        let n = k as i32 * 10;
        let at = MS(10 * k);
        assert!(
            stream
                .arrive(block(k, at, at + MS(10), &[(VALUE, n), (EVENT, n + 1)]), t0)
                .is_none()
        );
    }
    stream.stamp(t0 + MS(25));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(25), None),
        [(0, 1, E), (1, 11, E), (2, 20, V), (2, 21, E)]
    );
    assert_eq!(stream.routes[0].counts.superseded, 2);
}

/// A value tick older than one a route already sent never follows it, even when its
/// block reaches the route after the newer one's (a late or out-of-order arrival); its events
/// still go.
#[test]
fn an_older_ticks_values_never_follow_a_newer_ticks() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(5, MS(50), MS(60), &[(VALUE, 50)]), t0);
    stream.stamp(t0 + MS(55));
    assert_eq!(send_all(&mut stream, 0, t0 + MS(55), None), [(5, 50, V)]);
    stream.arrive(
        block(4, MS(40), MS(50), &[(VALUE, 40), (EVENT, 41)]),
        t0 + MS(56),
    );
    stream.stamp(t0 + MS(56));
    assert_eq!(send_all(&mut stream, 0, t0 + MS(56), None), [(4, 41, E)]);
    assert_eq!(stream.routes[0].counts.superseded, 1);
}

#[test]
fn a_newer_tick_falling_due_supersedes_the_rest_of_a_part_sent_one() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    let first = [(VALUE, 1), (VALUE, 2), (EVENT, 3), (VALUE, 4)];
    stream.arrive(block(0, MS(0), MS(10), &first), t0);
    stream.arrive(block(1, MS(10), MS(20), &[(VALUE, 11)]), t0);
    stream.stamp(t0);
    assert_eq!(send_some(&mut stream, 0, t0, 1, None), [(0, 1, V)]);
    stream.stamp(t0 + MS(10));
    // Tick 0's remaining values go no further; its event still does.
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(10), None),
        [(0, 3, E), (1, 11, V)]
    );
    assert_eq!(stream.routes[0].counts.superseded, 2);
}

#[test]
fn nothing_leaves_before_its_stamp_plus_offset_and_negative_delay_counts_as_zero() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 5.0), (TrackId(202), -5.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(10), MS(20), &[(EVENT, 1)]), t0);
    let ns = Duration::from_nanos(1);
    stream.stamp(t0 + MS(10) - ns);
    assert!(send_all(&mut stream, 1, t0 + MS(10) - ns, None).is_empty());
    stream.stamp(t0 + MS(10));
    assert!(send_all(&mut stream, 0, t0 + MS(10), None).is_empty());
    assert_eq!(send_all(&mut stream, 1, t0 + MS(10), None), [(0, 1, E)]);
    assert!(send_all(&mut stream, 0, t0 + MS(15) - ns, None).is_empty());
    assert_eq!(send_all(&mut stream, 0, t0 + MS(15), None), [(0, 1, E)]);
    assert_eq!(stream.deadline(), None, "nothing left");
}

#[test]
fn a_new_route_starts_at_the_next_tick_and_replays_nothing() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(10), &[(EVENT, 1)]), t0);
    stream.arrive(block(1, MS(10), MS(20), &[(EVENT, 2)]), t0);
    stream.stamp(t0);
    // A second output joins while tick 0 waits on the first's delay.
    stream.set_routes(vec![
        (OUT, 100.0, vec![None, Some("/e".into())]),
        (TrackId(202), 0.0, vec![None, Some("/e".into())]),
    ]);
    stream.stamp(t0 + MS(200));
    assert_eq!(
        send_all(&mut stream, 1, t0 + MS(200), None),
        [(1, 2, E)],
        "the new route never sees tick 0"
    );
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(200), None),
        [(0, 1, E), (1, 2, E)],
        "the kept route keeps what it held"
    );
}

#[test]
fn stop_sends_the_delayed_tail_and_holds_the_rest_and_a_closing_valve_discards_it() {
    for valve_closes in [false, true] {
        let t0 = Instant::now();
        let mut stream = stream_with(&[(OUT, 100.0)]);
        stream.gate(true, true, true, t0);
        stream.arrive(block(0, MS(10), MS(30), &[(EVENT, 1)]), t0);
        stream.arrive(block(1, MS(30), MS(50), &[(EVENT, 2)]), t0);
        // Tick 0 fell due just before the close; it is stamped before the clock freezes.
        if valve_closes {
            stream.gate(true, false, true, t0 + MS(20));
        } else {
            stream.gate(false, true, true, t0 + MS(20));
        }
        assert_eq!(
            stream.run_time(t0 + MS(500)),
            RunTime::from_duration(MS(20))
        );
        let tail = send_all(&mut stream, 0, t0 + MS(110), None);
        if valve_closes {
            assert!(tail.is_empty(), "the valve closes delivery at once");
        } else {
            assert_eq!(tail, [(0, 1, E)], "the delayed tail still goes");
        }
        // Tick 1 waits; it goes 10 ms of run time after the reopening, plus the delay.
        let reopen = t0 + MS(1000);
        stream.gate(true, true, true, reopen);
        stream.stamp(reopen + MS(10));
        assert!(send_all(&mut stream, 0, reopen + MS(109), None).is_empty());
        assert_eq!(
            send_all(&mut stream, 0, reopen + MS(110), None),
            [(1, 2, E)]
        );
    }
}

#[test]
fn a_block_arriving_after_it_fell_due_is_stamped_at_its_own_time() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 50.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(10), MS(20), &[(EVENT, 1)]), t0 + MS(30));
    stream.stamp(t0 + MS(30));
    assert!(send_all(&mut stream, 0, t0 + MS(59), None).is_empty());
    assert_eq!(send_all(&mut stream, 0, t0 + MS(60), None), [(0, 1, E)]);
    // One due before a Stop but arriving after it is stamped back from the close.
    let mut stream = stream_with(&[(OUT, 50.0)]);
    stream.gate(true, true, true, t0);
    stream.gate(false, true, true, t0 + MS(20));
    stream.arrive(block(0, MS(10), MS(20), &[(EVENT, 1)]), t0 + MS(40));
    stream.stamp(t0 + MS(40));
    assert!(send_all(&mut stream, 0, t0 + MS(59), None).is_empty());
    assert_eq!(send_all(&mut stream, 0, t0 + MS(60), None), [(0, 1, E)]);
}

/// A declaration edit makes a successor at a new epoch, which takes no block of the old
/// one; the old stream goes, sending every event it holds (stamped, queued, and rendered before
/// the generator heard of the edit) through its own routes at their due times, never its values.
#[test]
fn a_declaration_edit_hands_on_to_a_successor_and_the_old_shapes_events_still_go() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(10), &[(VALUE, 9), (EVENT, 1)]), t0);
    stream.arrive(block(1, MS(50), MS(60), &[(EVENT, 2)]), t0);
    stream.stamp(t0 + MS(10));
    assert!(
        stream.declare(decl(), || 1, t0 + MS(10)).is_none(),
        "the same declaration"
    );
    let mut changed = decl();
    changed.outputs[1].address = OscAddress::Relative("/pulse/new".into());
    let mut next = stream.declare(changed, || 1, t0 + MS(20)).unwrap();
    assert_eq!((next.epoch, next.instance), (1, 0));
    assert_eq!(next.run_time(t0 + MS(30)), RunTime::from_duration(MS(30)));
    assert!(next.routes.is_empty(), "routes come from the project");
    next.set_routes(vec![(
        OUT,
        100.0,
        vec![Some("/v".into()), Some("/new".into())],
    )]);
    let old = block(2, MS(60), MS(70), &[(VALUE, 7), (EVENT, 3)]);
    assert!(next.arrive(old, t0 + MS(21)).is_some(), "an older epoch's");
    let old = block(2, MS(60), MS(70), &[(VALUE, 7), (EVENT, 3)]);
    assert!(stream.arrive(old, t0 + MS(21)).is_none(), "rendered before");
    let mut new = block(3, MS(80), MS(90), &[(VALUE, 8), (EVENT, 4)]);
    new.epoch = 1;
    let new = stream.arrive(new, t0 + MS(21)).expect("not the old one's");
    assert!(next.arrive(new, t0 + MS(21)).is_none());
    assert!(send_all(&mut stream, 0, t0 + MS(99), None).is_empty());
    assert_eq!(send_all(&mut stream, 0, t0 + MS(100), None), [(0, 1, E)]);
    assert!(send_all(&mut stream, 0, t0 + MS(149), None).is_empty());
    assert_eq!(send_all(&mut stream, 0, t0 + MS(150), None), [(1, 2, E)]);
    assert_eq!(send_all(&mut stream, 0, t0 + MS(160), None), [(2, 3, E)]);
    assert!(
        !stream.is_gone(t0 + MS(119)),
        "waits for a block still on its way"
    );
    assert!(
        stream.is_gone(t0 + MS(160)),
        "drained, and no last block comes"
    );
    next.stamp(t0 + MS(180));
    assert_eq!(
        send_all(&mut next, 0, t0 + MS(180), None),
        [(3, 8, V), (3, 4, E)]
    );
    assert_eq!(next.counts.stale, 1);
}

/// A device removed and restored (undo) comes back as a new stream with the same id: blocks the
/// old generator rendered and still queued never reach it, but go through the removed instance's
/// routes as they stood (their events: the generator counted them sent); the new one's reach it.
#[test]
fn a_restored_device_takes_no_block_rendered_for_the_removed_one() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(0.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let old_epoch = rig.streams.stream(ID).unwrap().epoch;
    let device = rig.project.tracks[0].devices.clone();
    rig.edit(|p| p.tracks[0].devices.clear(), true, t0 + MS(1));
    rig.edit(|p| p.tracks[0].devices = device, true, t0 + MS(2));
    let live = rig
        .streams
        .live
        .iter()
        .find(|stream| stream.id == ID)
        .unwrap();
    let new_epoch = live.epoch;
    assert_ne!(new_epoch, old_epoch);
    let mut old = block(3, MS(3), MS(20), &[(EVENT, 1)]);
    old.epoch = old_epoch;
    rig.feed(old, t0 + MS(3));
    let mut new = block(0, MS(0), MS(20), &[(EVENT, 2)]);
    new.epoch = new_epoch;
    rig.feed(new, t0 + MS(3));
    let held = |streams: &[Stream]| -> Vec<u32> {
        let waiting = streams.iter().filter(|stream| !stream.routes[0].is_empty());
        waiting.map(|stream| stream.epoch).collect()
    };
    assert_eq!(held(&rig.streams.live), [new_epoch]);
    assert_eq!(held(&rig.streams.going), [old_epoch]);
    let beat = |n| ("/pulse/beat".to_owned(), n);
    // Both due at one pass: the removed instance's goes first (`held_behind`).
    assert_eq!(rig.messages(t0 + MS(10)), [beat(1), beat(2)]);
}

/// Housekeeping that a run of near sends keeps putting off still runs every `HOUSEKEEP_EVERY`
/// while a stream exists, and is never forced with none.
#[test]
fn housekeeping_is_overdue_after_its_gap_only_while_streams_exist() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(0.0), t0);
    let mut sender = crate::sender::OscSender::bind("127.0.0.1:0").unwrap();
    let (queue, _events) = std::sync::mpsc::sync_channel(8);
    let mut tx = crate::scheduler::EventSink::new(queue);
    assert!(rig.streams.housekeeping_overdue(t0), "never run yet");
    rig.streams
        .housekeep(t0, &rig.project, &mut sender, &mut tx, &rig.reaper);
    assert!(!rig.streams.housekeeping_overdue(t0 + MS(9)));
    assert!(rig.streams.housekeeping_overdue(t0 + MS(10)));
    let mut empty = Streams::new(channel().1);
    assert!(!empty.housekeeping_overdue(t0 + MS(100)));
    empty.housekeep(t0, &rig.project, &mut sender, &mut tx, &rig.reaper);
    assert!(!empty.housekeeping_overdue(t0 + MS(100)));
}

/// The watchdog: an overdue tick is counted late once, and a stall reported once.
#[test]
fn the_watchdog_counts_an_overdue_tick_late_once_and_reports_a_stall_once() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 0.0)]);
    assert!(!stream.watchdog(t0), "nothing expected yet");
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(40), &[(EVENT, 1)]), t0);
    assert!(!stream.watchdog(t0 + MS(40)));
    assert_eq!(stream.counts.late, 0, "due, not overdue");
    assert!(!stream.watchdog(t0 + MS(41)));
    assert!(!stream.watchdog(t0 + MS(42)));
    assert_eq!(stream.counts.late, 1, "counted once");
    assert!(!stream.watchdog(t0 + MS(40) + STALL));
    assert!(stream.watchdog(t0 + MS(41) + STALL), "stalled");
    assert!(!stream.watchdog(t0 + MS(42) + STALL), "reported once");
    assert_eq!(stream.counts.stalls, 1);
    // A block clears the stall; a closed gate stops the watchdog.
    stream.arrive(block(1, MS(40), MS(80), &[]), t0 + MS(42) + STALL);
    stream.gate(false, true, true, t0 + MS(50));
    assert!(!stream.watchdog(t0 + 10 * STALL));
    stream.gate(true, true, true, t0 + 10 * STALL);
    assert!(stream.watchdog(t0 + 11 * STALL + MS(31)));
    assert_eq!(stream.counts.stalls, 2);
}

#[test]
fn budget_takes_a_ticks_values_all_or_none_and_yields_to_waiting_changes_and_events_always_go() {
    let t0 = Instant::now();
    // 60 a second at 30 Hz: room for 4.
    let mut bucket = TokenBucket::new(60, 30.0, t0);
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    let five = [
        (VALUE, 1),
        (VALUE, 2),
        (EVENT, 3),
        (VALUE, 4),
        (VALUE, 5),
        (VALUE, 6),
    ];
    stream.arrive(block(0, MS(0), MS(1), &five), t0);
    stream.stamp(t0);
    let mut budget = StreamBudget::new(&mut bucket, false);
    assert_eq!(send_all(&mut stream, 0, t0, Some(&mut budget)), [(0, 3, E)]);
    assert_eq!(stream.routes[0].counts.budget, 5);
    assert_eq!(stream.routes[0].take_budget(), 5);
    assert_eq!(stream.routes[0].take_budget(), 0);
    // The event took one token: three are left, but a change waiting for room comes first.
    let three = [(VALUE, 7), (VALUE, 8), (VALUE, 9)];
    stream.arrive(block(1, MS(1), MS(2), &three), t0);
    stream.stamp(t0 + MS(1));
    let mut waiting = StreamBudget::new(&mut bucket, true);
    assert!(send_all(&mut stream, 0, t0 + MS(1), Some(&mut waiting)).is_empty());
    assert_eq!(stream.routes[0].take_budget(), 3);
    stream.arrive(block(2, MS(2), MS(3), &three), t0);
    stream.stamp(t0 + MS(2));
    let mut budget = StreamBudget::new(&mut bucket, false);
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(2), Some(&mut budget)).len(),
        3
    );
}

/// Removal (decided 2026-12-03): every value goes unsent; every event still goes at
/// its due time through the routes as they stood: the stamped ones, the queued ones (rendered a
/// lead ahead: the generator counts their Ends sent), one rendered before the generator heard,
/// then the last block's Ends, never early.
#[test]
fn a_going_stream_sends_every_event_it_holds_then_its_last_blocks_ends_at_their_due_times() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(10), &[(VALUE, 9), (EVENT, 1)]), t0);
    stream.arrive(block(1, MS(50), MS(60), &[(VALUE, 8), (EVENT, 2)]), t0);
    stream.stamp(t0 + MS(10));
    let removed = t0 + MS(20);
    stream.depart(removed);
    assert!(!stream.is_gone(removed));
    let ordinary = block(2, MS(60), MS(70), &[(EVENT, 3)]);
    assert!(
        stream.arrive(ordinary, removed).is_none(),
        "rendered before the generator heard"
    );
    let mut last = block(3, MS(60), MS(70), &[(VALUE, 4), (EVENT, 5), (EVENT, 6)]);
    last.last = true;
    assert!(stream.arrive(last, removed + MS(1)).is_none());
    assert!(
        send_all(&mut stream, 0, removed + MS(1), None).is_empty(),
        "nothing early"
    );
    assert!(send_all(&mut stream, 0, t0 + MS(99), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(100), None),
        [(0, 1, E)],
        "the stamped event at its due time, its value discarded"
    );
    assert!(!stream.is_gone(t0 + MS(100)));
    assert!(
        send_all(&mut stream, 0, removed + MS(101), None).is_empty(),
        "the Ends wait for the events before them"
    );
    assert!(send_all(&mut stream, 0, t0 + MS(149), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(150), None),
        [(1, 2, E)],
        "the queued tick's event at its due time"
    );
    assert!(send_all(&mut stream, 0, t0 + MS(159), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(160), None),
        [(2, 3, E), (3, 5, E), (3, 6, E)],
        "then the Ends, events only"
    );
    assert_eq!(stream.routes[0].counts.discarded, 3, "values 9, 8 and 4");
    assert!(stream.is_gone(t0 + MS(160)));
    assert_eq!(stream.counts.stale, 0);
    // Without a last block, it is forgotten after FINAL_WAIT.
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.depart(t0);
    assert!(!stream.is_gone(t0 + FINAL_WAIT - Duration::from_nanos(1)));
    assert!(stream.is_gone(t0 + FINAL_WAIT));
    // Behind a closed valve, only the Ends go (decided 2026-12-04).
    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, false, true, t0);
    stream.depart(t0);
    let mut last = block(0, MS(0), MS(10), &[(VALUE, 7), (EVENT, 1), (END, 2)]);
    last.last = true;
    assert!(stream.arrive(last, t0).is_none());
    assert_eq!(
        send_all(&mut stream, 0, t0, None),
        [(0, 2, E)],
        "the End only"
    );
    assert_eq!(
        stream.routes[0].counts.discarded, 2,
        "the value and the event"
    );
    assert!(stream.is_gone(t0));
}

/// Pulse's outputs with a third, an End (`END`), as a generator that ends its points declares.
pub(super) fn ended_stream_with(routes: &[(TrackId, f64)]) -> Stream {
    let mut decl = decl();
    decl.outputs.push(StreamOutput {
        key: "end".into(),
        name: "End".into(),
        address: OscAddress::Relative("/end".into()),
        class: StreamClass::Event,
        ends: true,
    });
    let mut stream = Stream::new(ID, decl, 0);
    stream.set_routes(
        routes
            .iter()
            .map(|&(output, delay)| {
                let addresses = vec![Some("/v".into()), Some("/e".into()), Some("/end".into())];
                (output, delay, addresses)
            })
            .collect(),
    );
    stream
}

/// A stream removed behind a closed valve (decided 2026-12-04): the End stamped before the valve
/// closed goes at its due time; the held tick's End goes at once at the removal (run time has
/// frozen short of it), plus the delay; then the last block's Ends. No value and no other event
/// goes, and each is counted discarded.
#[test]
fn a_stream_removed_behind_a_closed_valve_sends_its_ends_and_nothing_else() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(
        block(0, MS(0), MS(40), &[(VALUE, 9), (EVENT, 1), (END, 2)]),
        t0,
    );
    stream.arrive(
        block(1, MS(40), MS(80), &[(VALUE, 8), (EVENT, 3), (END, 4)]),
        t0,
    );
    stream.stamp(t0 + MS(10));
    stream.gate(true, false, true, t0 + MS(20));
    let removed = t0 + MS(30);
    stream.depart(removed);
    let mut last = block(1, MS(40), MS(80), &[(EVENT, 5), (END, 6), (END, 7)]);
    last.last = true;
    assert!(stream.arrive(last, removed + MS(1)).is_none());
    assert!(send_all(&mut stream, 0, t0 + MS(99), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(100), None),
        [(0, 2, E)],
        "the End stamped before the valve closed"
    );
    assert!(send_all(&mut stream, 0, removed + MS(99), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, removed + MS(100), None),
        [(1, 4, E)],
        "the held tick's End, at once plus the delay"
    );
    assert_eq!(
        send_all(&mut stream, 0, removed + MS(101), None),
        [(1, 6, E), (1, 7, E)],
        "the last block's Ends"
    );
    assert_eq!(
        stream.routes[0].counts.discarded, 5,
        "values 9, 8; events 1, 3, 5"
    );
    assert!(stream.is_gone(removed + MS(101)));
}

/// A valve closing keeps the stamped Ends of points that left before it (decided 2026-12-04): the
/// generator has counted them sent, so a dropped one would leave its point on the receiver for
/// good. Everything else stamped is discarded, and blocks stamped after the valve reopens go whole.
#[test]
fn a_closing_valve_keeps_the_stamped_ends_and_discards_the_rest() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(
        block(0, MS(0), MS(10), &[(VALUE, 9), (EVENT, 1), (END, 2)]),
        t0,
    );
    stream.arrive(block(1, MS(10), MS(20), &[(VALUE, 8), (EVENT, 3)]), t0);
    stream.stamp(t0 + MS(15));
    stream.gate(true, false, true, t0 + MS(20));
    assert_eq!(
        stream.routes[0].counts.discarded, 2,
        "the block without an End, at the closing"
    );
    assert!(send_all(&mut stream, 0, t0 + MS(99), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(100), None),
        [(0, 2, E)],
        "the End at its due time"
    );
    assert!(send_all(&mut stream, 0, t0 + MS(150), None).is_empty());
    assert_eq!(stream.routes[0].counts.discarded, 4);
    stream.gate(true, true, true, t0 + MS(200));
    stream.arrive(
        block(2, MS(30), MS(40), &[(VALUE, 7), (EVENT, 5), (END, 6)]),
        t0 + MS(200),
    );
    stream.stamp(t0 + MS(210));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(310), None),
        [(2, 7, V), (2, 5, E), (2, 6, E)],
        "reopened: whole"
    );
}

/// Stop inside the lead, then removal while stopped: the tick due after the Stop was held, and
/// run time won't move again for this stream, so its events go at once at the removal (plus the
/// delay), ahead of the last block's Ends.
#[test]
fn a_stream_removed_while_stopped_sends_its_held_events_at_once_then_its_ends() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 100.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(10), MS(40), &[(EVENT, 1)]), t0);
    stream.arrive(block(1, MS(40), MS(70), &[(VALUE, 8), (EVENT, 2)]), t0);
    stream.gate(false, true, true, t0 + MS(20));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(110), None),
        [(0, 1, E)],
        "the delayed tail"
    );
    let removed = t0 + MS(500);
    stream.depart(removed);
    let mut last = block(1, MS(40), MS(70), &[(EVENT, 5)]);
    last.last = true;
    assert!(stream.arrive(last, removed + MS(1)).is_none());
    assert!(send_all(&mut stream, 0, removed + MS(99), None).is_empty());
    assert_eq!(
        send_all(&mut stream, 0, removed + MS(100), None),
        [(1, 2, E)],
        "the held tick's event, its value discarded"
    );
    assert_eq!(
        send_all(&mut stream, 0, removed + MS(101), None),
        [(1, 5, E)]
    );
    assert!(stream.is_gone(removed + MS(101)));
}

/// At shutdown a going stream waits `FINAL_WAIT` for its last block from when the generator thread
/// was told, not from its departure: a full control queue can hold the removal back. One whose last
/// block came waits no longer.
#[test]
fn a_going_stream_waits_for_its_last_block_from_when_the_thread_was_told() {
    let t0 = Instant::now();
    let told = t0 + MS(150);
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.depart(t0);
    stream.wait_from(told);
    assert!(!stream.is_gone(told + FINAL_WAIT - Duration::from_nanos(1)));
    let mut last = block(0, MS(0), MS(10), &[(EVENT, 1)]);
    last.last = true;
    assert!(stream.arrive(last, told + MS(60)).is_none());
    assert_eq!(
        send_all(&mut stream, 0, told + MS(60), None),
        [(0, 1, E)],
        "the Ends of a last block that came after FINAL_WAIT from the departure"
    );
    assert!(stream.is_gone(told + MS(60)));
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.depart(t0);
    let mut last = block(0, MS(0), MS(10), &[(EVENT, 1)]);
    last.last = true;
    stream.arrive(last, t0);
    stream.wait_from(told);
    send_all(&mut stream, 0, t0, None);
    assert!(
        stream.is_gone(t0),
        "its last block came: it waits no longer"
    );
}

#[test]
fn a_full_route_skips_its_oldest_values_and_keeps_its_events() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 1000.0)]);
    stream.gate(true, true, true, t0);
    let ticks = route::ROUTE_CAP as u64 + 2;
    for k in 0..ticks {
        let at = MS(k);
        stream.arrive(
            block(k, at, at + MS(1), &[(VALUE, k as i32), (EVENT, -1)]),
            t0,
        );
    }
    stream.stamp(t0 + MS(ticks));
    // Send them one tick at a time, each as it falls due, so none supersedes another.
    let mut values = Vec::new();
    let mut events = 0;
    for k in 0..ticks {
        for (tick, n, class) in send_all(&mut stream, 0, t0 + MS(1000 + k), None) {
            match class {
                V => values.push((tick, n)),
                E => events += 1,
            }
        }
    }
    assert_eq!(events, ticks, "every event");
    assert_eq!(
        values.len() as u64,
        ticks - 2,
        "the two oldest ticks' values skipped"
    );
    assert_eq!(values[0], (2, 2));
}

/// What the face shows of a stream: value messages superseded or Budget-skipped count as
/// skipped, a route that fell far behind loses messages, and both survive the route going.
#[test]
fn a_stream_counts_the_values_it_skipped_and_the_messages_a_far_behind_route_lost() {
    let t0 = Instant::now();
    let mut stream = stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    for k in 0..3u64 {
        let at = MS(10 * k);
        stream.arrive(block(k, at, at + MS(10), &[(VALUE, 0), (EVENT, 1)]), t0);
    }
    stream.stamp(t0 + MS(25));
    send_all(&mut stream, 0, t0 + MS(25), None);
    assert_eq!(
        (stream.skipped(), stream.lost()),
        (2, 0),
        "two values superseded"
    );
    stream.set_routes(Vec::new());
    assert_eq!(stream.skipped(), 2, "the count survives its route");

    // A route that waits a second on a delay, while ticks keep coming: past its hard cap it
    // drops its oldest blocks whole, events included.
    let mut stream = stream_with(&[(OUT, 1000.0)]);
    stream.gate(true, true, true, t0);
    let ticks = route::ROUTE_HARD_CAP as u64 + 3;
    for k in 0..ticks {
        let at = MS(k);
        stream.arrive(block(k, at, at + MS(1), &[(VALUE, 0), (EVENT, 1)]), t0);
        stream.stamp(t0 + MS(k));
    }
    assert_eq!(stream.routes[0].counts.overflowed, 6, "three blocks of two");
    assert_eq!(stream.lost(), 6);
    assert_eq!(
        stream.routes[0].counts.discarded, 0,
        "overflow is not the user's own edit"
    );
    stream.set_routes(Vec::new());
    assert_eq!(stream.lost(), 6, "the count survives its route");
    assert_eq!(stream.counts.unrouted as usize, 2 * route::ROUTE_HARD_CAP);
}

// The shell, over a project.

/// The scheduler tests' project with a Pulse device on track 1, which routes to output 201.
pub(super) fn project(delay_ms: f64) -> Project {
    let mut project = crate::scheduler::tests::project(delay_ms, true);
    project.tracks[0].devices.push(Device {
        id: DEVICE,
        name: "Pulse".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Pulse(PulseDevice::default()),
    });
    project
}

struct Rig {
    streams: Streams,
    blocks: SyncSender<Block>,
    stages: OutputStages,
    reaper: Reaper,
    project: Project,
}

impl Rig {
    fn new(project: Project, t0: Instant) -> Self {
        let (blocks, queue) = channel();
        let mut streams = Streams::new(queue);
        let reaper = Reaper::spawn().unwrap();
        streams.update(&project, t0);
        let stages = OutputStages::new(&project, parameter_controls::controls(&project), t0);
        Self {
            streams,
            blocks,
            stages,
            reaper,
            project,
        }
    }

    /// Apply a project edit at `at` as `commands::apply` does: routes first, then the gates.
    fn edit(&mut self, edit: impl FnOnce(&mut Project), playing: bool, at: Instant) {
        edit(&mut self.project);
        self.stages.update_project(&self.project, at);
        self.streams.update(&self.project, at);
        self.streams.gate_stored(&self.project, playing, at);
    }

    fn feed(&mut self, block: Block, now: Instant) {
        self.blocks.try_send(block).unwrap();
        self.streams.receive(now);
    }

    /// Every packet due at `now`, each as (address, first Int argument) per message.
    fn packets(&mut self, now: Instant) -> Vec<Vec<(String, i32)>> {
        self.streams.receive(now);
        let mut packets = Vec::new();
        while let Some(packet) =
            self.streams
                .next_packet(now, &self.project, &mut self.stages, &|_| true)
        {
            let mut messages = Vec::new();
            flatten(&packet.packet, &mut messages);
            assert_eq!(messages.len(), packet.sources.len());
            packets.push(messages);
        }
        packets
    }

    fn messages(&mut self, now: Instant) -> Vec<(String, i32)> {
        self.packets(now).into_iter().flatten().collect()
    }
}

fn flatten(packet: &OscPacket, into: &mut Vec<(String, i32)>) {
    match packet {
        OscPacket::Message(message) => {
            let n = match message.args.first() {
                Some(OscType::Int(n)) => *n,
                _ => panic!("an Int"),
            };
            into.push((message.addr.clone(), n));
        }
        OscPacket::Bundle(bundle) => bundle.content.iter().for_each(|p| flatten(p, into)),
    }
}

fn mute(project: &mut Project) {
    project.tracks[0].mixer.active = false;
}

fn solo_elsewhere(project: &mut Project) {
    let mut soloed = Track::new(TrackId(2), "Solo", project.scenes.len());
    soloed.mixer.solo = true;
    project.tracks.push(soloed);
}

fn device_off(project: &mut Project) {
    project.tracks[0]
        .devices
        .iter_mut()
        .find(|device| device.id == DEVICE)
        .unwrap()
        .active = false;
}

fn output_off(project: &mut Project) {
    project.outputs[0].mixer.active = false;
}

/// A closed valve sends nothing, in the shape of `oneshots`' prune tests.
#[test]
fn a_closed_valve_sends_nothing_discards_stamped_ticks_and_reopening_resumes_at_the_next_tick() {
    type Close = fn(&mut Project);
    let closes: [(&str, Close); 4] = [
        ("track Activator", mute),
        ("Solo elsewhere", solo_elsewhere),
        ("Device On", device_off),
        ("output Activator", output_off),
    ];
    for (case, close) in closes {
        let t0 = Instant::now();
        let mut rig = Rig::new(project(50.0), t0);
        rig.streams.gate_stored(&rig.project, true, t0);
        rig.feed(block(0, MS(0), MS(20), &[(EVENT, 1)]), t0);
        rig.feed(block(1, MS(20), MS(40), &[(EVENT, 2)]), t0);
        rig.feed(block(2, MS(40), MS(60), &[(EVENT, 3)]), t0);
        assert!(
            rig.messages(t0 + MS(5)).is_empty(),
            "{case}: tick 0 waits on the delay"
        );
        let open = rig.project.clone();
        rig.edit(close, true, t0 + MS(25));
        assert!(
            rig.messages(t0 + MS(500)).is_empty(),
            "{case}: nothing leaks"
        );
        let run = rig.streams.stream(ID).unwrap().run_time(t0 + MS(500));
        if case == "output Activator" {
            // The track's gate is open: run time moves on, and tick 2 is stamped for no route.
            assert_eq!(run, RunTime::from_duration(MS(500)), "{case}");
            rig.edit(|p| *p = open, true, t0 + MS(1000));
            rig.feed(block(3, MS(1010), MS(1030), &[(EVENT, 4)]), t0 + MS(1000));
            assert!(rig.messages(t0 + MS(1059)).is_empty(), "{case}");
            assert_eq!(
                rig.messages(t0 + MS(1060)),
                [("/pulse/beat".to_owned(), 4)],
                "{case}: the reopened route starts at the next tick"
            );
        } else {
            assert_eq!(run, RunTime::from_duration(MS(25)), "{case}: frozen");
            // Reopen: tick 2 (run 40 ms) was held; it goes 15 ms of run time later, plus 50.
            rig.edit(|p| *p = open, true, t0 + MS(1000));
            assert!(rig.messages(t0 + MS(1064)).is_empty(), "{case}");
            assert_eq!(
                rig.messages(t0 + MS(1065)),
                [("/pulse/beat".to_owned(), 3)],
                "{case}: ticks 0 and 1 were discarded"
            );
        }
    }
}

/// A path edit reaches the very next packet, even part-way through a tick.
#[test]
fn a_path_edit_reaches_the_next_packet_of_a_tick() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(0.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    rig.feed(block(0, MS(0), MS(20), &[(EVENT, 1), (EVENT, 2)]), t0);
    let first = rig
        .streams
        .next_packet(t0, &rig.project, &mut rig.stages, &|_| true)
        .unwrap();
    let mut messages = Vec::new();
    flatten(&first.packet, &mut messages);
    assert_eq!(messages, [("/pulse/beat".to_owned(), 1)]);
    rig.edit(
        |p| p.tracks[0].path = Path::new("/rig").unwrap(),
        true,
        t0 + MS(1),
    );
    assert_eq!(
        rig.messages(t0 + MS(1)),
        [("/rig/pulse/beat".to_owned(), 2)],
        "the same tick's next packet"
    );
}

#[test]
fn bundle_on_packs_one_class_per_datagram_in_emitted_order() {
    let t0 = Instant::now();
    let mut project = project(0.0);
    project.outputs[0].output.as_mut().unwrap().stage.bundle = true;
    let mut rig = Rig::new(project, t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let messages = [(EVENT, 1), (EVENT, 2), (VALUE, 3), (VALUE, 4), (EVENT, 5)];
    rig.feed(block(0, MS(0), MS(20), &messages), t0);
    let packets = rig.packets(t0);
    let ints: Vec<Vec<i32>> = packets
        .iter()
        .map(|packet| packet.iter().map(|(_, n)| *n).collect())
        .collect();
    assert_eq!(ints, [vec![1, 2], vec![3, 4], vec![5]]);
    // Many fill datagrams of at most one MTU each.
    let many: Vec<_> = (0..200).map(|n| (VALUE, n)).collect();
    rig.feed(block(1, MS(20), MS(40), &many), t0);
    let packets = rig.packets(t0 + MS(20));
    assert!(packets.len() > 1);
    assert_eq!(packets.iter().map(Vec::len).sum::<usize>(), 200);
}

#[test]
fn an_unresolved_output_passes_its_due_ticks_unsent_and_is_named_for_the_report() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(0.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    rig.feed(block(0, MS(0), MS(20), &[(EVENT, 1), (VALUE, 2)]), t0);
    let packet = rig
        .streams
        .next_packet(t0, &rig.project, &mut rig.stages, &|_| false);
    assert!(packet.is_none());
    assert_eq!(rig.streams.unresolved, Some(OUT));
    assert!(!rig.streams.ready(t0), "nothing left waiting");
    assert!(rig.messages(t0).is_empty());
}

/// Removal (decided 2026-12-03) at +100 ms delay: the events already stamped still go
/// at their due times, though the device has gone, then the last block's Ends, each once,
/// through the routes as they stood; the stamped values don't; then the stream is forgotten.
#[test]
fn removing_the_device_sends_its_stamped_events_and_last_blocks_ends_once_through_the_routes_as_they_stood()
 {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(100.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    rig.feed(block(0, MS(0), MS(20), &[(EVENT, 1)]), t0);
    rig.feed(block(1, MS(20), MS(40), &[(VALUE, 8), (EVENT, 2)]), t0);
    assert!(rig.messages(t0 + MS(25)).is_empty());
    let removed = t0 + MS(30);
    rig.edit(
        |p| p.tracks[0].devices.retain(|device| device.id != DEVICE),
        true,
        removed,
    );
    let mut last = block(2, MS(40), MS(60), &[(VALUE, 3), (EVENT, 4), (EVENT, 5)]);
    last.last = true;
    rig.feed(last, removed + MS(1));
    assert!(rig.messages(removed + MS(1)).is_empty(), "nothing early");
    assert!(rig.messages(t0 + MS(99)).is_empty());
    let beat = |n| ("/pulse/beat".to_owned(), n);
    assert_eq!(rig.messages(t0 + MS(100)), [beat(1)]);
    assert_eq!(rig.messages(t0 + MS(120)), [beat(2)], "its value discarded");
    assert!(rig.messages(removed + MS(100)).is_empty());
    assert_eq!(rig.messages(removed + MS(101)), [beat(4), beat(5)]);
    assert!(rig.messages(removed + MS(500)).is_empty(), "once");
    let mut sender = crate::sender::OscSender::bind("127.0.0.1:0").unwrap();
    let (queue, _events) = std::sync::mpsc::sync_channel(8);
    let mut tx = crate::scheduler::EventSink::new(queue);
    rig.streams.housekeep(
        removed + MS(501),
        &rig.project,
        &mut sender,
        &mut tx,
        &rig.reaper,
    );
    assert!(rig.streams.stream(ID).is_none(), "forgotten");
    assert!(!rig.streams.going());
}

#[test]
fn removing_the_track_keeps_the_route_it_had_for_the_last_block() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(0.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    rig.edit(|p| p.tracks.retain(|track| track.id != TRACK), true, t0);
    let mut last = block(0, MS(0), MS(20), &[(EVENT, 7)]);
    last.last = true;
    rig.feed(last, t0);
    assert_eq!(rig.messages(t0), [("/pulse/beat".to_owned(), 7)]);
}

/// Delete, Undo, then Redo on a +200 ms route: two instances of the stream go, the first still
/// draining its delayed messages when the second's last block arrives. Each last block reaches
/// its own instance (by epoch), so each instance's Ends go once.
#[test]
fn each_instance_of_a_deleted_restored_and_deleted_device_sends_its_own_ends() {
    let t0 = Instant::now();
    let mut rig = Rig::new(project(200.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let first = rig.streams.stream(ID).unwrap().epoch;
    let device = rig.project.tracks[0].devices.clone();
    rig.edit(|p| p.tracks[0].devices.clear(), true, t0 + MS(1));
    rig.edit(|p| p.tracks[0].devices = device, true, t0 + MS(2));
    let second = rig.streams.live[0].epoch;
    rig.edit(|p| p.tracks[0].devices.clear(), true, t0 + MS(3));
    for (epoch, end, at) in [(first, 1, MS(4)), (second, 2, MS(5))] {
        let mut last = block(0, MS(0), MS(20), &[(EVENT, end)]);
        (last.epoch, last.last) = (epoch, true);
        rig.feed(last, t0 + at);
    }
    let beat = |n| ("/pulse/beat".to_owned(), n);
    assert!(rig.messages(t0 + MS(203)).is_empty());
    assert_eq!(rig.messages(t0 + MS(204)), [beat(1)]);
    assert_eq!(rig.messages(t0 + MS(205)), [beat(2)]);
}

/// The scheduler tests' project with a Particles device (Update and End on) on track 1.
fn particles_project(delay_ms: f64) -> Project {
    let mut project = project(delay_ms);
    particles(&mut project).kind = DeviceKind::Particles(Box::default());
    project
}

fn particles(project: &mut Project) -> &mut Device {
    project.tracks[0]
        .devices
        .iter_mut()
        .find(|device| device.id == DEVICE)
        .unwrap()
}

/// A declaration edit over a project: editing the End template's address while points end within the lead
/// sends the Ends already rendered to the address they were made for, each at its due time, and
/// only the new shape's messages to the new address; the old shape's values go nowhere.
#[test]
fn an_address_edit_sends_the_ends_already_rendered_to_the_old_address_at_their_times() {
    const UPDATE: u8 = 0;
    const END: u8 = 1;
    let t0 = Instant::now();
    let mut rig = Rig::new(particles_project(100.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let old = rig.streams.stream(ID).unwrap().epoch;
    rig.feed(block(0, MS(0), MS(40), &[(UPDATE, 1), (END, 2)]), t0);
    rig.feed(block(1, MS(40), MS(80), &[(UPDATE, 1), (END, 3)]), t0);
    assert!(rig.messages(t0 + MS(10)).is_empty());
    rig.edit(
        |p| {
            let DeviceKind::Particles(device) = &mut particles(p).kind else {
                unreachable!()
            };
            device.settings.end.as_mut().unwrap().address = OscAddress::Relative("/pt/gone".into());
        },
        true,
        t0 + MS(20),
    );
    let new = rig.streams.live[0].epoch;
    assert_ne!(new, old);
    let mut late = block(2, MS(60), MS(80), &[(UPDATE, 1), (END, 4)]);
    late.epoch = old;
    rig.feed(late, t0 + MS(21));
    let mut renewed = block(2, MS(80), MS(120), &[(UPDATE, 5), (END, 6)]);
    renewed.epoch = new;
    rig.feed(renewed, t0 + MS(22));
    let at = |path: &str, n| (path.to_owned(), n);
    assert!(rig.messages(t0 + MS(99)).is_empty());
    assert_eq!(rig.messages(t0 + MS(100)), [at("/pt/clear", 2)]);
    assert!(rig.messages(t0 + MS(139)).is_empty());
    assert_eq!(rig.messages(t0 + MS(140)), [at("/pt/clear", 3)]);
    assert_eq!(rig.messages(t0 + MS(160)), [at("/pt/clear", 4)]);
    assert_eq!(
        rig.messages(t0 + MS(180)),
        [at("/pt", 5), at("/pt/gone", 6)],
        "the new shape at the new address"
    );
}

/// An edit to the Update template only keeps the End address. If a stall leaves the old shape's
/// End and the successor's End both due at one pass, the old one goes first, whatever the turn:
/// a live stream's route waits while a going stream of its id has work due to the same output,
/// so a reused slot's events reach the receiver in the order they were made.
#[test]
fn after_a_stall_the_old_shapes_due_events_go_before_its_successors() {
    const UPDATE: u8 = 0;
    const END: u8 = 1;
    let t0 = Instant::now();
    let mut rig = Rig::new(particles_project(100.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let old = rig.streams.stream(ID).unwrap().epoch;
    let mut first = block(0, MS(0), MS(40), &[(UPDATE, 1), (END, 2)]);
    first.epoch = old;
    rig.feed(first, t0);
    rig.edit(
        |p| {
            let DeviceKind::Particles(device) = &mut particles(p).kind else {
                unreachable!()
            };
            device.settings.update.address = OscAddress::Relative("/pt/moved".into());
        },
        true,
        t0 + MS(1),
    );
    let new = rig.streams.live[0].epoch;
    assert_ne!(new, old);
    let mut renewed = block(1, MS(40), MS(80), &[(UPDATE, 5), (END, 6)]);
    renewed.epoch = new;
    rig.feed(renewed, t0 + MS(2));
    // Nothing is taken between t0 + 2 ms and t0 + 150 ms: the old End (due at 100 ms) and the
    // new tick (due at 140 ms) are both due at the one pass.
    let at = |path: &str, n| (path.to_owned(), n);
    assert_eq!(
        rig.messages(t0 + MS(150)),
        [at("/pt/clear", 2), at("/pt/moved", 5), at("/pt/clear", 6)],
        "the old shape's End first"
    );
}

/// A block that arrives late, its run time before the valve closed (after a mute, and after a
/// Stop then a mute), is stamped behind the closed valve and passes its End only: nothing else
/// passes a closed valve.
#[test]
fn a_late_block_stamped_behind_a_closed_valve_passes_its_ends_only() {
    for stopped in [false, true] {
        let t0 = Instant::now();
        let mut stream = ended_stream_with(&[(OUT, 0.0)]);
        stream.gate(true, true, true, t0);
        if stopped {
            stream.gate(false, true, true, t0 + MS(30));
        }
        stream.gate(!stopped, false, true, t0 + MS(35));
        stream.arrive(
            block(0, MS(20), MS(40), &[(VALUE, 9), (EVENT, 1), (END, 2)]),
            t0 + MS(40),
        );
        stream.stamp(t0 + MS(40));
        assert_eq!(
            send_all(&mut stream, 0, t0 + MS(40), None),
            [(0, 2, E)],
            "stopped {stopped}: the End only"
        );
        assert_eq!(stream.routes[0].counts.discarded, 2, "stopped {stopped}");
    }
}

/// The valve closes while the front block is part-sent (Bundle Off sends one message a packet,
/// and a command applies between packets): what was sent isn't sent again, and of the rest only
/// the End goes. A front left with no End goes, and the next block starts from its first message.
#[test]
fn a_valve_closing_on_a_part_sent_block_sends_its_remaining_ends_once() {
    let t0 = Instant::now();
    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(
        block(0, MS(0), MS(10), &[(END, 1), (EVENT, 2), (END, 3)]),
        t0,
    );
    stream.stamp(t0);
    assert_eq!(send_some(&mut stream, 0, t0, 1, None), [(0, 1, E)]);
    stream.gate(true, false, true, t0 + MS(1));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(1), None),
        [(0, 3, E)],
        "End 1 not again, Start 2 discarded"
    );
    assert_eq!(stream.routes[0].counts.discarded, 1);

    let mut stream = ended_stream_with(&[(OUT, 0.0)]);
    stream.gate(true, true, true, t0);
    stream.arrive(block(0, MS(0), MS(10), &[(END, 1), (EVENT, 2)]), t0);
    stream.arrive(block(1, MS(0), MS(10), &[(END, 4), (END, 5)]), t0);
    stream.stamp(t0);
    assert_eq!(send_some(&mut stream, 0, t0, 1, None), [(0, 1, E)]);
    stream.gate(true, false, true, t0 + MS(1));
    assert_eq!(
        send_all(&mut stream, 0, t0 + MS(1), None),
        [(1, 4, E), (1, 5, E)],
        "the next block from its first message"
    );
    assert_eq!(stream.routes[0].counts.discarded, 1, "Start 2");
}

// Ends through a closed valve (decided 2026-12-04), over a project: a Particles device with Start
// on, so its outputs are Update (0), Start (1) and End (2).

const P_UPDATE: u8 = 0;
const P_START: u8 = 1;
const P_END: u8 = 2;

/// `particles_project` with the Start message on, at `/pt/start`.
fn started_particles_project(delay_ms: f64) -> Project {
    let mut project = particles_project(delay_ms);
    let DeviceKind::Particles(device) = &mut particles(&mut project).kind else {
        unreachable!()
    };
    let mut start = device.settings.end.clone().unwrap();
    start.address = OscAddress::Relative("/pt/start".into());
    device.settings.start = Some(start);
    project
}

fn edit_end_address(project: &mut Project) {
    let DeviceKind::Particles(device) = &mut particles(project).kind else {
        unreachable!()
    };
    device.settings.end.as_mut().unwrap().address = OscAddress::Relative("/pt/gone".into());
}

fn delete_device(project: &mut Project) {
    project.tracks[0]
        .devices
        .retain(|device| device.id != DEVICE);
}

fn delete_track(project: &mut Project) {
    project.tracks.retain(|track| track.id != TRACK);
}

/// Deleting the device or its track while the track is muted or the device off sends every End
/// and nothing else: the End stamped before the closing at its due time, the held tick's End at
/// once at the removal plus the delay, then the farewell's Ends. Its Starts and Updates stay
/// unsent; the points were frozen until the removal.
#[test]
fn removing_a_muted_or_off_particles_device_sends_its_ends_and_nothing_else() {
    type Edit = fn(&mut Project);
    let closes: [(&str, Edit); 2] = [("muted", mute), ("device off", device_off)];
    let removals: [(&str, Edit); 2] = [("device", delete_device), ("track", delete_track)];
    for (closed, close) in closes {
        for (removed, remove) in removals {
            let case = format!("{removed} deleted, {closed}");
            let t0 = Instant::now();
            let mut rig = Rig::new(started_particles_project(100.0), t0);
            rig.streams.gate_stored(&rig.project, true, t0);
            let epoch = rig.streams.stream(ID).unwrap().epoch;
            rig.feed(
                block(0, MS(0), MS(40), &[(P_UPDATE, 1), (P_START, 2), (P_END, 3)]),
                t0,
            );
            rig.feed(
                block(
                    1,
                    MS(40),
                    MS(80),
                    &[(P_UPDATE, 1), (P_START, 4), (P_END, 5)],
                ),
                t0,
            );
            assert!(rig.messages(t0 + MS(10)).is_empty(), "{case}");
            rig.edit(close, true, t0 + MS(20));
            rig.edit(remove, true, t0 + MS(30));
            let mut last = block(1, MS(40), MS(80), &[(P_START, 6), (P_END, 7), (P_END, 8)]);
            last.epoch = epoch;
            last.last = true;
            rig.feed(last, t0 + MS(31));
            let at = |n| ("/pt/clear".to_owned(), n);
            assert!(rig.messages(t0 + MS(99)).is_empty(), "{case}");
            assert_eq!(
                rig.messages(t0 + MS(100)),
                [at(3)],
                "{case}: stamped before"
            );
            assert!(rig.messages(t0 + MS(129)).is_empty(), "{case}");
            assert_eq!(rig.messages(t0 + MS(130)), [at(5)], "{case}: held");
            assert_eq!(
                rig.messages(t0 + MS(131)),
                [at(7), at(8)],
                "{case}: farewell"
            );
            assert!(
                rig.messages(t0 + MS(2_000)).is_empty(),
                "{case}: nothing more"
            );
        }
    }
}

/// A declaration edit (the End template's address) made while the track is muted or the device
/// off: the old shape's held End goes at once, to the address it was made for, plus the delay,
/// with the End stamped before the closing at its time; its held Start and Update are discarded,
/// counted, never sent. The new shape is untouched: reopened, it sends whole, at the new address.
#[test]
fn a_declaration_edit_behind_a_closed_valve_sends_the_old_shapes_ends_only() {
    type Edit = fn(&mut Project);
    let closes: [(&str, Edit); 2] = [("muted", mute), ("device off", device_off)];
    for (case, close) in closes {
        let t0 = Instant::now();
        let mut rig = Rig::new(started_particles_project(100.0), t0);
        rig.streams.gate_stored(&rig.project, true, t0);
        let open = rig.project.clone();
        rig.feed(
            block(0, MS(0), MS(40), &[(P_UPDATE, 1), (P_START, 2), (P_END, 3)]),
            t0,
        );
        rig.feed(
            block(
                1,
                MS(40),
                MS(80),
                &[(P_UPDATE, 1), (P_START, 4), (P_END, 5)],
            ),
            t0,
        );
        assert!(rig.messages(t0 + MS(10)).is_empty(), "{case}");
        rig.edit(close, true, t0 + MS(20));
        rig.edit(edit_end_address, true, t0 + MS(30));
        let new = rig.streams.live[0].epoch;
        let at = |path: &str, n| (path.to_owned(), n);
        assert!(rig.messages(t0 + MS(99)).is_empty(), "{case}");
        assert_eq!(rig.messages(t0 + MS(100)), [at("/pt/clear", 3)], "{case}");
        assert!(rig.messages(t0 + MS(129)).is_empty(), "{case}");
        assert_eq!(
            rig.messages(t0 + MS(130)),
            [at("/pt/clear", 5)],
            "{case}: the held End, to its old address"
        );
        let discarded: u64 = rig
            .streams
            .going
            .iter()
            .flat_map(|going| &going.routes)
            .map(|route| route.counts.discarded)
            .sum();
        assert_eq!(discarded, 4, "{case}: Updates and Starts 2 and 4, counted");
        assert!(
            rig.messages(t0 + MS(500)).is_empty(),
            "{case}: nothing more"
        );
        // Reopened: the run clock froze at 20 ms and moves again from 600 ms.
        rig.edit(
            |p| {
                *p = open;
                edit_end_address(p);
            },
            true,
            t0 + MS(600),
        );
        let mut renewed = block(
            2,
            MS(30),
            MS(70),
            &[(P_UPDATE, 1), (P_START, 6), (P_END, 7)],
        );
        renewed.epoch = new;
        rig.feed(renewed, t0 + MS(601));
        assert_eq!(
            rig.messages(t0 + MS(710)),
            [at("/pt", 1), at("/pt/start", 6), at("/pt/gone", 7)],
            "{case}: the new shape, whole"
        );
    }
}

/// After a declaration edit, the old shape's events still on their way honour a mute or Device
/// Off made just after it, but for its Ends: its stamped Start and the held tick's Start are
/// discarded; its End still goes, at its due time, never early.
#[test]
fn an_old_shape_follows_a_valve_closed_just_after_the_edit_but_for_its_ends() {
    type Edit = fn(&mut Project);
    let closes: [(&str, Edit); 2] = [("muted", mute), ("device off", device_off)];
    for (case, close) in closes {
        let t0 = Instant::now();
        let mut rig = Rig::new(started_particles_project(100.0), t0);
        rig.streams.gate_stored(&rig.project, true, t0);
        rig.feed(block(0, MS(0), MS(40), &[(P_UPDATE, 1), (P_START, 2)]), t0);
        rig.feed(
            block(
                1,
                MS(40),
                MS(80),
                &[(P_UPDATE, 1), (P_START, 4), (P_END, 5)],
            ),
            t0,
        );
        assert!(rig.messages(t0 + MS(10)).is_empty(), "{case}");
        rig.edit(edit_end_address, true, t0 + MS(10));
        rig.edit(close, true, t0 + MS(20));
        let at = |path: &str, n| (path.to_owned(), n);
        assert!(
            rig.messages(t0 + MS(139)).is_empty(),
            "{case}: no Start through the closed valve"
        );
        assert_eq!(
            rig.messages(t0 + MS(140)),
            [at("/pt/clear", 5)],
            "{case}: the End at its due time"
        );
        assert!(
            rig.messages(t0 + MS(2_000)).is_empty(),
            "{case}: nothing more"
        );
    }
}

/// A device deleted with its track open, then the track muted while its stream still goes (its
/// stamped and held events wait on the delay): the removed stream follows its track's valve, so
/// its Starts are discarded and only its Ends go, at their due times.
#[test]
fn a_removed_devices_stream_follows_a_later_mute_of_its_track_but_for_its_ends() {
    let t0 = Instant::now();
    let mut rig = Rig::new(started_particles_project(100.0), t0);
    rig.streams.gate_stored(&rig.project, true, t0);
    let epoch = rig.streams.stream(ID).unwrap().epoch;
    rig.feed(
        block(0, MS(0), MS(40), &[(P_UPDATE, 1), (P_START, 2), (P_END, 3)]),
        t0,
    );
    rig.feed(block(1, MS(40), MS(80), &[(P_START, 4), (P_END, 5)]), t0);
    assert!(rig.messages(t0 + MS(5)).is_empty());
    rig.edit(delete_device, true, t0 + MS(10));
    rig.edit(mute, true, t0 + MS(20));
    let mut last = block(1, MS(40), MS(80), &[(P_START, 6), (P_END, 7)]);
    last.epoch = epoch;
    last.last = true;
    rig.feed(last, t0 + MS(21));
    let at = |n| ("/pt/clear".to_owned(), n);
    assert!(rig.messages(t0 + MS(99)).is_empty());
    assert_eq!(rig.messages(t0 + MS(100)), [at(3)], "no Start 2");
    assert!(rig.messages(t0 + MS(139)).is_empty());
    assert_eq!(
        rig.messages(t0 + MS(140)),
        [at(5), at(7)],
        "no Start 4 or 6"
    );
    assert!(rig.messages(t0 + MS(2_000)).is_empty());
}
