use super::*;
use qtable_engine::meter::{MeterKind, StripMeter};
use std::time::Duration;

const TICK: f32 = 1.0 / 30.0;
const A: TrackId = TrackId(1);
const B: TrackId = TrackId(2);

/// Run `seconds` of `rate` messages a second at the 33 ms tick.
fn run(flow: &mut Flow, rate: f32, seconds: f32) {
    let mut owed = 0.0_f32;
    for _ in 0..(seconds / TICK).round() as u32 {
        owed += rate * TICK;
        let sent = owed.floor();
        owed -= sent;
        flow.step(TICK, sent as u64);
    }
}

/// `seconds` with nothing sent.
fn rest(flow: &mut Flow, seconds: f32) {
    run(flow, 0.0, seconds);
}

#[test]
fn a_stream_fills_the_column_solid_under_a_bar_at_the_same_height() {
    for rate in [60.0, 100.0, 300.0] {
        let mut flow = Flow::default();
        run(&mut flow, rate, 4.0);
        let marks = flow.marks();
        assert!(
            (marks.flow - position(rate)).abs() < 0.03,
            "{rate}/s: bar {} for {}",
            marks.flow,
            position(rate)
        );
        // Over the 70 px of travel, a gap under 3 px between the dim column and the bar is
        // solid: the bar's top keeps up with the column's.
        assert!(
            (marks.column - marks.flow).abs() * 70.0 < 3.0,
            "{rate}/s: column {} over bar {}",
            marks.column,
            marks.flow
        );
        assert!(marks.hold >= marks.column);
    }
}

#[test]
fn separate_hits_leave_a_tall_dim_column_over_a_short_bright_bar() {
    // The mockup's 2 Kick: two hits a second.
    let simulated = Flow::simulated(Pattern::Hits(2.0));
    let marks = simulated.marks();
    assert!(marks.flow > 0.0, "the bar reads the average");
    assert!(
        marks.column > marks.flow + 0.15,
        "column {} over bar {}",
        marks.column,
        marks.flow
    );
    assert!(
        marks.hold >= marks.column,
        "the peak line rides at or above"
    );
    assert!(marks.hold > position(20.0), "a hit's height, held");
    // And again, stepping by hand: a hit every 15 ticks, caught 9 ticks (0.3 s) after the last.
    let mut flow = Flow::default();
    for tick in 0..=114 {
        flow.step(TICK, u64::from(tick % 15 == 0));
    }
    assert!(flow.marks().column > flow.marks().flow + 0.1);
}

#[test]
fn a_single_message_jumps_the_column_at_once_and_barely_moves_the_bar() {
    let mut flow = Flow::default();
    flow.step(TICK, 1);
    let marks = flow.marks();
    assert!(
        (marks.column - position(30.0)).abs() < 0.03,
        "one message in a frame stands near 30/s: {}",
        marks.column
    );
    assert!(
        marks.flow < 0.2,
        "the average hasn't had time: {}",
        marks.flow
    );
    assert_eq!(marks.hold, marks.column, "the peak line goes up with it");
    // Two in a frame go higher.
    let mut two = Flow::default();
    two.step(TICK, 2);
    assert!(two.marks().column > marks.column);
}

#[test]
fn a_hit_is_the_same_height_whatever_the_tick_interval() {
    let heights: Vec<f32> = [1.0 / 60.0, 1.0 / 30.0, 0.1, 0.25]
        .into_iter()
        .map(|dt| {
            let mut flow = Flow::default();
            flow.step(dt, 1);
            flow.marks().column
        })
        .collect();
    // One message is a hit at a frame's rate, a frame being no shorter than 1/60 s nor longer
    // than 1/30 s: heights fall within that one factor of two (0.1 of the scale).
    let (lo, hi) = heights
        .iter()
        .fold((1.0_f32, 0.0_f32), |(lo, hi), h| (lo.min(*h), hi.max(*h)));
    assert!(hi - lo < 0.11, "{heights:?}");
    assert!(lo > 0.4, "{heights:?}");
}

#[test]
fn the_column_falls_back_over_a_second_or_so_never_below_the_bar() {
    let mut flow = Flow::default();
    flow.step(TICK, 1);
    let jump = flow.marks().column;
    rest(&mut flow, 0.5);
    let after = flow.marks().column;
    // 0.5 s at a whole scale in 1.3 s: 0.38 down.
    assert!(
        (jump - after - 0.5 / 1.3).abs() < 0.05,
        "fell from {jump} to {after}"
    );
    assert!(after >= flow.marks().flow, "never under the bar");
    rest(&mut flow, 1.0);
    assert_eq!(flow.marks().column, 0.0, "gone after the whole fall");
}

#[test]
fn the_peak_line_holds_for_one_and_a_half_seconds_then_falls_away() {
    let mut flow = Flow::default();
    flow.step(TICK, 3);
    let peak = flow.marks().hold;
    assert!(peak > 0.5);
    rest(&mut flow, 1.4);
    assert_eq!(flow.marks().hold, peak, "still held at 1.4 s");
    assert!(flow.marks().column < peak, "while the column has fallen");
    rest(&mut flow, 0.2);
    assert!(flow.marks().hold < peak, "released after 1.5 s");
    let released = flow.marks().hold;
    rest(&mut flow, 0.2);
    assert!(
        flow.marks().hold < released,
        "and falling, at a whole scale in 0.4 s"
    );
    rest(&mut flow, 0.5);
    assert_eq!(flow.marks().hold, 0.0);
}

#[test]
fn a_new_peak_restarts_the_hold() {
    let mut flow = Flow::default();
    flow.step(TICK, 1);
    rest(&mut flow, 1.0);
    flow.step(TICK, 3);
    let peak = flow.marks().hold;
    rest(&mut flow, 1.4);
    assert_eq!(flow.marks().hold, peak, "1.4 s after the new peak");
}

#[test]
fn the_bar_averages_over_about_a_second() {
    let mut flow = Flow::default();
    run(&mut flow, 10.0, 6.0);
    let steady = flow.marks().flow;
    assert!((steady - position(10.0)).abs() < 0.03);
    // One time constant after the stream stops the average has fallen to 1/e of its rate.
    rest(&mut flow, 0.8);
    let rate = rate_of(flow.marks().flow);
    assert!((rate - 10.0 / std::f32::consts::E).abs() < 0.8, "{rate}");
}

fn rate_of(position: f32) -> f32 {
    crate::control::meter::rate_at(position)
}

#[test]
fn the_ballistics_follow_seconds_not_ticks() {
    let (mut fast, mut slow) = (Flow::default(), Flow::default());
    fast.step(TICK, 1);
    slow.step(TICK, 1);
    for _ in 0..30 {
        fast.step(TICK, 0);
    }
    for _ in 0..4 {
        slow.step(0.25, 0);
    }
    let (f, s) = (fast.marks(), slow.marks());
    assert!((f.column - s.column).abs() < 0.04, "{f:?} {s:?}");
    assert!((f.flow - s.flow).abs() < 0.08, "{f:?} {s:?}");
}

#[test]
fn every_mark_stays_on_the_scale_whatever_arrives() {
    let mut flow = Flow::default();
    for messages in [0, 1, 7, 10_000, 0, u64::MAX / 4] {
        for dt in [0.0, 1e-6, TICK, 0.25, 30.0] {
            flow.step(dt, messages);
            let marks = flow.marks();
            for value in [marks.flow, marks.column, marks.hold] {
                assert!(
                    (0.0..=1.0).contains(&value),
                    "{value} after {messages} in {dt}"
                );
            }
            assert!(marks.hold >= marks.column);
        }
    }
}

#[test]
fn a_flow_is_still_only_when_nothing_is_drawn_and_it_gets_there_by_itself() {
    let mut flow = Flow::default();
    assert!(flow.still());
    flow.step(TICK, 1);
    assert!(!flow.still());
    run(&mut flow, 20.0, 2.0);
    assert!(!flow.still());
    // It falls to still on its own, in a bounded time: the bar's average is under the scale's
    // floor within seconds, the column and the line sooner.
    let mut seconds = 0.0;
    while !flow.still() {
        flow.step(0.25, 0);
        seconds += 0.25;
        assert!(seconds < 15.0, "never settles: {:?}", flow.marks());
    }
    assert_eq!(flow.marks(), Marks::default());
}

/// A strip's meter as the engine's snapshot reports it.
fn strip(id: TrackId, events: u64, parameters: u64, last_send: Option<Instant>) -> StripMeter {
    StripMeter {
        strip: id,
        events,
        parameters,
        // What a strip that has sent lately has sent lately; the tests of history say otherwise.
        recent: if last_send.is_some() {
            events + parameters
        } else {
            0
        },
        recent_events: 0,
        last_send,
        dropped: 0,
        last_dropped: None,
        bands: Vec::new(),
        other: None,
        marks: Vec::new(),
    }
}

fn meters(strips: Vec<StripMeter>) -> Meters {
    Meters {
        kind: MeterKind::PeakFlow,
        strips,
    }
}

fn ms(base: Instant, millis: u64) -> Instant {
    base + Duration::from_millis(millis)
}

#[test]
fn the_count_differences_between_ticks_are_the_messages_of_each() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 0, 0, None)]), base);
    assert!(!flows.animating(), "nothing sent");
    // Four events and one parameter step arrive in one tick.
    flows.update(
        &meters(vec![strip(A, 4, 1, Some(ms(base, 30)))]),
        ms(base, 33),
    );
    let marks = flows.marks(A);
    assert!(
        (marks.column - position(5.0 / TICK)).abs() < 0.03,
        "five messages in one frame: {}",
        marks.column
    );
    assert!(flows.animating());
    // The same totals again are no new messages: the column only falls.
    flows.update(
        &meters(vec![strip(A, 4, 1, Some(ms(base, 30)))]),
        ms(base, 66),
    );
    assert!(flows.marks(A).column < marks.column);
    // Others stay at rest.
    assert_eq!(flows.marks(B), Marks::default());
}

#[test]
fn each_strip_reads_only_its_own_count() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(
        &meters(vec![strip(A, 0, 0, None), strip(B, 0, 0, None)]),
        base,
    );
    flows.update(
        &meters(vec![
            strip(A, 3, 0, Some(ms(base, 20))),
            strip(B, 0, 0, None),
        ]),
        ms(base, 33),
    );
    assert!(flows.marks(A).column > 0.0);
    assert_eq!(flows.marks(B).column, 0.0);
}

#[test]
fn a_strip_met_with_old_history_shows_none_of_it_but_a_fresh_one_shows_its_first_messages() {
    let base = Instant::now() + Duration::from_secs(100);
    let mut flows = Flows::default();
    flows.update(&meters(vec![]), base);
    flows.update(
        &meters(vec![
            // A thousand sends, the last a minute ago: history.
            StripMeter {
                recent: 0,
                ..strip(A, 1000, 0, Some(base - Duration::from_secs(60)))
            },
            // Two sends, just now: it has begun.
            strip(B, 2, 0, Some(ms(base, 20))),
        ]),
        ms(base, 33),
    );
    assert_eq!(flows.marks(A), Marks::default());
    assert!(flows.marks(B).column > 0.0);
}

#[test]
fn the_first_read_has_no_interval_so_what_it_finds_waits_for_the_next() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 2, 0, Some(base))]), base);
    assert_eq!(
        flows.marks(A),
        Marks::default(),
        "no interval to read it over"
    );
    flows.update(&meters(vec![strip(A, 2, 0, Some(base))]), ms(base, 33));
    assert!(flows.marks(A).column > 0.0, "counted on the next read");
}

#[test]
fn a_new_project_forgets_what_was_sent_before_it() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 0, 0, None)]), base);
    flows.update(&meters(vec![strip(A, 5, 0, Some(base))]), ms(base, 33));
    assert!(flows.animating());
    flows.reset(&meters(vec![strip(A, 5, 0, Some(base))]));
    assert!(!flows.animating(), "marks cleared");
    flows.update(&meters(vec![strip(A, 5, 0, Some(base))]), ms(base, 100));
    flows.update(&meters(vec![strip(A, 5, 0, Some(base))]), ms(base, 133));
    assert_eq!(flows.marks(A), Marks::default(), "the five are history");
    flows.update(
        &meters(vec![strip(A, 6, 0, Some(ms(base, 140)))]),
        ms(base, 166),
    );
    assert!(flows.marks(A).column > 0.0, "the sixth is new");
}

#[test]
fn a_count_that_goes_backwards_is_no_burst() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 900, 0, None)]), base);
    // The engine was restarted: counts begin again.
    flows.update(&meters(vec![strip(A, 3, 0, None)]), ms(base, 33));
    assert_eq!(flows.marks(A), Marks::default());
}

#[test]
fn nothing_animates_while_every_meter_is_still() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 0, 0, None)]), base);
    for step in 1..20 {
        flows.update(&meters(vec![strip(A, 0, 0, None)]), ms(base, 250 * step));
    }
    assert!(!flows.animating());
    flows.update(
        &meters(vec![strip(A, 1, 0, Some(ms(base, 5000)))]),
        ms(base, 5033),
    );
    assert!(flows.animating());
    // With no more sends it settles, so the tick can slow down again.
    let mut at = 5033;
    while flows.animating() {
        at += 250;
        flows.update(
            &meters(vec![strip(A, 1, 0, Some(ms(base, 5000)))]),
            ms(base, at),
        );
        assert!(at < 5033 + 20_000, "never settles");
    }
}

#[test]
fn every_simulated_pattern_ends_and_reads_as_what_it_names() {
    // Stream and hit rates a capture asks for, from a slow hit to a fast one, must all finish.
    for rate in [0.5, 1.0, 2.0, 5.0, 8.0, 30.0, 100.0] {
        let hits = Flow::simulated(Pattern::Hits(rate)).marks();
        assert!(hits.hold >= hits.column, "{rate}");
        let stream = Flow::simulated(Pattern::Stream(rate)).marks();
        if rate >= 8.0 {
            assert!(
                (stream.flow - position(rate)).abs() < 0.05,
                "{rate}: {stream:?}"
            );
        }
    }
}

#[test]
fn a_strip_met_with_a_big_count_and_a_modest_recent_rate_reads_as_that_rate_not_a_burst() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![]), base);
    // A group made around two streaming tracks: it sums their lifetimes (100 000 sends) while
    // the engine says 50 went in the last second.
    let group = StripMeter {
        recent: 50,
        ..strip(A, 100_000, 0, Some(ms(base, 30)))
    };
    flows.update(&meters(vec![group]), ms(base, 33));
    let marks = flows.marks(A);
    assert!(
        (marks.column - position(60.0)).abs() < 0.06,
        "about the stream's own level, not full scale: {}",
        marks.column
    );
}

#[test]
fn members_moving_into_a_strip_are_no_burst_but_a_real_rush_is() {
    let base = Instant::now();
    let mut flows = Flows::default();
    flows.update(&meters(vec![strip(A, 0, 0, None)]), base);
    flows.update(&meters(vec![strip(A, 10, 0, Some(base))]), ms(base, 33));
    // A track with 50 000 sends behind it joins the group; 12 were sent in the last second.
    let joined = StripMeter {
        recent: 12,
        ..strip(A, 50_010, 0, Some(ms(base, 60)))
    };
    let before = flows.marks(A).column;
    flows.update(&meters(vec![joined]), ms(base, 66));
    assert!(
        flows.marks(A).column <= before.max(position(60.0)) + 0.02,
        "the join adds nothing: {}",
        flows.marks(A).column
    );
    // Forty hits inside one tick, all within the last second, stand at their height.
    flows.update(
        &meters(vec![StripMeter {
            recent: 52,
            ..strip(A, 50_050, 0, Some(ms(base, 90)))
        }]),
        ms(base, 99),
    );
    assert!(flows.marks(A).column > position(200.0), "a rush is a rush");
}
