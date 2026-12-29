use super::*;
use qtable_engine::meter::{LastArgs, MAX_ADDRESSES};
use qtable_engine::model::ColourModel;
use qtable_engine::sent::{MessageKind, OscType};
use qtable_engine::source::Source;
use std::time::Duration;

const A: TrackId = TrackId(1);
const UNIT: Range = Range {
    low: 0.0,
    high: 1.0,
};
const SLIDER: Kind = Kind::Number {
    at: 0,
    range: Some(UNIT),
};
const BARE: Kind = Kind::Number { at: 0, range: None };
const SWITCH: Kind = Kind::Switch { at: 0 };

fn band(address: &str, args: &[OscType], now: Instant) -> Band {
    Band {
        address: address.into(),
        kind: MessageKind::Parameter,
        count: 1,
        rate: 0.0,
        last_send: now,
        last_value: None,
        last_args: LastArgs::of(args),
        source: Source::Output(A),
    }
}

fn mark(at: Instant, row: usize, numbers: &[f32]) -> Mark {
    Mark {
        at,
        row,
        kind: MessageKind::Parameter,
        numbers: Numbers::from_values(numbers),
    }
}

fn meter(bands: Vec<Band>, other: Option<Band>, marks: Vec<Mark>) -> StripMeter {
    StripMeter {
        strip: A,
        events: 1,
        parameters: 1,
        recent: 0,
        recent_events: 0,
        last_send: None,
        dropped: 0,
        last_dropped: None,
        bands,
        other,
        marks,
    }
}

fn row(kind: Option<Kind>, flood: bool) -> Row {
    let now = Instant::now();
    let band = Band {
        rate: if flood { 500.0 } else { 0.0 },
        ..band("/a", &[], now)
    };
    Row::read(&band, kind.is_none(), None, 0, &|_| kind.unwrap(), now)
}

fn points_of(numbers: &[(f32, Tone)]) -> Option<Look> {
    let mut points = Points::default();
    points.at[..numbers.len()].copy_from_slice(numbers);
    points.count = numbers.len() as u8;
    Some(Look::Points(points))
}

/// One address of `kind`, read tick by tick from what it had sent by then.
struct Live {
    kind: Kind,
    sent: Vec<(f64, Vec<f32>)>,
    epoch: Instant,
    strip: Strip,
}

impl Live {
    fn new(kind: Kind, sent: &[(f64, &[f32])]) -> Self {
        Self {
            kind,
            sent: sent.iter().map(|(at, n)| (*at, n.to_vec())).collect(),
            epoch: Instant::now(),
            strip: Strip::default(),
        }
    }

    fn at(&self, t: f64) -> Instant {
        self.epoch + Duration::from_secs_f64(t)
    }

    fn tick(&mut self, t: f64) -> &Lane {
        let held = self.sent.iter().filter(|m| m.0 <= t);
        let last: Vec<OscType> = held
            .clone()
            .next_back()
            .map(|m| m.1.iter().map(|v| OscType::Float(*v)).collect())
            .unwrap_or_default();
        let marks = held.filter(|m| m.0 > t - WINDOW);
        let marks = marks.map(|(at, n)| mark(self.at(*at), 0, n)).collect();
        let meter = meter(vec![band("/a", &last, self.at(t))], None, marks);
        let clock = [self.epoch, self.at(t)];
        self.strip = read(&meter, &self.strip, 0, &|_| self.kind, clock);
        &self.strip.score.lanes[0]
    }

    fn numbers(&mut self, t: f64) -> Vec<f32> {
        let sends = self.tick(t).sends.iter();
        sends
            .filter_map(|send| match send.look {
                Look::Number { at, .. } => Some(at),
                _ => None,
            })
            .collect()
    }
}

// ---- scales ----

#[test]
fn a_declared_range_places_a_number_and_what_leaves_it_is_a_stray() {
    let midi = Some(Range {
        low: 0.0,
        high: 127.0,
    });
    let declared = |at| {
        Some(Look::Number {
            at,
            tone: Tone::Declared,
        })
    };
    assert_eq!(place(0.0, midi), declared(0.0));
    assert_eq!(place(63.5, midi), declared(0.5));
    assert_eq!(place(127.0, midi), declared(1.0));
    assert_eq!(
        place(127.001, midi),
        declared(1.0),
        "a rounding is no stray"
    );
    assert_eq!(place(40_000.0, midi), Some(Look::Stray { digits: 5 }));
    assert_eq!(place(-3.0, midi), Some(Look::Stray { digits: 1 }));
    assert_eq!(place(f32::NAN, midi), None);
    let endless = place(f32::INFINITY, midi);
    assert_eq!(endless, Some(Look::Stray { digits: u8::MAX }));
}

#[test]
fn an_undeclared_number_stands_on_one_fixed_scale() {
    for (value, at) in [
        (0.0, 0.0),
        (0.5, 0.125),
        (1.0, 0.25),
        (10.0, 0.4),
        (1000.0, 0.7),
        (100_000.0, 1.0),
        (1e12, 1.0),
        (-10.0, 0.4),
    ] {
        assert!((bent(value) - at).abs() < 1e-6, "{value}");
    }
    let tone = |value| match place(value, None) {
        Some(Look::Number { tone, .. }) => Some(tone),
        _ => None,
    };
    assert_eq!(tone(5.0), Some(Tone::Bare));
    assert_eq!(tone(-5.0), Some(Tone::Negative));
    assert_eq!(tone(f32::NAN), None);
    assert_eq!(tone(f32::INFINITY), None);
}

#[test]
fn a_stray_has_as_many_digits_as_its_number() {
    let counts = [0.5, 1.0, 9.9, 10.0, 999.0, 1000.0, -40_000.0].map(digits);
    assert_eq!(counts, [0, 1, 1, 2, 3, 4, 5]);
}

#[test]
fn a_colour_is_read_in_its_own_ranges_and_model() {
    let byte = Range {
        low: 0.0,
        high: 255.0,
    };
    let rgb = colour(&[255.0, 0.0, 51.0], ColourModel::Rgb, [byte; 3]);
    assert_eq!(rgb, Some([1.0, 0.0, 0.2]));
    let turn = Range {
        low: 0.0,
        high: 360.0,
    };
    let green = colour(&[120.0, 1.0, 1.0], ColourModel::Hsv, [turn, UNIT, UNIT]).unwrap();
    assert!(
        green[0] < 1e-6 && green[1] > 0.999 && green[2] < 1e-6,
        "{green:?}"
    );
}

// ---- what a message draws ----

#[test]
fn each_kind_takes_its_own_numbers_and_a_short_message_draws_nothing() {
    let look =
        |kind: Option<Kind>, values: &[f32]| look(&row(kind, false), &Numbers::from_values(values));
    let second = Kind::Number {
        at: 1,
        range: Some(UNIT),
    };
    let at = |look: Option<Look>| match look {
        Some(Look::Number { at, .. }) => Some(at),
        _ => None,
    };
    // The first number belongs to a path variable.
    assert_eq!(at(look(Some(second), &[9.0, 0.25])), Some(0.25));
    assert_eq!(look(Some(second), &[9.0]), None);
    assert_eq!(look(Some(SLIDER), &[]), None);
    assert_eq!(look(Some(SWITCH), &[0.0]), Some(Look::Switch(false)));
    assert_eq!(look(Some(SWITCH), &[3.0]), Some(Look::Switch(true)));
    let span = Kind::Span { at: 0, range: UNIT };
    assert_eq!(look(Some(span), &[0.2, 0.7]), Some(Look::Span([0.2, 0.7])));
    assert_eq!(look(Some(span), &[0.2]), None);
    let turn = Range {
        low: 0.0,
        high: 360.0,
    };
    let pad = Kind::Pad {
        at: 1,
        ranges: [turn, UNIT],
    };
    let xy = look(Some(pad), &[9.0, 90.0, 0.5]);
    assert_eq!(xy, Some(Look::Pad([0.25, 0.5])));
    assert_eq!(look(Some(Kind::Word), &[]), Some(Look::Said));
    let hit = Kind::Hit {
        ranges: [None, Some(UNIT), None, None],
    };
    assert_eq!(
        look(Some(hit), &[1.0, 7.0]),
        points_of(&[(0.25, Tone::Bare), (1.0, Tone::Declared)]),
        "among several there are no strays: a number past its range stands at the end"
    );
    assert_eq!(look(Some(hit), &[]), points_of(&[]));
    let other = look(None, &[-10.0, 5.0]);
    assert_eq!(other, points_of(&[(0.4, Tone::Negative)]), "\"other\"");
}

#[test]
fn a_flood_leaves_out_what_nothing_declares_only_where_something_is() {
    let id_and_place = Kind::Numbers {
        count: 3,
        ranges: [None, Some(UNIT), Some(UNIT), None],
    };
    let drawn = |kind, values: &[f32]| look(&row(Some(kind), true), &Numbers::from_values(values));
    assert_eq!(
        drawn(id_and_place, &[12.0, 0.25, 0.5]),
        points_of(&[(0.25, Tone::Declared), (0.5, Tone::Declared)])
    );
    assert_eq!(drawn(BARE, &[1.0]), points_of(&[(0.25, Tone::Bare)]));
    let pad = Kind::Pad {
        at: 1,
        ranges: [UNIT; 2],
    };
    assert_eq!(
        drawn(pad, &[12.0, 0.25, 0.5]),
        points_of(&[(0.25, Tone::Declared), (0.5, Tone::Declared)])
    );
}

/// An address that sends evenly at one rate after another, each for so many seconds: its form at the
/// end of each.
fn forms_at(rates: &[(f64, f64)]) -> Vec<Form> {
    let epoch = Instant::now();
    let (mut strip, mut sent, mut t) = (Strip::default(), Vec::<f64>::new(), 10.0);
    let mut forms = Vec::new();
    for (rate, long) in rates {
        let from = t;
        for tick in 1..=(long * 30.0) as i32 {
            t = from + f64::from(tick) / 30.0;
            let count = ((t - from) * rate) as usize;
            let before = sent.iter().filter(|at| **at <= from).count();
            sent.extend((sent.len() - before..count).map(|n| from + (n as f64 + 1.0) / rate));
            let at = |at: f64| epoch + Duration::from_secs_f64(at);
            let mut kept: Vec<f64> = sent.iter().copied().filter(|s| *s > t - WINDOW).collect();
            kept.dedup_by_key(|at| (*at * 64.0).floor() as i64);
            let marks = kept.iter().map(|s| mark(at(*s), 0, &[0.5])).collect();
            let mut band = band("/a", &[OscType::Float(0.5)], at(t));
            band.rate = sent.iter().filter(|s| **s > t - 1.0).count() as f32;
            let clock = [epoch, at(t)];
            strip = read(
                &meter(vec![band], None, marks),
                &strip,
                0,
                &|_| SLIDER,
                clock,
            );
        }
        forms.push(strip.score.lanes[0].form);
    }
    forms
}

#[test]
fn a_flood_is_told_by_its_rate_and_keeps_its_place_through_a_pause() {
    use Form::{Flood, Number};
    assert_eq!(
        forms_at(&[(60.0, 3.0)]),
        [Number],
        "a control sent every frame"
    );
    assert_eq!(
        forms_at(&[(240.0, 2.0), (0.1, 3.0), (240.0, 0.1), (240.0, 2.0)]),
        [Flood; 4],
        "once a flood, a rest and a fresh start don't move it"
    );
    assert_eq!(forms_at(&[(240.0, 2.0), (20.0, 4.0)]), [Flood, Number]);
}

#[test]
fn a_hit_has_a_scale_only_where_its_messages_carry_numbers() {
    let hit = Kind::Hit { ranges: [None; 4] };
    let dotted = |numbers: &[f32]| Live::new(hit, &[(1.0, numbers)]).tick(1.0).form;
    assert_eq!(dotted(&[0.5]), Form::Hit { dotted: true });
    assert_eq!(dotted(&[]), Form::Hit { dotted: false });
}

// ---- from tick to tick ----

#[test]
fn a_number_that_hovers_between_two_thicknesses_keeps_the_one_it_has() {
    // One lane alone is 16 high, so a step is a fifteenth.
    let sent: Vec<(f64, Vec<f32>)> = (0..30)
        .map(|n| (1.0 + f64::from(n) / 30.0, vec![0.5 + 0.01 * (n % 2) as f32]))
        .collect();
    let sent: Vec<(f64, &[f32])> = sent.iter().map(|(at, n)| (*at, &n[..])).collect();
    let drawn = Live::new(SLIDER, &sent).numbers(2.0);
    assert_eq!(drawn.len(), 30);
    assert!(drawn.iter().all(|at| *at == 0.5), "{drawn:?}");
    // One that clearly leaves its cell moves the ribbon, and the ends are always reached.
    let moves: [(f64, &[f32]); 5] = [
        (1.0, &[0.5]),
        (1.1, &[0.59]),
        (1.2, &[0.99]),
        (1.3, &[1.0]),
        (1.4, &[0.98]),
    ];
    let drawn = Live::new(SLIDER, &moves).numbers(1.5);
    assert_eq!(drawn, [0.5, 0.59, 0.99, 1.0, 1.0]);
}

#[test]
fn what_was_drawn_is_drawn_the_same_until_it_has_left() {
    let sent: Vec<(f64, Vec<f32>)> = (0..120)
        .map(|n| f64::from(n) / 30.0)
        .map(|at| (at, vec![(0.5 + 0.4 * (at * 2.0).sin()) as f32]))
        .collect();
    let sent: Vec<(f64, &[f32])> = sent.iter().map(|(at, n)| (*at, &n[..])).collect();
    let mut live = Live::new(SLIDER, &sent);
    let mut before: Vec<Send> = Vec::new();
    for tick in 0..150 {
        let now = f64::from(tick) / 30.0 + 0.004;
        let sends = live.tick(now).sends.clone();
        assert!(
            sends.windows(2).all(|p| p[0].at < p[1].at),
            "once each, in order"
        );
        for send in before.iter().filter(|send| now - send.at <= KEEP) {
            assert!(sends.contains(send), "{send:?} changed at {now}");
        }
        before = sends;
    }
}

#[test]
fn a_switch_keeps_its_state_once_the_message_that_set_it_has_left() {
    let on = Some(Look::Switch(true));
    let mut live = Live::new(SWITCH, &[(1.0, &[1.0])]);
    assert_eq!(
        live.tick(1.0).before,
        None,
        "it is in sight, and says so itself"
    );
    let state = |live: &mut Live, t| {
        let lane = live.tick(t);
        (lane.sends.len(), lane.before)
    };
    assert_eq!(state(&mut live, 3.2).0, 1, "still sliding off the edge");
    assert_eq!(state(&mut live, 3.4), (0, on));
    assert_eq!(state(&mut live, 60.0), (0, on));
    // Turned on out of sight, and off in it.
    live.sent.push((61.0, vec![0.0]));
    assert_eq!(state(&mut live, 61.0), (1, on));
    assert_eq!(state(&mut live, 70.0), (0, Some(Look::Switch(false))));
    // Its "on" leaves while its "off" is still in sight.
    let mut live = Live::new(SWITCH, &[(1.0, &[1.0]), (2.5, &[0.0])]);
    assert_eq!(state(&mut live, 2.6), (2, None));
    assert_eq!(state(&mut live, 3.4), (1, on));
}

#[test]
fn a_switch_or_a_pad_first_met_after_its_message_left_shows_what_that_said() {
    let before = |kind, numbers: &[f32]| Live::new(kind, &[(1.0, numbers)]).tick(30.0).before;
    assert_eq!(before(SWITCH, &[1.0]), Some(Look::Switch(true)));
    assert_eq!(before(SWITCH, &[0.0]), Some(Look::Switch(false)));
    let pad = Kind::Pad {
        at: 0,
        ranges: [UNIT; 2],
    };
    assert_eq!(before(pad, &[0.25, 0.5]), Some(Look::Pad([0.25, 0.5])));
    assert_eq!(
        before(SLIDER, &[0.5]),
        None,
        "a number shows what was sent, not what it holds"
    );
}

#[test]
fn the_word_is_the_newest_any_address_said() {
    let epoch = Instant::now();
    let at = |t: f64| epoch + Duration::from_secs_f64(t);
    let says = |address: &str, word: &str, t| band(address, &[OscType::String(word.into())], at(t));
    let bands = vec![
        says("/a", "old", 1.0),
        says("/b", "new", 5.0),
        band("/c", &[OscType::Float(1.0)], at(6.0)),
    ];
    let kind = |band: &Band| {
        if &*band.address == "/c" {
            SLIDER
        } else {
            Kind::Word
        }
    };
    let strip = read(
        &meter(bands, None, vec![]),
        &Strip::default(),
        0,
        &kind,
        [epoch, at(7.0)],
    );
    let word = strip.score.word.expect("a word");
    assert_eq!((word.text.as_str(), word.at), ("new", 5.0));
}

#[test]
fn an_address_that_changes_what_it_carries_starts_again() {
    let mut live = Live::new(SLIDER, &[(1.0, &[0.5]), (1.5, &[0.6])]);
    assert_eq!(live.numbers(1.1), [0.5]);
    live.kind = BARE;
    // The types are the same, and so the kind isn't asked for again until the project changes.
    assert_eq!(live.numbers(1.2), [0.5]);
    live.strip.rows[0].forget();
    let drawn = live.numbers(1.6);
    assert!(
        (drawn[0] - 0.125).abs() < 1e-6,
        "{drawn:?}: on the fixed scale"
    );
}

#[test]
fn a_kind_is_asked_for_only_when_what_it_rests_on_changes() {
    let epoch = Instant::now();
    let asked = std::cell::Cell::new(0);
    let kind = |_: &Band| {
        asked.set(asked.get() + 1);
        SLIDER
    };
    let mut strip = Strip::default();
    let mut tick = |args: &[OscType], revision| {
        let meter = meter(
            vec![band("/a", args, epoch)],
            None,
            vec![mark(epoch, 0, &[0.5])],
        );
        strip = read(&meter, &strip, revision, &kind, [epoch, epoch]);
        asked.get()
    };
    assert_eq!(tick(&[OscType::Float(0.1)], 1), 1);
    assert_eq!(tick(&[OscType::Float(0.9)], 1), 1, "another value");
    assert_eq!(tick(&[OscType::Int(1)], 1), 2, "another type");
    assert_eq!(tick(&[OscType::Int(1)], 2), 3, "an edited project");
}

// ---- the strip ----

#[test]
fn the_lanes_are_the_engine_s_addresses_and_then_other() {
    let epoch = Instant::now();
    let names: Vec<String> = (0..MAX_ADDRESSES).map(|n| format!("/a{n:02}")).collect();
    let bands = names.iter().map(|name| band(name, &[], epoch)).collect();
    let marks = vec![
        mark(epoch, 0, &[0.5]),
        mark(epoch, MAX_ADDRESSES, &[0.5]),
        mark(epoch, 99, &[0.5]),
    ];
    let meter = meter(bands, Some(band("", &[], epoch)), marks);
    let strip = read(&meter, &Strip::default(), 0, &|_| SLIDER, [epoch, epoch]);
    let lanes = &strip.score.lanes;
    assert_eq!(lanes.len(), MAX_ADDRESSES + 1);
    assert_eq!(lanes[0].sends.len(), 1);
    assert_eq!(lanes[MAX_ADDRESSES].form, Form::Other);
    let folded = &lanes[MAX_ADDRESSES].sends;
    assert_eq!(folded.len(), 2, "a row past the end falls on the last");
}

#[test]
fn it_animates_while_anything_is_in_sight_and_a_quiet_strip_keeps_its_places() {
    let project = Project::default();
    let mut scores = Scores::default();
    let epoch = Instant::now();
    let mut tick = |t: f64, marks: Vec<Mark>| {
        let bands = vec![band("/a", &[OscType::Float(0.5)], epoch)];
        let meters = Meters {
            strips: vec![meter(bands, None, marks)],
            ..Meters::default()
        };
        scores.update(&project, 0, &meters, epoch + Duration::from_secs_f64(t));
        (scores.animating(), scores.score(A).lanes.len())
    };
    assert_eq!(tick(0.0, vec![mark(epoch, 0, &[0.5])]), (true, 1));
    assert_eq!(tick(2.1, vec![]), (true, 1), "sliding off");
    assert_eq!(tick(2.5, vec![]), (false, 1), "still, with its place kept");
    scores.reset();
    assert_eq!(scores.score(A), Score::default());
    assert!(!scores.animating());
}

#[test]
fn the_mock_up_s_traffic_draws_every_strip_of_its_set() {
    use qtable_engine::engine::Engine;
    let engine = Engine::new(Project::default()).unwrap();
    let mut app = crate::app::App::new(engine, "120".into(), None);
    for scene in ["set", "light", "drums", "heavy", "sixteen", "all"] {
        capture::hold(&mut app, scene);
        let main = app.meter_scores.score(app.project().main.id);
        assert!(!main.lanes.is_empty(), "{scene}");
        for lane in main.lanes.iter() {
            assert!(lane.sends.windows(2).all(|p| p[0].at < p[1].at), "{scene}");
        }
    }
    let all = app.meter_scores.score(app.project().main.id);
    assert_eq!(all.lanes.len(), MAX_ADDRESSES + 1, "sixteen and the rest");
}
