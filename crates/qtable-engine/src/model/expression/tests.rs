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
            expression.evaluate(&draw)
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
            "no function 'pik': pick, shuffle, rand, truepick, trueshuffle, truerand",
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
        ("pick(0..-1)", Argument, "0..-1 holds no values"),
        ("rand(5, 1)", Argument, "rand(5, 1) holds no values"),
        ("rand(0.5, 0.5)", Argument, "rand(0.5, 0.5) holds no values"),
        ("pick(1, 1)", Argument, "pick(1, 1): 1 is there twice"),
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
        ("rand(0, 1.5)", Address, "an address can't take 1.5"),
        (
            "pick(\"a\", b)",
            Address,
            "an address can't take a quoted name: \"a\"",
        ),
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
        (
            "box",
            Argument,
            "braces in a message hold a function: {pick(0..48)}",
        ),
        (
            "0..48",
            Argument,
            "braces in a message hold a function: {pick(0..48)}",
        ),
        (
            "a, b",
            Argument,
            "braces in a message hold a function: {pick(a, b)}",
        ),
        (
            "(0, 1)",
            Argument,
            "braces in a message hold a function: {pick(0..48)}",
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
            "pick(true, false)",
            Argument,
            "a set can't send true as a Bool; quote it to send text: \"true\"",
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
    let at = |draw: Draw| expression.evaluate(&draw);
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
        argument("shuffle(1..1000)").evaluate(&base),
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
    assert_ne!(fresh.evaluate(&other_session), fresh.evaluate(&base));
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
        let OscArgument::Int(value) = set.evaluate(&draw) else {
            panic!("an Int set sends Ints");
        };
        seen[usize::try_from(value).unwrap()] = true;
    }
    assert!(seen.iter().all(|s| *s), "{seen:?}");

    let names = argument("pick(intro, \"two words\", chorus)");
    let mut sent = BTreeSet::new();
    for draw in draws(200) {
        let OscArgument::String(name) = names.evaluate(&draw) else {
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
        let OscArgument::Float(value) = floats.evaluate(&draw) else {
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
        let OscArgument::Int(value) = whole.evaluate(&draw) else {
            panic!("whole bounds send an Int");
        };
        assert!((-2..=2).contains(&value), "{value}");
        seen.insert(value);
    }
    assert_eq!(seen.len(), 5, "both ends included: {seen:?}");

    let float = argument("rand(0.2, 0.8)");
    for draw in draws(300) {
        let OscArgument::Float(value) = float.evaluate(&draw) else {
            panic!("a Float bound sends a Float");
        };
        assert!((0.2..0.8).contains(&value), "{value}");
    }
    // The top of the unit interval still lands below the upper bound.
    assert!(float_in(u64::MAX, 0.2, 0.8) < 0.8);
    assert_eq!(float_in(0, 0.2, 0.8), 0.2);
}

#[test]
fn an_address_expression_writes_numbers_and_names_as_text() {
    let set = address("pick(0..1, all)");
    let mut seen = BTreeSet::new();
    for draw in draws(200) {
        let mut text = String::from("/");
        set.write_to(&mut text, &draw);
        seen.insert(text);
    }
    assert_eq!(
        seen,
        ["/0", "/1", "/all"].map(String::from).into_iter().collect()
    );
    let rand = address("rand(3, 3)");
    let mut text = String::new();
    rand.write_to(&mut text, &draws(1).next().unwrap());
    assert_eq!(text, "3");
}

#[test]
fn a_huge_range_draws_without_a_list() {
    let set = argument("pick(-2147483648..2147483647)");
    assert_eq!(set.count(), Some(1 << 32));
    for draw in draws(50) {
        assert!(matches!(set.evaluate(&draw), OscArgument::Int(_)));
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
