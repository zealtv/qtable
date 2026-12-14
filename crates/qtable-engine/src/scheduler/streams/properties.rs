//! Properties of the stream ingress (supersession, offsets, Stop and Play), over
//! generated arrivals, due times, delays, gate changes and pass times. They run the pure stream
//! and route machines, so no thread, socket or clock is involved: blocks, gate changes and pass
//! instants go in, sends come out.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::stream::Stream;
use super::tests::{EVENT, OUT, VALUE, block, send_some, stream_with};
use crate::model::{StreamClass, TrackId};

/// One generated tick: its period after the previous one (ms), whether each message is an event,
/// and how far its arrival falls from its due time (ms; negative is early).
type TickSpec = (u64, Vec<bool>, i64);

/// A block as the property knows it: its tick, run time, arrival offset from the start, and
/// each message as (its unique number, class).
struct Planned {
    tick: u64,
    at: Duration,
    arrival: Duration,
    messages: Vec<(i32, StreamClass)>,
}

/// One message a route sent: route, tick, number, class, when (after the start).
#[derive(Clone, Copy, Debug)]
struct Sent {
    route: usize,
    tick: u64,
    n: i32,
    class: StreamClass,
    at: Duration,
}

fn plan(ticks: &[TickSpec], arrival_of: impl Fn(Duration, i64) -> Duration) -> Vec<Planned> {
    let mut at = Duration::ZERO;
    let mut last_arrival = Duration::ZERO;
    ticks
        .iter()
        .enumerate()
        .map(|(k, (period, events, jitter))| {
            if k > 0 {
                at += Duration::from_millis(*period);
            }
            // Blocks arrive in tick order, as the queue from one generator delivers them.
            let arrival = arrival_of(at, *jitter).max(last_arrival);
            last_arrival = arrival;
            let messages = events
                .iter()
                .enumerate()
                .map(|(i, &event)| {
                    let n = (k * 100 + i) as i32;
                    let class = if event {
                        StreamClass::Event
                    } else {
                        StreamClass::Value
                    };
                    (n, class)
                })
                .collect();
            Planned {
                tick: k as u64,
                at,
                arrival,
                messages,
            }
        })
        .collect()
}

fn routes(delays: &[f64]) -> Vec<(TrackId, f64)> {
    delays
        .iter()
        .enumerate()
        .map(|(r, &delay)| (TrackId(OUT.0 + r as u64), delay))
        .collect()
}

fn offset(delay: f64) -> Duration {
    Duration::from_secs_f64(delay.max(0.0) / 1000.0)
}

/// Run a stream over `planned` blocks with `gates` (instant after the start, playing) applied in
/// order, passing at `passes`, each route sending up to `most` messages a pass; then one last pass
/// long after, with the gate open, sending everything left.
fn run(
    planned: &[Planned],
    delays: &[f64],
    gates: &[(Duration, bool)],
    passes: &[Duration],
    most: usize,
) -> Vec<Sent> {
    let t0 = Instant::now();
    let mut stream: Stream = stream_with(&routes(delays));
    stream.gate(true, true, true, t0);
    let mut sent = Vec::new();
    let mut next_block = 0;
    let mut next_gate = 0;
    let end = passes.last().copied().unwrap_or_default() + Duration::from_secs(10);
    for &pass in passes.iter().chain(std::iter::once(&end)) {
        let most = if pass == end { usize::MAX } else { most };
        while next_gate < gates.len() && gates[next_gate].0 <= pass {
            let (at, playing) = gates[next_gate];
            // A gate change applies after the blocks that arrived before it.
            while next_block < planned.len() && planned[next_block].arrival <= at {
                arrive(&mut stream, &planned[next_block], t0);
                next_block += 1;
            }
            stream.gate(playing, true, true, t0 + at);
            next_gate += 1;
        }
        while next_block < planned.len() && planned[next_block].arrival <= pass {
            arrive(&mut stream, &planned[next_block], t0);
            next_block += 1;
        }
        stream.stamp(t0 + pass);
        for route in 0..delays.len() {
            for (tick, n, class) in send_some(&mut stream, route, t0 + pass, most, None) {
                sent.push(Sent {
                    route,
                    tick,
                    n,
                    class,
                    at: pass,
                });
            }
        }
    }
    sent
}

fn arrive(stream: &mut Stream, planned: &Planned, t0: Instant) {
    let messages: Vec<(u8, i32)> = planned
        .messages
        .iter()
        .map(|&(n, class)| {
            let output = match class {
                StreamClass::Value => VALUE,
                StreamClass::Event => EVENT,
            };
            (output, n)
        })
        .collect();
    let block = block(
        planned.tick,
        planned.at,
        planned.at + Duration::from_millis(1),
        &messages,
    );
    assert!(stream.arrive(block, t0 + planned.arrival).is_none());
}

/// Each route's events, in emitted order, exactly once.
fn check_events(planned: &[Planned], sent: &[Sent], routes: usize) -> Result<(), TestCaseError> {
    let expected: Vec<i32> = planned
        .iter()
        .flat_map(|block| &block.messages)
        .filter(|(_, class)| *class == StreamClass::Event)
        .map(|(n, _)| *n)
        .collect();
    for route in 0..routes {
        let got: Vec<i32> = sent
            .iter()
            .filter(|s| s.route == route && s.class == StreamClass::Event)
            .map(|s| s.n)
            .collect();
        prop_assert_eq!(&got, &expected, "route {}", route);
    }
    Ok(())
}

/// Value ticks sent to a route never go backwards, and a value goes only while no newer tick is
/// due on that route (`due` gives a tick's due instant on a route, after the start, if known).
fn check_values(
    planned: &[Planned],
    sent: &[Sent],
    routes: usize,
    due: impl Fn(&Planned, usize) -> Duration,
) -> Result<(), TestCaseError> {
    for route in 0..routes {
        let values: Vec<&Sent> = sent
            .iter()
            .filter(|s| s.route == route && s.class == StreamClass::Value)
            .collect();
        for pair in values.windows(2) {
            prop_assert!(
                pair[0].tick <= pair[1].tick,
                "route {route}: tick {} after tick {}",
                pair[1].tick,
                pair[0].tick
            );
        }
        let mut seen = HashMap::new();
        for value in &values {
            prop_assert!(
                seen.insert(value.n, ()).is_none(),
                "value {} sent twice",
                value.n
            );
            for newer in planned.iter().filter(|block| block.tick > value.tick) {
                let arrived = newer.arrival <= value.at;
                prop_assert!(
                    !(arrived && due(newer, route) <= value.at),
                    "route {route}: tick {}'s value went at {:?} with tick {} due",
                    value.tick,
                    value.at,
                    newer.tick
                );
            }
        }
        // Nothing supersedes the last tick: all its values go.
        if let Some(last) = planned.last() {
            let wanted = last
                .messages
                .iter()
                .filter(|(_, class)| *class == StreamClass::Value)
                .count();
            let got = values.iter().filter(|s| s.tick == last.tick).count();
            prop_assert_eq!(got, wanted, "route {}: the last tick's values", route);
        }
    }
    Ok(())
}

fn ticks() -> impl Strategy<Value = Vec<TickSpec>> {
    prop::collection::vec(
        (
            1u64..40,
            prop::collection::vec(any::<bool>(), 0..6),
            -30i64..60,
        ),
        1..40,
    )
}

fn passes() -> impl Strategy<Value = Vec<Duration>> {
    prop::collection::vec(50u64..5_000, 1..800).prop_map(|gaps| {
        let mut at = Duration::ZERO;
        gaps.into_iter()
            .map(|gap| {
                at += Duration::from_micros(gap);
                at
            })
            .collect()
    })
}

fn delays() -> impl Strategy<Value = Vec<f64>> {
    prop::collection::vec(-1000.0f64..1000.0, 1..4)
}

/// When run time reaches `run`, after the start, under `gates` (the gate opens at the start,
/// then toggles at each listed instant, ending open).
fn wall(gates: &[(Duration, bool)], run: Duration) -> Duration {
    let mut spans = vec![(Duration::ZERO, true)];
    spans.extend_from_slice(gates);
    let mut reached = Duration::ZERO;
    for (index, &(start, open)) in spans.iter().enumerate() {
        if !open {
            continue;
        }
        match spans.get(index + 1) {
            Some(&(end, _)) => {
                let span = end.saturating_sub(start);
                if reached + span >= run {
                    return start + (run - reached);
                }
                reached += span;
            }
            None => return start + (run - reached),
        }
    }
    unreachable!("the gates end open")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// For any arrival, due and pass times, each event of each tick reaches each open
    /// route exactly once, in emitted order.
    #[test]
    fn every_event_is_sent_once_in_order(
        ticks in ticks(),
        delays in delays(),
        passes in passes(),
        most in 1usize..4,
    ) {
        let planned = plan(&ticks, |at, jitter| {
            Duration::from_millis((at.as_millis() as i64 + jitter).max(0) as u64)
        });
        let sent = run(&planned, &delays, &[], &passes, most);
        check_events(&planned, &sent, delays.len())?;
    }

    /// Value ticks sent to a route increase, and no older tick's values follow a newer
    /// one's, so a stall produces no burst.
    #[test]
    fn values_never_go_backwards_or_burst(
        ticks in ticks(),
        delays in delays(),
        passes in passes(),
        most in 1usize..4,
    ) {
        let planned = plan(&ticks, |at, jitter| {
            Duration::from_millis((at.as_millis() as i64 + jitter).max(0) as u64)
        });
        let sent = run(&planned, &delays, &[], &passes, most);
        check_values(&planned, &sent, delays.len(), |block, route| {
            block.at + offset(delays[route])
        })?;
    }

    /// Nothing leaves before its stamp plus offset, over delays in ±1000 ms, negative
    /// delay counting as zero.
    #[test]
    fn nothing_leaves_early(
        ticks in ticks(),
        delays in delays(),
        passes in passes(),
        most in 1usize..4,
    ) {
        let planned = plan(&ticks, |at, jitter| {
            Duration::from_millis((at.as_millis() as i64 + jitter).max(0) as u64)
        });
        let sent = run(&planned, &delays, &[], &passes, most);
        let by_tick: HashMap<u64, &Planned> = planned.iter().map(|b| (b.tick, b)).collect();
        for s in &sent {
            let due = by_tick[&s.tick].at + offset(delays[s.route]);
            prop_assert!(s.at >= due, "tick {} left at {:?}, due {:?}", s.tick, s.at, due);
        }
    }

    /// Across random Stops and Plays, ticks due before a Stop go (the delayed tail
    /// included) and the rest wait and go after Play, each event exactly once, shifted by the time
    /// stopped: never before the instant run time reached it plus the offset, and by the first
    /// pass after.
    #[test]
    fn stop_play_loses_and_repeats_nothing(
        ticks in ticks(),
        delays in delays(),
        passes in passes(),
        toggles in prop::collection::vec(1u64..200, 0..7),
    ) {
        let mut gates = Vec::new();
        let mut at = Duration::ZERO;
        for (index, gap) in toggles.iter().enumerate() {
            at += Duration::from_millis(*gap);
            gates.push((at, index % 2 == 1));
        }
        if gates.last().is_some_and(|&(_, playing)| !playing) {
            gates.push((at + Duration::from_millis(50), true));
        }
        // The generator renders the lead of run time ahead, so a block arrives when run time
        // reaches the lead before it.
        let lead = crate::scheduler::generators::LEAD;
        let planned = plan(&ticks, |at, _| wall(&gates, at.saturating_sub(lead)));
        let sent = run(&planned, &delays, &gates, &passes, usize::MAX);
        check_events(&planned, &sent, delays.len())?;
        let musical = |block: &Planned| wall(&gates, block.at);
        check_values(&planned, &sent, delays.len(), |block, route| {
            musical(block) + offset(delays[route])
        })?;
        let by_tick: HashMap<u64, &Planned> = planned.iter().map(|b| (b.tick, b)).collect();
        let end = passes.last().copied().unwrap_or_default();
        for s in &sent {
            let due = musical(by_tick[&s.tick]) + offset(delays[s.route]);
            prop_assert!(s.at >= due, "tick {} left at {:?}, due {:?}", s.tick, s.at, due);
            if s.class == StreamClass::Event && due <= end {
                // The first pass at or after its due instant sent it.
                let first = passes.iter().copied().find(|&pass| pass >= due).unwrap();
                prop_assert_eq!(s.at, first, "tick {} waited past its pass", s.tick);
            }
        }
    }
}
