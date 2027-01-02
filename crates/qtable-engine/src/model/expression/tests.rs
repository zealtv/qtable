use super::grammar::{Item, Reading, float_in, nth};
use super::*;
use std::collections::BTreeSet;

fn argument(text: &str) -> Expression {
    Expression::parse(text, Place::Argument).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn address(text: &str) -> Expression {
    Expression::parse(text, Place::Address).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn refused(text: &str, place: Place) -> String {
    match Expression::parse(text, place) {
        Ok(expression) => panic!("{text} parsed as {expression:?}"),
        Err(error) => error.0,
    }
}

/// A run of draws as a voice would make them: one per beat.
fn draws(count: u64) -> impl Iterator<Item = Draw> {
    (0..count).map(|beat| Draw {
        seed: 7,
        session: 11,
        voice: 3,
        beat: BeatTime(beat * 480),
        tie: 0,
        count: 0,
        time: Default::default(),
        row: Default::default(),
    })
}

/// What a shuffle of `count` values sends at a lane's hits 0, 1, 2…, one per beat.
fn shuffled(expression: &Expression, hits: u64) -> Vec<OscArgument> {
    draws(hits)
        .enumerate()
        .map(|(k, draw)| {
            let draw = Draw {
                count: k as u64,
                ..draw
            };
            expression.evaluate(&draw).unwrap()
        })
        .collect()
}

#[test]
fn each_function_types_its_values_as_the_syntax_says() {
    for (text, place, gives) in [
        ("pick(0..48)", Place::Address, Gives::Text),
        ("pick(1..4)", Place::Address, Gives::Text),
        ("pick(0..7, all, g1)", Place::Address, Gives::Text),
        ("pick(strings, brass)", Place::Address, Gives::Text),
        ("rand(1, 8)", Place::Address, Gives::Text),
        ("pick(0..48)", Place::Argument, Gives::Int),
        ("pick(-4..4)", Place::Argument, Gives::Int),
        ("pick(0.25, 1, 2)", Place::Argument, Gives::Float),
        ("pick(intro, verse, chorus)", Place::Argument, Gives::String),
        ("pick(\"two words\", verse)", Place::Argument, Gives::String),
        ("rand(1, 8)", Place::Argument, Gives::Int),
        ("rand(0.2, 0.8)", Place::Argument, Gives::Float),
        ("rand(0, 1.0)", Place::Argument, Gives::Float),
        ("truepick(0..48)", Place::Address, Gives::Text),
        ("truepick(a, b)", Place::Argument, Gives::String),
        ("truerand(0.2, 0.8)", Place::Argument, Gives::Float),
        (" pick( 1 , 2 ) ", Place::Argument, Gives::Int),
    ] {
        let expression = Expression::parse(text, place).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(expression.gives(), gives, "{text}");
        assert_eq!(expression.text(), text, "kept as typed");
        assert_eq!(
            expression.is_fresh(),
            text.trim().starts_with("true"),
            "{text}"
        );
    }
}

#[test]
fn the_syntax_errors_read_as_written() {
    use Place::*;
    for (text, place, error) in [
        (
            "pik(1, 2)",
            Argument,
            "no function 'pik': pick, shuffle, step, rand, chance, min, max, clamp, scale, round, floor, ceil, int, float, abs, sin, cos, tan, sqrt, pow, exp, log, pi, mix, sign, not, ms, sec, beats, truepick, trueshuffle, truerand, truechance",
        ),
        ("pick()", Argument, "pick takes a set: pick(0..48)"),
        ("pick(1, , 2)", Argument, "pick takes a set: pick(0..48)"),
        (
            "rand(1)",
            Argument,
            "rand takes two numbers: rand(0.2, 0.8)",
        ),
        (
            "rand(1, 2, 3)",
            Argument,
            "rand takes two numbers: rand(0.2, 0.8)",
        ),
        (
            "rand(a, 2)",
            Argument,
            "rand takes two numbers: rand(0.2, 0.8)",
        ),
        (
            "rand(0..2, 4)",
            Argument,
            "rand takes two numbers: rand(0.2, 0.8)",
        ),
        ("rand(0.5, 0.5)", Argument, "rand(0.5, 0.5) holds no values"),
        ("pick(1, 1)", Argument, "pick(1, 1): 1 is there twice"),
        ("pick(3..0, 2)", Argument, "pick(3..0, 2): 2 is there twice"),
        (
            "pick(0..3, 5..2)",
            Argument,
            "pick(0..3, 5..2): 2 is there twice",
        ),
        (
            "pick(0..4, 3..8)",
            Argument,
            "pick(0..4, 3..8): 3 is there twice",
        ),
        ("pick(a, b, a)", Argument, "pick(a, b, a): a is there twice"),
        ("pick(2, 2.0)", Argument, "pick(2, 2.0): 2.0 is there twice"),
        (
            "pick(0..3, 2.0)",
            Argument,
            "pick(0..3, 2.0): 2.0 is there twice",
        ),
        (
            "pick(0.5, 0.50)",
            Argument,
            "pick(0.5, 0.50): 0.50 is there twice",
        ),
        (
            "shuffle(0..1024)",
            Argument,
            "shuffle takes up to 1024 values; use pick",
        ),
        ("pick(0.5, 1)", Address, "an address can't take 0.5"),
        ("pick(-1, 1)", Address, "an address can't take -1"),
        ("pick(-4..4)", Address, "an address can't take -4"),
        ("rand(-1, 4)", Address, "an address can't take -1"),
        ("pick(0..-1)", Address, "an address can't take -1"),
        ("pick(4..-4)", Address, "an address can't take -4"),
        ("pick(-1..-4)", Address, "an address can't take -1"),
        ("rand(4, -1)", Address, "an address can't take -1"),
        ("rand(0, 1.5)", Address, "an address can't take 1.5"),
        (
            "pick(a#b, c)",
            Address,
            "an address can't take a#b: path part cannot contain '#'",
        ),
        (
            "pick(1, a)",
            Argument,
            "pick from one type of value in an argument",
        ),
        (
            "pick(0.5, a)",
            Argument,
            "pick from one type of value in an argument",
        ),
        ("box", Argument, "a plain value needs no braces: box"),
        (
            "0..48",
            Argument,
            "braces in a message hold an expression: {pick(0..48)}",
        ),
        (
            "a, b",
            Argument,
            "braces in a message hold an expression: {pick(a, b)}",
        ),
        (
            "(0, 1)",
            Argument,
            "braces in a message hold an expression: {pick(0..48)}",
        ),
        (
            "pick(0..48",
            Argument,
            "the bracket after pick is never closed",
        ),
        ("pick(a b)", Argument, "quote a name with a space: \"a b\""),
        (
            "pick(1) 2",
            Argument,
            "nothing may follow pick(…) inside its braces: 2",
        ),
        (
            "pick(1.5..3)",
            Argument,
            "1.5..3: a range takes whole numbers, as in 0..48",
        ),
        (
            "pick(3000000000)",
            Argument,
            "3000000000 is too large for an Int",
        ),
    ] {
        assert_eq!(refused(text, place), error, "{text}");
    }
}

#[test]
fn shuffle_takes_up_to_1024_values() {
    for text in [
        "shuffle(0..1023)",
        "trueshuffle(1..1024)",
        "shuffle(a, b, 0..1021)",
    ] {
        assert_eq!(address(text).count(), Some(1024), "{text}");
        assert!(address(text).is_shuffle());
    }
    assert!(argument("trueshuffle(a, b)").is_fresh());
    assert!(!argument("pick(a, b)").is_shuffle());
    for (text, error) in [
        (
            "shuffle(0..1024)",
            "shuffle takes up to 1024 values; use pick",
        ),
        (
            "trueshuffle(-1..1023)",
            "trueshuffle takes up to 1024 values; use pick",
        ),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
    // An address mixes names and numbers, so its values are counted together.
    assert_eq!(
        refused("shuffle(a, 0..1023)", Place::Address),
        "shuffle takes up to 1024 values; use pick"
    );
}

#[test]
fn a_shuffle_sends_each_value_once_a_round_and_never_one_twice_in_a_row() {
    for (text, rounds) in [
        ("shuffle(0..2)", 400),
        ("shuffle(0..7)", 100),
        ("shuffle(intro, verse, chorus, bridge)", 100),
        ("shuffle(0..48)", 20),
        ("shuffle(0..1023)", 3),
        ("trueshuffle(0..7)", 100),
    ] {
        let expression = argument(text);
        let n = expression.count().unwrap() as usize;
        let sent = shuffled(&expression, (n * rounds) as u64);
        for round in sent.chunks(n) {
            let values: BTreeSet<String> = round.iter().map(|v| format!("{v:?}")).collect();
            assert_eq!(
                values.len(),
                n,
                "{text}: each value once a round: {round:?}"
            );
        }
        // Across a reshuffle too: no value twice in a row.
        let repeat = sent.windows(2).position(|pair| pair[0] == pair[1]);
        assert_eq!(repeat, None, "{text}");
        // Each round takes a new order: of 8 values or more, never the round before's (one
        // chance in 40320 for a pair); of fewer, rarely.
        let rounds: Vec<_> = sent.chunks(n).collect();
        let same = rounds.windows(2).filter(|pair| pair[0] == pair[1]).count();
        if n >= 8 {
            assert_eq!(same, 0, "{text}");
        } else if n >= 4 {
            assert!(
                same * 4 <= rounds.len(),
                "{text}: {same} of {}",
                rounds.len()
            );
        }
    }
}

#[test]
fn a_shuffle_of_one_or_two_values_alternates_or_repeats() {
    let one = shuffled(&argument("shuffle(5)"), 4);
    assert_eq!(one, vec![OscArgument::Int(5); 4]);
    let two = shuffled(&argument("shuffle(a, b)"), 400);
    assert!(two.windows(2).all(|pair| pair[0] != pair[1]), "{two:?}");
}

#[test]
fn a_shuffle_reads_its_count_and_not_the_beat_or_tie() {
    let expression = argument("shuffle(0..999)");
    let base = Draw {
        count: 17,
        ..draws(1).next().unwrap()
    };
    let at = |draw: Draw| expression.evaluate(&draw).unwrap();
    assert_eq!(at(base), at(base), "pure");
    assert_eq!(
        at(Draw {
            beat: BeatTime(99_999),
            tie: 3,
            ..base
        }),
        at(base)
    );
    for moved in [
        Draw { count: 18, ..base },
        Draw { voice: 4, ..base },
        Draw { seed: 8, ..base },
    ] {
        assert_ne!(at(moved), at(base), "{moved:?}");
    }
    assert_ne!(
        argument("shuffle(1..1000)").evaluate(&base).unwrap(),
        at(base),
        "another set is another bag"
    );
    // The session seed moves only trueshuffle.
    let other_session = Draw {
        session: 12,
        ..base
    };
    assert_eq!(at(other_session), at(base));
    let fresh = argument("trueshuffle(0..999)");
    assert_ne!(
        fresh.evaluate(&other_session).unwrap(),
        fresh.evaluate(&base).unwrap()
    );
}

#[test]
fn a_draw_is_pure_and_each_key_part_moves_it() {
    let base = draws(1).next().unwrap();
    assert_eq!(base.raw(0, false), base.raw(0, false));
    let moved = [
        Draw { seed: 8, ..base },
        Draw { voice: 4, ..base },
        Draw {
            beat: BeatTime(1),
            ..base
        },
        Draw { tie: 1, ..base },
    ];
    for draw in moved {
        assert_ne!(draw.raw(0, false), base.raw(0, false), "{draw:?}");
    }
    assert_ne!(base.raw(1, false), base.raw(0, false), "another expression");
    // The session seed moves only the true functions.
    let other_session = Draw {
        session: 12,
        ..base
    };
    assert_eq!(other_session.raw(0, false), base.raw(0, false));
    assert_ne!(other_session.raw(0, true), base.raw(0, true));
    assert_ne!(base.raw(0, true), base.raw(0, false));
}

#[test]
fn an_expression_key_is_fixed_across_platforms_and_runs() {
    // Goldens, so a stored set draws the same on every build.
    assert_eq!(argument("pick(0..48)").key(), PICK_0_48);
    assert_eq!(argument("rand(0.2, 0.8)").key(), RAND_02_08);
}

const PICK_0_48: u64 = 0x1b42_9097_0e2c_945b;
const RAND_02_08: u64 = 0x3766_cfbe_8a68_610f;

/// Decided 2026-12-16: the spelling defines the draw, not the lane or where the
/// expression sits in its message. Spaces outside quotes don't count.
#[test]
fn an_expression_keys_on_its_spelling() {
    for (one, other) in [
        ("pick(0..48)", "pick( 0..48 )"),
        ("pick(a, b)", "pick(a,b)"),
        ("rand(0, 10)", "rand( 0 , 10 )"),
    ] {
        assert_eq!(
            argument(one).key(),
            argument(other).key(),
            "{one} / {other}"
        );
    }
    for (one, other) in [
        ("pick(0..48)", "pick(0..47, 48)"),
        ("pick(1, 2, 3)", "pick(1..3)"),
        ("pick(a, b)", "pick(b, a)"),
        ("pick(0..48)", "shuffle(0..48)"),
        ("pick(0..48)", "truepick(0..48)"),
        ("pick(\"a b\")", "pick(\"ab\")"),
    ] {
        assert_ne!(
            argument(one).key(),
            argument(other).key(),
            "{one} / {other}"
        );
    }
    // A path expression keys as an argument's does: one draw, wherever it sits.
    assert_eq!(address("pick(0..48)").key(), argument("pick(0..48)").key());
}

#[test]
fn picks_stay_in_their_set_and_reach_every_value() {
    let set = argument("pick(0..7)");
    let mut seen = [false; 8];
    for draw in draws(400) {
        let OscArgument::Int(value) = set.evaluate(&draw).unwrap() else {
            panic!("an Int set sends Ints");
        };
        seen[usize::try_from(value).unwrap()] = true;
    }
    assert!(seen.iter().all(|s| *s), "{seen:?}");

    let names = argument("pick(intro, \"two words\", chorus)");
    let mut sent = BTreeSet::new();
    for draw in draws(200) {
        let OscArgument::String(name) = names.evaluate(&draw).unwrap() else {
            panic!("a name set sends Strings");
        };
        sent.insert(name);
    }
    assert_eq!(
        sent,
        ["chorus", "intro", "two words"]
            .map(String::from)
            .into_iter()
            .collect()
    );

    let floats = argument("pick(0.25, 1, 2..3)");
    let mut sent = Vec::new();
    for draw in draws(200) {
        let OscArgument::Float(value) = floats.evaluate(&draw).unwrap() else {
            panic!("a Float set sends Floats");
        };
        sent.push(value.to_bits());
    }
    sent.sort_unstable();
    sent.dedup();
    assert_eq!(
        sent,
        [0.25f32, 1.0, 2.0, 3.0].map(f32::to_bits).to_vec(),
        "whole numbers in a Float set go as Floats"
    );
}

#[test]
fn rand_stays_in_its_bounds() {
    let whole = argument("rand(-2, 2)");
    let mut seen = BTreeSet::new();
    for draw in draws(300) {
        let OscArgument::Int(value) = whole.evaluate(&draw).unwrap() else {
            panic!("whole bounds send an Int");
        };
        assert!((-2..=2).contains(&value), "{value}");
        seen.insert(value);
    }
    assert_eq!(seen.len(), 5, "both ends included: {seen:?}");

    let float = argument("rand(0.2, 0.8)");
    for draw in draws(300) {
        let OscArgument::Float(value) = float.evaluate(&draw).unwrap() else {
            panic!("a Float bound sends a Float");
        };
        assert!((0.2..0.8).contains(&value), "{value}");
    }
    // The top of the unit interval still lands below the upper bound.
    assert!(float_in(u64::MAX, 0.2, 0.8) < 0.8);
    assert_eq!(float_in(0, 0.2, 0.8), 0.2);
}

/// Decided 2026-12-16: a range lists its values from the first number typed to the second,
/// both included, so `48..0` holds the values of `0..48`; no range holds nothing.
#[test]
fn a_range_typed_high_to_low_holds_the_same_values() {
    let down = argument("pick(48..0)");
    assert_eq!(down.count(), Some(49));
    assert_eq!(down.gives(), Gives::Int);
    assert_eq!(argument("pick(5..5)").count(), Some(1));
    assert_eq!(address("pick(3..0, all)").count(), Some(5));
    let mut seen = BTreeSet::new();
    for draw in draws(2000) {
        let OscArgument::Int(value) = down.evaluate(&draw).unwrap() else {
            panic!("a whole set sends Ints");
        };
        assert!((0..=48).contains(&value), "{value}");
        seen.insert(value);
    }
    assert_eq!(seen.len(), 49, "every value is reachable");

    // Below zero, an argument takes the values and an address refuses the negative end.
    let signed = argument("pick(0..-1)");
    let mut sent = BTreeSet::new();
    for draw in draws(100) {
        let OscArgument::Int(value) = signed.evaluate(&draw).unwrap() else {
            panic!("a whole set sends Ints");
        };
        sent.insert(value);
    }
    assert_eq!(sent, BTreeSet::from([-1, 0]));

    // The listing order is the typed order: `nth` walks from the first typed value.
    let items = [Item::Whole(3, 0), Item::Name("all".into())];
    let draw = Draw::default();
    let at = Reading::drawing(&draw);
    let listed: Vec<String> = (0..5)
        .map(|index| match nth(&items, index, &at) {
            Some(Value::Int(value)) => value.to_string(),
            Some(Value::Name(name)) => name.to_owned(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(listed, ["3", "2", "1", "0", "all"]);
    let up = [Item::Whole(-1, 1)];
    assert!(matches!(nth(&up, 0, &at), Some(Value::Int(-1))));
    assert!(matches!(nth(&up, 2, &at), Some(Value::Int(1))));
}

/// Another spelling draws apart (decided 2026-12-16: `pick(0..48)` and `pick(48..0)` give
/// different results).
#[test]
fn a_backwards_range_draws_apart_from_its_forwards_spelling() {
    for (one, other) in [
        ("pick(0..48)", "pick(48..0)"),
        ("rand(1, 5)", "rand(5, 1)"),
        ("rand(0.2, 0.8)", "rand(0.8, 0.2)"),
    ] {
        assert_ne!(
            argument(one).key(),
            argument(other).key(),
            "{one} / {other}"
        );
    }
    let (forwards, backwards) = (argument("pick(0..48)"), argument("pick(48..0)"));
    assert!(
        draws(40)
            .any(|draw| forwards.evaluate(&draw).unwrap() != backwards.evaluate(&draw).unwrap()),
        "the two spellings never differ in 40 draws"
    );
}

#[test]
fn rand_takes_its_bounds_in_either_order() {
    let whole = argument("rand(5, 1)");
    let mut seen = BTreeSet::new();
    for draw in draws(300) {
        let OscArgument::Int(value) = whole.evaluate(&draw).unwrap() else {
            panic!("whole bounds send an Int");
        };
        assert!((1..=5).contains(&value), "{value}");
        seen.insert(value);
    }
    assert_eq!(seen.len(), 5, "both ends included: {seen:?}");
    assert_eq!(
        whole.summary(),
        Summary::Whole { low: 1, high: 5 },
        "summaries read low to high"
    );

    let float = argument("rand(0.8, 0.2)");
    for draw in draws(300) {
        let OscArgument::Float(value) = float.evaluate(&draw).unwrap() else {
            panic!("a Float bound sends a Float");
        };
        assert!((0.2..0.8).contains(&value), "{value}");
    }
    assert_eq!(
        float.summary(),
        Summary::Float {
            low: 0.2,
            high: 0.8
        }
    );
    assert_eq!(
        argument("rand(2, 0.5)").summary(),
        Summary::Float {
            low: 0.5,
            high: 2.0
        }
    );
    assert_eq!(
        address("rand(5, 1)").summary(),
        Summary::Whole { low: 1, high: 5 }
    );
}

#[test]
fn an_address_expression_writes_numbers_and_names_as_text() {
    let set = address("pick(0..1, all)");
    let mut seen = BTreeSet::new();
    for draw in draws(200) {
        let mut text = String::from("/");
        set.write_to(&mut text, &draw, &crate::model::no_references);
        seen.insert(text);
    }
    assert_eq!(
        seen,
        ["/0", "/1", "/all"].map(String::from).into_iter().collect()
    );
    let rand = address("rand(3, 3)");
    let mut text = String::new();
    rand.write_to(
        &mut text,
        &draws(1).next().unwrap(),
        &crate::model::no_references,
    );
    assert_eq!(text, "3");
}

#[test]
fn a_huge_range_draws_without_a_list() {
    let set = argument("pick(-2147483648..2147483647)");
    assert_eq!(set.count(), Some(1 << 32));
    for draw in draws(50) {
        assert!(matches!(set.evaluate(&draw).unwrap(), OscArgument::Int(_)));
    }
}

#[test]
fn an_expression_stores_as_its_text() {
    let expression = argument("pick(intro, \"two words\")");
    let text = ron::to_string(&expression).unwrap();
    assert_eq!(text, r#""pick(intro, \"two words\")""#);
    let back: Expression = ron::from_str(&text).unwrap();
    assert_eq!(back, expression);
    let error = ron::from_str::<Expression>(r#""pik(1)""#).unwrap_err();
    assert!(error.to_string().contains("no function 'pik'"), "{error}");
}

#[test]
fn session_seeds_differ_between_starts() {
    assert_ne!(session_seed(), session_seed());
}

#[test]
fn a_summary_says_what_each_function_draws_from() {
    assert_eq!(
        argument("pick(0..48)").summary(),
        Summary::Pick { count: 49 }
    );
    assert_eq!(
        address("trueshuffle(0..48)").summary(),
        Summary::Shuffle { count: 49 }
    );
    assert_eq!(
        address("truepick(0..7, all, g1)").summary(),
        Summary::Pick { count: 10 }
    );
    assert_eq!(
        argument("rand(0, 127)").summary(),
        Summary::Whole { low: 0, high: 127 }
    );
    assert_eq!(
        argument("truerand(0.2, 0.8)").summary(),
        Summary::Float {
            low: 0.2,
            high: 0.8
        }
    );
    assert_eq!(
        argument("rand(0, 0.5)").summary(),
        Summary::Float {
            low: 0.0,
            high: 0.5
        }
    );
}

fn stepped(expression: &Expression, n: u64) -> Vec<OscArgument> {
    (0..n)
        .map(|count| {
            expression
                .evaluate(&Draw {
                    count,
                    ..Draw::default()
                })
                .unwrap()
        })
        .collect()
}

#[test]
fn a_step_sends_its_set_in_the_order_typed_and_wraps() {
    let ints = |values: &[i32]| {
        values
            .iter()
            .map(|v| OscArgument::Int(*v))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        stepped(&argument("step(0..2)"), 7),
        ints(&[0, 1, 2, 0, 1, 2, 0])
    );
    assert_eq!(
        stepped(&argument("step(3..1, 7)"), 5),
        ints(&[3, 2, 1, 7, 3])
    );
    // Repeats are a step's own: ping-pong and stride are spelled out.
    assert_eq!(
        stepped(&argument("step(0..3, 2..1)"), 8),
        ints(&[0, 1, 2, 3, 2, 1, 0, 1])
    );
    assert_eq!(
        stepped(&argument("step(0, 4, 8, 12)"), 5),
        ints(&[0, 4, 8, 12, 0])
    );
    assert_eq!(
        stepped(&argument("step(0.5, 1)"), 3),
        [0.5, 1.0, 0.5].map(OscArgument::Float)
    );
    assert_eq!(
        stepped(&argument("step(a, b, a)"), 4),
        ["a", "b", "a", "a"].map(|s| OscArgument::String(s.into()))
    );
    let expression = address("step(48..46, all)");
    let parts: Vec<String> = (0..5)
        .map(|count| {
            let mut text = String::new();
            expression.write_to(
                &mut text,
                &Draw {
                    count,
                    ..Draw::default()
                },
                &crate::model::no_references,
            );
            text
        })
        .collect();
    assert_eq!(parts, ["48", "47", "46", "all", "48"]);
}

#[test]
fn a_step_reads_only_its_lane_s_count() {
    let expression = argument("step(0..9)");
    for (draw, count) in draws(20).zip(0..) {
        let moved = Draw {
            count,
            voice: draw.voice + count,
            tie: count % 3,
            ..draw
        };
        assert_eq!(
            expression.evaluate(&moved).unwrap(),
            OscArgument::Int((count % 10) as i32)
        );
    }
    assert!(expression.counts_hits() && !expression.is_shuffle());
    assert!(argument("shuffle(0..9)").counts_hits());
    assert!(!argument("pick(0..9)").counts_hits());
    assert!(!expression.is_fresh());
}

#[test]
fn a_step_parses_as_pick_does_but_may_repeat_and_has_no_limit() {
    for (text, place, gives) in [
        ("step(0..48)", Place::Address, Gives::Text),
        ("step(0..7, all, g1)", Place::Address, Gives::Text),
        ("step(a, b)", Place::Argument, Gives::String),
        ("step(0.25, 1)", Place::Argument, Gives::Float),
        ("step(-4..4)", Place::Argument, Gives::Int),
        ("step(1, 1)", Place::Argument, Gives::Int),
        ("step(0..3, 2..1)", Place::Argument, Gives::Int),
    ] {
        let expression = Expression::parse(text, place).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(expression.gives(), gives, "{text}");
    }
    assert_eq!(argument("step(0..100000)").count(), Some(100_001));
    assert_eq!(argument("step(0..3, 2..1)").count(), Some(6));
    assert_ne!(argument("step(0..48)").key(), argument("pick(0..48)").key());
    for (text, place, error) in [
        (
            "truestep(0..3)",
            Place::Argument,
            "step draws nothing, so it has no true form",
        ),
        ("step()", Place::Argument, "step takes a set: step(0..48)"),
        ("step(-1..3)", Place::Address, "an address can't take -1"),
        (
            "step(a, 1)",
            Place::Argument,
            "step from one type of value in an argument",
        ),
    ] {
        assert_eq!(refused(text, place), error, "{text}");
    }
    assert_eq!(
        argument("step(0..48)").summary(),
        Summary::Step { count: 49 }
    );
}

/// `text` and `error` with the scope word `target` spelled as `scope`: release 4.5.0's word reads
/// as the current one does (decided 2026-12-21). A key that holds the word stays as it is.
fn in_scope(text: &str, scope: &str) -> String {
    if text == "target" {
        return scope.to_owned();
    }
    text.replace("target.", &format!("{scope}."))
        .replace("target needs", &format!("{scope} needs"))
        .replace("'target'", &format!("'{scope}'"))
        .replace("target(", &format!("{scope}("))
        .replace(" target ", &format!(" {scope} "))
}

#[test]
fn a_reference_parses_by_key_and_reads_back_as_typed() {
    for (typed, parameter, field) in [
        ("target.opacity", "opacity", None),
        ("target.pos.y", "pos", Some("y")),
        ("target.pos.f2", "pos", Some("f2")),
        (" target.gain-2 ", "gain-2", None),
        ("target.cut_off.q-2", "cut_off", Some("q-2")),
    ]
    .into_iter()
    .flat_map(|(text, parameter, field)| {
        ["surface", "target"].map(|scope| (in_scope(text, scope), parameter, field))
    }) {
        let text = typed.as_str();
        let expression = argument(text);
        assert_eq!(expression.text(), text, "kept as typed");
        assert_eq!(
            expression.reference(),
            Some(&Reference::new(
                EntryKey(parameter.into()),
                field.map(|f| FieldKey(f.into()))
            )),
            "{text}"
        );
        assert_eq!(expression.gives(), Gives::Surface, "{text}");
        assert_eq!(expression.field_type(), None, "its track decides: {text}");
        assert_eq!(expression.summary(), Summary::Reference, "{text}");
        assert!(!expression.counts_hits() && !expression.is_fresh());
        assert_eq!(
            expression.evaluate(&Draw::default()),
            None,
            "reads, draws nothing"
        );
        assert_eq!(
            expression.reference().unwrap().text(),
            text.trim(),
            "spelled back with the word it was typed with"
        );
    }
    assert_eq!(argument("pick(0..3)").reference(), None);
}

#[test]
fn a_malformed_reference_is_refused_with_what_is_wrong() {
    use Place::*;
    for (text, place, error) in [
        (
            "target.opacity; a",
            Argument,
            "a reference draws nothing, so it takes no name",
        ),
        (
            "target.opacity(1)",
            Argument,
            "a reference takes no brackets: {target.opacity}",
        ),
        (
            "target.opacity, 1",
            Argument,
            "braces in a message hold an expression: {pick(target.opacity, 1)}",
        ),
        (
            "target.opacity 2",
            Argument,
            "nothing may follow target.opacity inside its braces",
        ),
        (
            "target.",
            Argument,
            "a reference names a parameter by its key: {target.opacity}, or one of its arguments: {target.pos.y}",
        ),
        (
            "target.a.b.c",
            Argument,
            "a reference names a parameter by its key: {target.opacity}, or one of its arguments: {target.pos.y}",
        ),
        (
            "target..y",
            Argument,
            "a reference names a parameter by its key: {target.opacity}, or one of its arguments: {target.pos.y}",
        ),
        ("target.Opacity", Argument, "a key is lowercase: opacity"),
        (
            "target.device_on",
            Argument,
            "Device On can't be read in a message",
        ),
        (
            "target.target_path",
            Argument,
            "'target_path' isn't a key a parameter can have",
        ),
        (
            "target.op*city",
            Argument,
            "text can't take part in arithmetic: city",
        ),
        (
            "target",
            Argument,
            "target needs a parameter's key: {target.opacity}",
        ),
        (
            "target(1)",
            Argument,
            "target(…) takes a Surface's name in quotes: target(\"1\").opacity",
        ),
    ] {
        // Each refusal spells the scope as it was typed.
        for scope in ["surface", "target"] {
            let text = in_scope(text, scope);
            assert_eq!(refused(&text, place), in_scope(error, scope), "{text}");
        }
    }
    // Quoted, the spelling is a name like any other.
    assert_eq!(
        argument("pick(\"target.opacity\", b)").gives(),
        Gives::String
    );
}

#[test]
fn a_hits_chance_draws_by_lane_and_stack_rank_and_ignores_the_session() {
    let lane = HitRef::Message(MessageKey("m1".into()));
    let other = HitRef::Message(MessageKey("m2".into()));
    let event = HitRef::Event(EventRef {
        device: DeviceId(1),
        key: EntryKey("m1".into()),
    });
    let half = Chance::new(50).unwrap();
    let pattern = |lane: &HitRef, tie: u64, session: u64| -> Vec<bool> {
        (0..256)
            .map(|beat| {
                Draw {
                    seed: 7,
                    session,
                    voice: 3,
                    beat: BeatTime(beat * 240),
                    tie,
                    count: 0,
                    time: Default::default(),
                    row: Default::default(),
                }
                .fires(half, lane)
            })
            .collect()
    };
    let base = pattern(&lane, 0, 1);
    let fired = base.iter().filter(|&&f| f).count();
    assert!((96..160).contains(&fired), "{fired} of 256");
    // The session's seed stays out: a set opened again fires the same hits.
    assert_eq!(pattern(&lane, 0, 99), base);
    // Another lane, a device's event of the same key, and the next hit of a stack draw apart.
    assert_ne!(pattern(&other, 0, 1), base);
    assert_ne!(pattern(&event, 0, 1), base);
    assert_ne!(pattern(&lane, 1, 1), base);
    // 100 and 0 draw nothing.
    let draw = Draw::default();
    assert!(draw.fires(Chance::ALWAYS, &lane));
    assert!(!draw.fires(Chance::NEVER, &lane));
}

#[test]
fn a_read_spelled_wrongly_is_refused_with_the_spelling_that_works() {
    use Place::*;
    // The refusals that need no track (decided 2026-12-21): the scope's case, spaces inside a
    // read, brackets after a key, Device On.
    for (text, error) in [
        ("Surface.opacity", "the scope is lowercase: surface.opacity"),
        ("Target.opacity", "the scope is lowercase: target.opacity"),
        ("SURFACE.pos.y", "the scope is lowercase: surface.pos.y"),
        (
            " Surface.opacity ",
            "the scope is lowercase: surface.opacity",
        ),
        (
            "surface. opacity",
            "a read has no spaces in it: surface.opacity",
        ),
        (
            "surface.pos .y",
            "a read has no spaces in it: surface.pos.y",
        ),
        (
            "surface.pos. y",
            "a read has no spaces in it: surface.pos.y",
        ),
        (
            "target . opacity",
            "a read has no spaces in it: target.opacity",
        ),
        (
            "surface .opacity",
            "a read has no spaces in it: surface.opacity",
        ),
        (
            "surface.pos[1]",
            "name an argument by its key: surface.pos.y",
        ),
        ("target.pos[1]", "name an argument by its key: target.pos.y"),
        ("surface.device_on", "Device On can't be read in a message"),
    ] {
        assert_eq!(refused(text, Argument), error, "{text}");
    }
    // What parsed before parses still, and so does a refusal of what follows a whole read.
    for text in [
        "surface.opacity",
        " surface.opacity ",
        "surface.pos.y",
        "target.gain-2",
    ] {
        argument(text);
    }
    assert_eq!(
        refused("surface.opacity 2", Argument),
        "nothing may follow surface.opacity inside its braces"
    );
    // A name in a set, or a function's case, is not a read and keeps its own wording.
    assert_eq!(
        refused("Pick(0..3)", Argument),
        "no function 'Pick': pick, shuffle, step, rand, chance, min, max, clamp, scale, round, floor, ceil, int, float, abs, sin, cos, tan, sqrt, pow, exp, log, pi, mix, sign, not, ms, sec, beats, truepick, trueshuffle, truerand, truechance"
    );
    assert_eq!(argument("pick(Surface.opacity, b)").gives(), Gives::String);
}

/// An older set's `hit.n` in a set was a name, and opens quoted so it stays one now that `hit.n`
/// reads the count.
#[test]
fn an_older_sets_hit_n_item_opens_quoted() {
    assert_eq!(
        quote_older("pick(hit.n, a)").as_deref(),
        Some("pick(\"hit.n\", a)")
    );
}

/// An older set's bare `clip.phase` or `set.tempo` item was a name, and stays one.
#[test]
fn an_older_sets_time_read_item_opens_quoted() {
    for read in ["clip.phase", "clip.beat", "set.beat", "set.tempo"] {
        assert_eq!(
            quote_older(&format!("pick({read}, a)")).as_deref(),
            Some(format!("pick(\"{read}\", a)").as_str()),
            "{read}"
        );
    }
}

/// What an expression takes from its send is found wherever it sits: in arithmetic, a set, a bound,
/// a percentage, a function's argument, and one inside another.
#[test]
fn what_an_expression_reads_is_found_however_deep_it_sits() {
    let holders = [
        "{} + 1",
        "2 * ({} - 1)",
        "pick(0.5, {} * 1)",
        "rand(0, {})",
        "rand({}, 9)",
        "chance({})",
        "min(1, {})",
        "round({})",
        "scale(1, 0, {}, 0, 1)",
        "ms({})",
    ];
    // A leaf, and whether it reads the clip, counts its lane's hits or draws from the session.
    let leaves = [
        ("clip.phase", [true, false, false]),
        ("set.beat", [false, false, false]),
        ("hit.n", [false, true, false]),
        ("shuffle(1..3)", [false, true, false]),
        ("step(1..3)", [false, true, false]),
        ("truepick(1..3)", [false, false, true]),
        ("pick(1..3)", [false, false, false]),
    ];
    let fill = |holder: &str, inner: &str| holder.replace("{}", inner);
    for (leaf, expected) in leaves {
        let mut texts = vec![leaf.to_owned()];
        for outer in holders {
            texts.push(fill(outer, leaf));
            texts.extend(holders.map(|inner| fill(outer, &fill(inner, leaf))));
        }
        for text in texts {
            let read = argument(&text);
            assert_eq!(
                [read.reads_clip(), read.counts_hits(), read.is_fresh()],
                expected,
                "{text}"
            );
        }
    }
    // The tempo is no read of its own, but it keeps an expression from being worked out as typed.
    for holder in ["{} + 1", "min(1e6, {})", "round({})", "2 * ({} - 1)"] {
        let text = fill(holder, "ms(1)");
        let at = |tempo| {
            argument(&text).evaluate(&Draw::default().at(SendTime {
                tempo,
                ..SendTime::default()
            }))
        };
        assert_ne!(at(120.0), at(60.0), "{text}");
    }
}
