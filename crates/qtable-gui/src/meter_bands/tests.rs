use super::*;
use crate::control::meter_score::Form;
use crate::meter_flow::Pattern;
use qtable_engine::meter::{LastArgs, MAX_ADDRESSES, MeterKind, StripMeter};
use qtable_engine::sent::{OscColor, OscType};
use std::time::Duration;

const A: TrackId = TrackId(1);
const B: TrackId = TrackId(2);
const TICK: u64 = 33;

fn ms(base: Instant, millis: u64) -> Instant {
    base + Duration::from_millis(millis)
}

fn band(address: &str, kind: MessageKind, count: u64, last_send: Instant) -> Band {
    Band {
        address: address.into(),
        kind,
        count,
        // Sent just now, all of it, unless a test says it is history (rate 0).
        rate: count as f32,
        last_send,
        last_value: None,
        last_args: Default::default(),
        source: qtable_engine::source::Source::Output(qtable_engine::model::TrackId(0)),
    }
}

fn strip(id: TrackId, bands: Vec<Band>, other: Option<Band>) -> StripMeter {
    StripMeter {
        strip: id,
        events: bands.iter().map(|b| b.count).sum(),
        parameters: 0,
        recent: 0,
        recent_events: 0,
        last_send: bands.iter().map(|b| b.last_send).max(),
        dropped: 0,
        last_dropped: None,
        bands,
        other,
        marks: Vec::new(),
    }
}

fn meters(strips: Vec<StripMeter>) -> Meters {
    Meters {
        kind: MeterKind::AddressBands,
        strips,
    }
}

/// Read with no project behind it: every kind is told by the message's types.
fn update(bands: &mut Bands, meters: &Meters, now: Instant) {
    bands.update(&Project::default(), 0, meters, now);
}

/// One band's reading, by its place in the strip.
fn nth(bands: &Bands, strip: TrackId, index: usize) -> BandMark {
    bands.marks(strip)[index]
}

#[test]
fn a_strip_lists_what_nothing_tells_apart_in_the_engine_s_order_and_other_last() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let listed = vec![
        band("/a/cue", MessageKind::Event, 1, base),
        band("/b/level", MessageKind::Parameter, 1, base),
        band("/c/hit", MessageKind::Event, 1, base),
    ];
    let other = band("", MessageKind::Parameter, 4, base);
    update(
        &mut bands,
        &meters(vec![strip(A, listed, Some(other))]),
        base,
    );
    let kinds: Vec<_> = bands.marks(A).iter().map(|mark| mark.kind).collect();
    assert_eq!(
        kinds,
        [
            BandKind::Event,
            BandKind::Parameter,
            BandKind::Event,
            BandKind::Other
        ]
    );
    assert!(
        bands.marks(B).is_empty(),
        "a strip that sent nothing has none"
    );
}

#[test]
fn a_band_follows_its_address_when_another_sorts_in_front_of_it() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let mut stream = 100;
    let mut read = |bands: &mut Bands, at: u64, with_front: bool| {
        stream += 4;
        // Under the rate of a flood, which would stand in front.
        let mut listed = vec![Band {
            rate: 30.0,
            ..band("/m/stream", MessageKind::Event, stream, ms(base, at))
        }];
        if with_front {
            listed.insert(0, band("/a/new", MessageKind::Parameter, 1, ms(base, at)));
        }
        update(bands, &meters(vec![strip(A, listed, None)]), ms(base, at));
    };
    read(&mut bands, 0, false);
    for step in 1..60 {
        read(&mut bands, step * TICK, false);
    }
    let before = nth(&bands, A, 0);
    assert_eq!(before.kind, BandKind::Event);
    assert!(before.flow > 0.3, "a stream stands: {before:?}");
    // A new address sorting in front shifts the stream to second place, its marks as they were.
    read(&mut bands, 60 * TICK, true);
    assert_eq!(nth(&bands, A, 0).kind, BandKind::Parameter);
    let after = nth(&bands, A, 1);
    assert_eq!(after.kind, BandKind::Event);
    assert!(
        (after.flow - before.flow).abs() < 0.05,
        "{before:?} then {after:?}"
    );
}

#[test]
fn at_most_sixteen_bands_and_other_are_drawn() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let listed: Vec<_> = (0..MAX_ADDRESSES)
        .map(|n| band(&format!("/addr/{n:02}"), MessageKind::Event, 1, base))
        .collect();
    let other = band("", MessageKind::Event, 40, base);
    update(
        &mut bands,
        &meters(vec![strip(A, listed, Some(other))]),
        base,
    );
    let marks = bands.marks(A);
    assert_eq!(marks.len(), MAX_ADDRESSES + 1);
    assert_eq!(marks.last().map(|m| m.kind), Some(BandKind::Other));
    assert!(
        marks[..MAX_ADDRESSES]
            .iter()
            .all(|m| m.kind != BandKind::Other)
    );
}

#[test]
fn other_stands_for_the_folded_addresses_and_keeps_its_own_ballistics() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let mut count = 0;
    for step in 0..90 {
        let at = ms(base, step * TICK);
        count += 2;
        let other = band("", MessageKind::Event, count, at);
        update(
            &mut bands,
            &meters(vec![strip(A, Vec::new(), Some(other))]),
            at,
        );
    }
    let marks = bands.marks(A);
    assert_eq!(marks.len(), 1, "other alone is drawn");
    assert_eq!(
        marks[0].kind,
        BandKind::Other,
        "whatever its latest message was"
    );
    assert!(
        marks[0].flow > 0.3,
        "sixty messages a second: {:?}",
        marks[0]
    );
}

#[test]
fn an_event_band_and_a_parameter_band_take_the_look_of_what_their_address_sends() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let listed = |kind| vec![band("/x", kind, 1, base)];
    update(
        &mut bands,
        &meters(vec![strip(A, listed(MessageKind::Event), None)]),
        base,
    );
    assert_eq!(nth(&bands, A, 0).kind, BandKind::Event);
    // The same address sends a parameter value next: the band takes the other look.
    update(
        &mut bands,
        &meters(vec![strip(A, listed(MessageKind::Parameter), None)]),
        ms(base, TICK),
    );
    assert_eq!(nth(&bands, A, 0).kind, BandKind::Parameter);
}

#[test]
fn one_hit_rises_tall_and_falls_back_and_a_stream_holds_level() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let (mut hits, mut stream) = (0, 0);
    update(&mut bands, &meters(vec![strip(A, Vec::new(), None)]), base);
    for step in 0..100u64 {
        let at = ms(base, step * TICK);
        if step == 3 {
            hits += 1;
        }
        stream += 3;
        let listed = vec![
            band("/a/hit", MessageKind::Event, hits, at),
            band("/b/stream", MessageKind::Parameter, stream, at),
        ];
        let listed = if hits == 0 {
            listed[1..].to_vec()
        } else {
            listed
        };
        update(&mut bands, &meters(vec![strip(A, listed, None)]), at);
        if step == 4 {
            let marks = bands.marks(A);
            assert!(
                marks[1].column > 0.5,
                "a hit stands at once: {:?}",
                marks[1]
            );
        }
    }
    let marks = bands.marks(A);
    assert_eq!(marks[1].column, 0.0, "the hit has fallen away by 3.3 s");
    assert!(marks[0].flow > 0.6 && (marks[0].column - marks[0].flow).abs() < 0.05);
}

#[test]
fn a_foot_is_lit_at_a_send_and_faint_four_seconds_later() {
    assert_eq!(foot_level(0.0), 1.0);
    assert!((foot_level(2.0) - 0.5).abs() < 1e-6);
    assert_eq!(foot_level(FOOT_LIT), 0.0);
    assert_eq!(foot_level(30.0), 0.0, "and it stays faint");
    assert_eq!(
        foot_level(-1.0),
        1.0,
        "a clock that ran back isn't brighter"
    );
    assert_eq!(foot_level(f32::NAN), 0.0);
    // Through the state: a send at t = 1 s reads lit then, half at 3 s, faint from 5 s.
    let base = Instant::now();
    let mut bands = Bands::default();
    let sent = ms(base, 1000);
    let reading = |bands: &mut Bands, at: u64| {
        let listed = vec![band("/rare", MessageKind::Event, 1, sent)];
        update(bands, &meters(vec![strip(A, listed, None)]), ms(base, at));
        nth(bands, A, 0).foot
    };
    assert_eq!(reading(&mut bands, 1000), 1.0);
    assert!((reading(&mut bands, 3000) - 0.5).abs() < 0.01);
    assert_eq!(reading(&mut bands, 5000), 0.0);
    assert_eq!(
        reading(&mut bands, 60_000),
        0.0,
        "a rare address is still listed"
    );
    assert_eq!(bands.marks(A).len(), 1);
}

#[test]
fn nothing_animates_once_every_foot_is_faint_and_every_band_has_fallen() {
    let base = Instant::now();
    let mut bands = Bands::default();
    assert!(!bands.animating(), "an empty set is still");
    let listed = |count| vec![band("/rare", MessageKind::Event, count, base)];
    update(&mut bands, &meters(vec![strip(A, listed(1), None)]), base);
    update(
        &mut bands,
        &meters(vec![strip(A, listed(1), None)]),
        ms(base, TICK),
    );
    assert!(bands.animating(), "a foot is lit and a hit is standing");
    let mut at = TICK;
    while at < 3 * 1000 {
        at += TICK;
        update(
            &mut bands,
            &meters(vec![strip(A, listed(1), None)]),
            ms(base, at),
        );
    }
    assert!(bands.animating(), "the foot is still falling at 3 s");
    while at < 5 * 1000 {
        at += TICK;
        update(
            &mut bands,
            &meters(vec![strip(A, listed(1), None)]),
            ms(base, at),
        );
    }
    assert!(
        !bands.animating(),
        "faint feet and no marks: the tick may slow"
    );
    assert_eq!(nth(&bands, A, 0).column, 0.0);
}

#[test]
fn bands_step_in_seconds_so_a_slow_tick_draws_what_a_fast_one_would() {
    let base = Instant::now();
    let run = |tick: u64| {
        let mut bands = Bands::default();
        let mut at = 0;
        update(&mut bands, &meters(vec![strip(A, Vec::new(), None)]), base);
        while at < 4000 {
            at += tick;
            // Sixty messages a second, whatever the tick.
            let count = 60 * at / 1000;
            let listed = vec![band("/s", MessageKind::Parameter, count, ms(base, at))];
            update(
                &mut bands,
                &meters(vec![strip(A, listed, None)]),
                ms(base, at),
            );
        }
        nth(&bands, A, 0).flow
    };
    assert!(
        (run(33) - run(100)).abs() < 0.06,
        "{} and {}",
        run(33),
        run(100)
    );
}

#[test]
fn a_band_first_met_with_history_is_not_a_first_message_but_a_fresh_one_is() {
    let base = Instant::now();
    let now = ms(base, 10_000);
    let mut bands = Bands::default();
    update(
        &mut bands,
        &meters(vec![strip(A, Vec::new(), None)]),
        ms(base, 9967),
    );
    // 500 messages ten seconds ago: history. One a moment ago: a hit.
    let listed = vec![
        Band {
            rate: 0.0,
            ..band("/old", MessageKind::Event, 500, base)
        },
        band("/new", MessageKind::Event, 1, ms(base, 9990)),
    ];
    update(&mut bands, &meters(vec![strip(A, listed, None)]), now);
    assert_eq!(nth(&bands, A, 0).column, 0.0, "history draws nothing");
    assert!(nth(&bands, A, 1).column > 0.5, "a fresh hit stands");
}

#[test]
fn a_count_that_goes_backwards_is_no_burst() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let other = |count| {
        Some(Band {
            rate: 0.0,
            ..band("", MessageKind::Parameter, count, base)
        })
    };
    // Read ten seconds after its last send, so its 900 are history.
    update(
        &mut bands,
        &meters(vec![strip(A, Vec::new(), other(900))]),
        ms(base, 10_000),
    );
    // An address moved out of "other": its count fell. Nothing was sent.
    update(
        &mut bands,
        &meters(vec![strip(A, Vec::new(), other(400))]),
        ms(base, 10_100),
    );
    assert_eq!(nth(&bands, A, 0).column, 0.0);
}

#[test]
fn an_address_the_engine_stops_listing_is_forgotten_and_a_new_project_clears_all() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let listed = vec![band("/a", MessageKind::Event, 1, base)];
    update(
        &mut bands,
        &meters(vec![strip(A, listed.clone(), None)]),
        base,
    );
    update(
        &mut bands,
        &meters(vec![strip(B, listed, None)]),
        ms(base, TICK),
    );
    assert!(bands.marks(A).is_empty(), "A no longer lists any");
    assert_eq!(bands.marks(B).len(), 1);
    bands.reset();
    assert!(bands.marks(B).is_empty());
    assert!(!bands.animating());
}

#[test]
fn a_strip_with_marks_held_by_a_capture_runs_the_real_ballistics() {
    let mut bands = Bands::default();
    bands.hold(
        A,
        vec![
            Held {
                address: "/a/hit".into(),
                other: false,
                kind: MessageKind::Event,
                pattern: Some(Pattern::Hits(2.0)),
                age: 0.5,
                sent: None,
            },
            Held {
                address: "/b/level".into(),
                other: false,
                kind: MessageKind::Parameter,
                pattern: Some(Pattern::Stream(100.0)),
                age: 0.0,
                sent: None,
            },
            Held {
                address: "/c/rare".into(),
                other: false,
                kind: MessageKind::Event,
                pattern: None,
                age: 20.0,
                sent: None,
            },
        ],
    );
    let marks = bands.marks(A);
    assert!(marks[0].column > marks[0].flow, "a hit over its average");
    assert!(marks[1].flow > 0.7, "a stream");
    assert_eq!(
        (marks[2].column, marks[2].foot),
        (0.0, 0.0),
        "faint and still"
    );
}

#[test]
fn an_address_met_again_with_its_whole_history_reads_at_its_recent_rate() {
    let base = Instant::now();
    let mut bands = Bands::default();
    update(&mut bands, &meters(vec![strip(A, Vec::new(), None)]), base);
    // Ranked back into the sixteen with 9 000 sends behind it, 20 in the last second.
    let returning = Band {
        rate: 20.0,
        ..band("/stream", MessageKind::Parameter, 9_000, ms(base, 30))
    };
    update(
        &mut bands,
        &meters(vec![strip(A, vec![returning], None)]),
        ms(base, TICK),
    );
    let column = nth(&bands, A, 0).column;
    assert!(
        column < crate::control::meter::position(200.0),
        "not a full-scale spike: {column}"
    );
}

#[test]
fn an_address_folded_into_other_adds_no_burst_to_other() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let listed = |count| band("/a", MessageKind::Event, count, base);
    let other = |count, rate| {
        Some(Band {
            rate,
            ..band("", MessageKind::Parameter, count, base)
        })
    };
    update(
        &mut bands,
        &meters(vec![strip(A, vec![listed(5)], other(40, 0.0))]),
        base,
    );
    update(
        &mut bands,
        &meters(vec![strip(A, vec![listed(5)], other(40, 0.0))]),
        ms(base, 5_000),
    );
    // "/b" (3 000 sends, quiet now) drops out of the sixteen into "other".
    update(
        &mut bands,
        &meters(vec![strip(A, vec![listed(5)], other(3_040, 0.0))]),
        ms(base, 5_033),
    );
    assert_eq!(
        nth(&bands, A, 1).column,
        0.0,
        "history joined, nothing was sent"
    );
}

/// A band that last sent `args`.
fn sending(address: &str, kind: MessageKind, args: &[OscType], now: Instant) -> Band {
    Band {
        last_args: LastArgs::of(args),
        ..band(address, kind, 1, now)
    }
}

const TEAL: OscType = OscType::Color(OscColor {
    red: 0,
    green: 255,
    blue: 51,
    alpha: 255,
});

#[test]
fn bands_stand_in_score_s_order_and_by_address_within_a_kind() {
    use MessageKind::{Event, Parameter};
    let base = Instant::now();
    let number = OscType::Float(0.5);
    let listed = vec![
        sending("/a/on", Parameter, &[OscType::Bool(true)], base),
        sending("/b/hit", Event, std::slice::from_ref(&number), base),
        sending("/c/level", Parameter, std::slice::from_ref(&number), base),
        sending("/d/xyz", Parameter, &vec![number.clone(); 3], base),
        sending("/e/word", Event, &[OscType::String("go".into())], base),
        sending("/f/colour", Parameter, &[TEAL], base),
        sending("/g/level", Parameter, std::slice::from_ref(&number), base),
        Band {
            rate: 500.0,
            ..sending("/h/points", Parameter, &vec![number; 3], base)
        },
    ];
    let other = Some(band("", Parameter, 4, base));
    let meters = meters(vec![strip(A, listed, other)]);
    let mut bands = Bands::default();
    update(&mut bands, &meters, base);
    let names = |bands: &Bands| -> Vec<String> {
        let entries = bands.strips[&A].iter();
        entries.map(|entry| entry.address.to_string()).collect()
    };
    let order = [
        "/f/colour",
        "/h/points",
        "/d/xyz",
        "/c/level",
        "/g/level",
        "/b/hit",
        "/e/word",
        "/a/on",
        "",
    ];
    assert_eq!(names(&bands), order);
    // The popup names the band that is drawn there.
    let target = bands.target(A, 0);
    let colour = crate::meter_popup::Target::Address("/f/colour".into());
    assert_eq!(target, Some(colour));
    // Score reads the same addresses top to bottom in the same order ("other" stands over the
    // switches there).
    let mut scores = crate::meter_score::Scores::default();
    scores.update(&Project::default(), 0, &meters, base);
    let mut score: Vec<u8> = scores
        .score(A)
        .lanes
        .iter()
        .map(|l| l.form.order())
        .collect();
    score.sort();
    score.retain(|order| *order != Form::Other.order());
    let drawn = bands.strips[&A].iter().filter(|entry| !entry.other);
    assert_eq!(
        drawn.map(|entry| entry.order().1).collect::<Vec<_>>(),
        score
    );
}

#[test]
fn only_an_address_that_carries_a_colour_has_one_and_it_is_the_last_it_sent() {
    let base = Instant::now();
    let mut bands = Bands::default();
    let mut read = |args: &[OscType]| {
        let listed = vec![sending("/a", MessageKind::Parameter, args, base)];
        update(&mut bands, &meters(vec![strip(A, listed, None)]), base);
        nth(&bands, A, 0).sent
    };
    assert_eq!(read(&[TEAL]), Some([0.0, 1.0, 0.2]));
    let red = OscColor {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 0,
    };
    assert_eq!(read(&[OscType::Color(red)]), Some([1.0, 0.0, 0.0]));
    assert_eq!(read(&vec![OscType::Float(0.5); 3]), None, "never guessed");
    assert_eq!(read(&[OscType::String("#00FF33".into())]), None);
}
