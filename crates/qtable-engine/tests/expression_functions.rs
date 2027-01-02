//! The functions that work a number out of numbers (decided 2026-12-14, built 2026-12-22): `min`,
//! `max`, `clamp`, `scale`, `round`, `floor`, `ceil`, `int`, `float` and `abs`, each with its type
//! and the range it reaches, in an argument and in an address; and `rand` taking any two numbers
//! as its bounds.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::model::*;
use qtable_engine::scheduler::{PlannedAction, Planner, Refers};
use rosc::{OscPacket, OscType};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn argument(text: &str) -> Expression {
    Expression::parse(text, Place::Argument).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn address(text: &str) -> Expression {
    Expression::parse(text, Place::Address).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn refused(text: &str, place: Place) -> String {
    match Expression::parse(text, place) {
        Ok(expression) => panic!("{text} parsed: {expression:?}"),
        Err(error) => error.0,
    }
}

/// A run of draws that moves every part of the key.
fn draws(count: u64) -> impl Iterator<Item = Draw> {
    (0..count).map(|i| Draw {
        seed: 99,
        session: 5,
        voice: i % 3,
        beat: BeatTime(i * 480),
        tie: 0,
        count: i,
        time: Default::default(),
        row: Default::default(),
    })
}

fn sent(text: &str, count: u64) -> Vec<Option<OscArgument>> {
    let expression = argument(text);
    draws(count)
        .map(|draw| expression.evaluate(&draw))
        .collect()
}

/// The one value an expression sends at every draw.
fn one(text: &str) -> OscArgument {
    let values: BTreeSet<String> = sent(text, 8)
        .into_iter()
        .map(|value| format!("{value:?}"))
        .collect();
    assert_eq!(values.len(), 1, "{text}: {values:?}");
    argument(text).evaluate(&Draw::default()).unwrap()
}

fn ints(text: &str, count: u64) -> BTreeSet<i32> {
    sent(text, count)
        .into_iter()
        .map(|value| match value {
            Some(OscArgument::Int(value)) => value,
            other => panic!("{text}: {other:?} isn't an Int"),
        })
        .collect()
}

fn floats(text: &str, count: u64) -> Vec<f32> {
    sent(text, count)
        .into_iter()
        .map(|value| match value {
            Some(OscArgument::Float(value)) => value,
            other => panic!("{text}: {other:?} isn't a Float"),
        })
        .collect()
}

fn address_parts(text: &str, count: u64) -> BTreeSet<String> {
    let expression = address(text);
    draws(count)
        .map(|draw| {
            let mut part = String::new();
            expression.write_to(&mut part, &draw, &qtable_engine::model::no_references);
            part
        })
        .collect()
}

fn numbers(range: std::ops::RangeInclusive<i32>) -> BTreeSet<String> {
    range.map(|n| n.to_string()).collect()
}

fn reach(text: &str) -> Reach {
    let expression = argument(text);
    let reach = expression
        .reach()
        .unwrap_or_else(|| panic!("{text}: no reach"));
    assert_eq!(expression.summary(), Summary::Worked(reach), "{text}");
    reach
}

#[test]
fn min_and_max_take_two_numbers_or_more_and_give_an_int_if_all_are() {
    assert_eq!(one("min(3, 1, 2)"), OscArgument::Int(1));
    assert_eq!(one("max(3, 1, 2)"), OscArgument::Int(3));
    assert_eq!(one("min(1, 2.5)"), OscArgument::Float(1.0));
    assert_eq!(one("max(1, 0.5)"), OscArgument::Float(1.0));
    // A Bool counts as 1 or 0.
    assert_eq!(one("max(true, 0)"), OscArgument::Int(1));
    assert_eq!(ints("max(0, pick(-3..3))", 400), (0..=3).collect());
    assert_eq!(ints("min(pick(0..9), 4)", 400), (0..=4).collect());
    assert_eq!(reach("max(0, pick(-3..3))"), Reach::Int { low: 0, high: 3 });
    assert_eq!(
        reach("min(pick(0..9), 4, 6)"),
        Reach::Int { low: 0, high: 4 }
    );
    assert_eq!(
        reach("max(rand(0, 1.0), 0.5)"),
        Reach::Float {
            low: 0.5,
            high: 1.0
        }
    );
    // In an address.
    assert_eq!(address_parts("max(0, pick(-3..3))", 400), numbers(0..=3));
    assert_eq!(address_parts("min(pick(0..9), 4)", 400), numbers(0..=4));
    assert_eq!(
        refused("min(pick(0..9), -1)", Place::Address),
        "an address can't take -1, which min(pick(0..9), -1) can reach; write max(0, \
         min(pick(0..9), -1))"
    );
    for (text, error) in [
        ("min(1)", "min takes two numbers or more: min(0, x)"),
        ("max()", "max takes two numbers or more: max(0, x)"),
        ("max(1, , 2)", "max takes two numbers or more: max(0, x)"),
        ("min(a, 1)", "min takes numbers, and a is text"),
        ("max(0..3, 1)", "a range sits in a set: pick(0..3)"),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
}

#[test]
fn clamp_holds_a_number_between_bounds_typed_in_either_order() {
    assert_eq!(ints("clamp(pick(-5..5), 0, 3)", 400), (0..=3).collect());
    assert_eq!(ints("clamp(pick(-5..5), 3, 0)", 400), (0..=3).collect());
    assert_eq!(one("clamp(9, 0, 1.0)"), OscArgument::Float(1.0));
    let held = floats("clamp(rand(-1.0, 2.0), 0, 1)", 400);
    assert!(held.iter().all(|v| (0.0..=1.0).contains(v)), "{held:?}");
    assert!(held.contains(&0.0) && held.contains(&1.0), "{held:?}");
    assert_eq!(
        reach("clamp(pick(-5..5), 0, 3)"),
        Reach::Int { low: 0, high: 3 }
    );
    // Only where x stays inside does clamp narrow less.
    assert_eq!(
        reach("clamp(pick(1..2), 0, 3)"),
        Reach::Int { low: 1, high: 2 }
    );
    assert_eq!(
        reach("clamp(pick(0..9), pick(2, 4), 6)"),
        Reach::Int { low: 2, high: 6 }
    );
    // In an address.
    assert_eq!(
        address_parts("clamp(pick(0..20) - 10, 0, 7)", 2000),
        numbers(0..=7)
    );
    assert_eq!(
        refused("clamp(x, 0, 1)", Place::Argument),
        "clamp takes numbers, and x is text"
    );
    assert_eq!(
        refused("clamp(1, 2)", Place::Argument),
        "clamp takes three numbers: clamp(x, 0, 1)"
    );
}

#[test]
fn scale_moves_a_number_from_one_range_onto_another_as_a_float_without_clamping() {
    assert_eq!(one("scale(64, 0, 128, 0, 1)"), OscArgument::Float(0.5));
    assert_eq!(one("scale(1, 0, 1, 0, 127)"), OscArgument::Float(127.0));
    // Not clamped, and a range may run downwards.
    assert_eq!(one("scale(256, 0, 128, 0, 1)"), OscArgument::Float(2.0));
    assert_eq!(one("scale(0.25, 0, 1, 10, 0)"), OscArgument::Float(7.5));
    let moved: BTreeSet<String> = floats("scale(pick(0, 127), 0, 127, 0, 1)", 200)
        .into_iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(moved, ["0", "1"].map(String::from).into());
    assert_eq!(
        reach("scale(pick(0..127), 0, 127, -1, 1)"),
        Reach::Float {
            low: -1.0,
            high: 1.0
        }
    );
    // A range with no width has no value: refused when typed, skipped where drawn.
    assert_eq!(
        refused("scale(pick(0..3), 1, 1, 0, 1)", Place::Argument),
        "scale(pick(0..3), 1, 1, 0, 1) has no value: it scales from 1 to 1, a range with no width"
    );
    assert_eq!(
        refused("scale(3, 1, 1, 0, 1)", Place::Argument),
        "scale(3, 1, 1, 0, 1) has no value: it scales from 1 to 1, a range with no width"
    );
    let drawn = sent("scale(5, 0, pick(0, 10), 0, 1)", 200);
    assert!(drawn.contains(&None) && drawn.contains(&Some(OscArgument::Float(0.5))));
    // In an address, made whole.
    assert_eq!(
        address_parts("round(scale(pick(0..127), 0, 127, 0, 7))", 2000),
        numbers(0..=7)
    );
    assert_eq!(
        refused("scale(pick(0..127), 0, 127, 0, 7)", Place::Address),
        "an address takes a whole number, and scale(pick(0..127), 0, 127, 0, 7) gives a Float; \
         write round(scale(pick(0..127), 0, 127, 0, 7))"
    );
    assert_eq!(
        refused("round(scale(5, 0, pick(0, 10), 0, 7))", Place::Address),
        "an address needs a value at every send, and round(scale(5, 0, pick(0, 10), 0, 7)) may \
         have none"
    );
    assert_eq!(
        refused("scale(1, 2)", Place::Argument),
        "scale takes five numbers: scale(x, 0, 1, 0, 127)"
    );
}

#[test]
fn round_floor_ceil_and_int_give_an_int_nearest_down_up_and_towards_zero() {
    for (text, value) in [
        ("round(2.5)", 3),
        ("round(-2.5)", -3),
        ("round(2.4)", 2),
        ("floor(2.7)", 2),
        ("floor(-2.5)", -3),
        ("ceil(2.1)", 3),
        ("ceil(-2.5)", -2),
        ("int(2.7)", 2),
        ("int(-2.7)", -2),
        ("round(7)", 7),
        ("floor(true)", 1),
        ("floor(7 / 2)", 3),
        // An Int result stops at the ends of the Int range.
        ("round(1e10)", i32::MAX),
        ("floor(-1e10)", i32::MIN),
    ] {
        assert_eq!(one(text), OscArgument::Int(value), "{text}");
    }
    assert_eq!(argument("round(rand(0, 1.0))").gives(), Gives::Int);
    assert_eq!(ints("round(rand(0, 7.0))", 2000), (0..=7).collect());
    assert_eq!(reach("floor(rand(0, 4.0))"), Reach::Int { low: 0, high: 4 });
    assert_eq!(
        reach("ceil(pick(1..4) / 4)"),
        Reach::Int { low: 1, high: 1 }
    );
    // In an address.
    assert_eq!(address_parts("round(rand(0, 7.0))", 2000), numbers(0..=7));
    assert_eq!(address_parts("floor(pick(0..5) / 2)", 400), numbers(0..=2));
    assert_eq!(address_parts("ceil(pick(0..5) / 2)", 400), numbers(0..=3));
    assert_eq!(address_parts("int(rand(0, 3.0))", 400), numbers(0..=2));
    assert_eq!(
        refused("round(rand(-1.0, 1.0))", Place::Address),
        "an address can't take -1, which round(rand(-1.0, 1.0)) can reach; write max(0, \
         round(rand(-1.0, 1.0)))"
    );
    for name in ["round", "floor", "ceil", "int", "float", "abs"] {
        assert_eq!(
            refused(&format!("{name}(1, 2)"), Place::Argument),
            format!("{name} takes one number: {name}(x)")
        );
    }
}

#[test]
fn float_gives_a_float_and_abs_keeps_the_type_without_its_sign() {
    assert_eq!(one("float(3)"), OscArgument::Float(3.0));
    assert_eq!(one("float(true)"), OscArgument::Float(1.0));
    assert_eq!(argument("float(pick(1..4))").gives(), Gives::Float);
    assert_eq!(
        reach("float(pick(1..4))"),
        Reach::Float {
            low: 1.0,
            high: 4.0
        }
    );
    assert_eq!(
        refused("float(pick(1..4))", Place::Address),
        "an address takes a whole number, and float(pick(1..4)) gives a Float; write \
         round(float(pick(1..4)))"
    );
    assert_eq!(one("abs(-3)"), OscArgument::Int(3));
    assert_eq!(one("abs(-2.5)"), OscArgument::Float(2.5));
    assert_eq!(one("abs(-2147483647 - 1)"), OscArgument::Int(i32::MAX));
    assert_eq!(ints("abs(pick(-3..2))", 400), (0..=3).collect());
    assert_eq!(reach("abs(pick(-3..2))"), Reach::Int { low: 0, high: 3 });
    assert_eq!(reach("abs(pick(-5..-2))"), Reach::Int { low: 2, high: 5 });
    assert_eq!(
        reach("abs(rand(-2.0, 1.0))"),
        Reach::Float {
            low: 0.0,
            high: 2.0
        }
    );
    // In an address.
    assert_eq!(address_parts("abs(pick(-3..3))", 400), numbers(0..=3));
}

#[test]
fn functions_nest_sit_in_arithmetic_and_in_sets_and_of_numbers_alone_are_worked_out_once() {
    assert_eq!(one("max(1, 2) * 10"), OscArgument::Int(20));
    assert_eq!(one("round(scale(0.5, 0, 1, 0, 127))"), OscArgument::Int(64));
    assert_eq!(
        reach("max(1, 2)"),
        Reach::Int { low: 2, high: 2 },
        "worked out once"
    );
    assert_eq!(
        refused("scale(1, 0, 0, 0, 1) + 1", Place::Argument),
        "scale(1, 0, 0, 0, 1) has no value: it scales from 0 to 0, a range with no width"
    );
    assert_eq!(
        ints("pick(0, max(5, pick(1..9)))", 400),
        [0, 5, 6, 7, 8, 9].into()
    );
    assert_eq!(
        address_parts("pick(all, clamp(pick(0..9), 2, 3))", 400),
        ["all", "2", "3"].map(String::from).into()
    );
    // A call inside draws on its own spelling: the two picks move together.
    let expression = argument("pick(0..9) - min(pick(0..9), 4)");
    for draw in draws(200) {
        let Some(OscArgument::Int(value)) = expression.evaluate(&draw) else {
            panic!()
        };
        assert!((0..=5).contains(&value), "{value}");
    }
    assert!(
        refused("lerp(1, 2, 0.5)", Place::Argument).starts_with("no function 'lerp': pick, "),
        "a function still to come"
    );
    assert_eq!(
        refused("-round(1.5)", Place::Argument),
        "a minus goes between two values; to negate, write 0 - round(1.5)"
    );
}

#[test]
fn rand_takes_any_two_numbers_as_its_bounds() {
    // Worked out once when typed: the line Info View gives for rand.
    assert_eq!(
        argument("rand(0, 2 * 5)").summary(),
        Summary::Whole { low: 0, high: 10 }
    );
    assert_eq!(
        argument("rand(1 / 4, 1)").summary(),
        Summary::Float {
            low: 0.25,
            high: 1.0
        }
    );
    assert_eq!(
        argument("rand(max(1, 3), 0)").summary(),
        Summary::Whole { low: 0, high: 3 }
    );
    assert_eq!(
        refused("rand(0.5, 1 / 2)", Place::Argument),
        "rand(0.5, 1 / 2) holds no values"
    );
    // Worked out at each send: whole numbers where both bounds are, in either order.
    let wide = ints("rand(0, pick(1, 10))", 2000);
    assert_eq!(wide, (0..=10).collect());
    assert_eq!(ints("rand(pick(1, 10), 0)", 2000), (0..=10).collect());
    assert_eq!(
        argument("rand(0, pick(1, 10))").summary(),
        Summary::Worked(Reach::Int { low: 0, high: 10 })
    );
    let fine = floats("rand(0, pick(1.0, 2.0))", 400);
    assert!(fine.iter().all(|v| (0.0..2.0).contains(v)), "{fine:?}");
    assert!(fine.iter().any(|v| *v >= 1.0), "{fine:?}");
    assert_eq!(
        argument("rand(0, pick(1.0, 2.0))").summary(),
        Summary::Worked(Reach::Float {
            low: 0.0,
            high: 2.0
        })
    );
    // Two Float bounds that come out equal give that number (decided 2026-12-22), so every send
    // has a value; typed as plain numbers they are refused.
    let equal = floats("rand(1.0, pick(1, 2))", 200);
    assert!(equal.contains(&1.0) && equal.iter().any(|v| *v > 1.0));
    assert_eq!(
        refused("rand(1.0, 1.0)", Place::Argument),
        "rand(1.0, 1.0) holds no values"
    );
    for (text, error) in [
        ("rand(a, 1)", "rand takes two numbers: rand(0.2, 0.8)"),
        (
            "rand(0, pick(a, b))",
            "rand takes two numbers: rand(0.2, 0.8)",
        ),
        ("rand(0, 1, 2)", "rand takes two numbers: rand(0.2, 0.8)"),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
    // In an address: whole numbers of 0 or more.
    assert_eq!(address_parts("rand(0, pick(1..4))", 2000), numbers(0..=4));
    assert_eq!(address_parts("rand(1, 2 + 1)", 400), numbers(1..=3));
    assert_eq!(
        refused("rand(pick(-1, 1), 3)", Place::Address),
        "an address can't take -1, which pick(-1, 1) can reach; write max(0, pick(-1, 1))"
    );
    assert_eq!(
        refused("rand(0, pick(1.0, 2.0))", Place::Address),
        "an address can't take pick(1.0, 2.0)"
    );
}

#[test]
fn an_address_refuses_what_could_have_no_value_and_offers_a_spelling_that_works() {
    for (text, error) in [
        (
            "round(1 / pick(0, 1))",
            "an address needs a value at every send, and pick(0, 1) can be 0: / 0 has none",
        ),
        (
            "pick(0..3) - 1",
            "an address can't take -1, which pick(0..3) - 1 can reach; write max(0, pick(0..3) \
             - 1)",
        ),
        (
            "pick(1..4) / 2",
            "an address takes a whole number, and pick(1..4) / 2 gives a Float; write \
             round(pick(1..4) / 2)",
        ),
        (
            "pick(0..3) / 2 - 1",
            "an address takes a whole number, and pick(0..3) / 2 - 1 gives a Float; write \
             max(0, round(pick(0..3) / 2 - 1))",
        ),
    ] {
        assert_eq!(refused(text, Place::Address), error, "{text}");
        // The spelling offered reads.
        if let Some((_, fix)) = error.split_once("; write ") {
            address(fix);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Sends.

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

/// A looping one-bar clip named "Rise" whose lane `m1` holds `text`, hit on every eighth note,
/// launched and planned two seconds ahead.
fn planned(text: &str) -> Vec<(Option<OscPacket>, Option<Refers>)> {
    let mut clip = Clip::new(
        ClipId(7),
        "Rise",
        BeatTime::from_beats(4).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    let key = MessageKey("m1".into());
    clip.lanes.push(Lane::Message(
        MessageLane::parse(key.clone(), text).unwrap_or_else(|e| panic!("{text}: {e}")),
    ));
    clip.events = (0..8)
        .map(|n| Event {
            position: BeatTime(BeatTime::from_beats(1).unwrap().ticks() * n / 2),
            definition: HitRef::Message(key.clone()),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(OUT);
    track.slots[0].clip = Some(clip);
    let project = Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        random_seed: 1234,
        ..Project::default()
    };
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(2)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    planner
        .plan(&clock, start)
        .into_iter()
        .filter_map(|event| match event.action {
            PlannedAction::Send { packet, refers, .. } => Some((packet, refers)),
            _ => None,
        })
        .collect()
}

#[test]
fn functions_go_out_in_a_messages_address_and_arguments() {
    let mut boxes = BTreeSet::new();
    let sends = planned(
        "/{clamp(pick(0..9) - 3, 0, 4)}/x {round(scale(pick(0..9), 0, 9, 0, 90))} {rand(0, \
         pick(0..9))}",
    );
    assert!(!sends.is_empty());
    for (packet, refers) in sends {
        let (Some(OscPacket::Message(message)), None) = (packet, refers) else {
            panic!("every hit has a value");
        };
        boxes.insert(message.addr.clone());
        let [OscType::Int(scaled), OscType::Int(drawn)] = message.args[..] else {
            panic!("{:?}", message.args);
        };
        // One pick, drawn alike in the address and the arguments.
        let pick = scaled / 10;
        assert_eq!(message.addr, format!("/{}/x", (pick - 3).clamp(0, 4)));
        assert!((0..=pick).contains(&drawn), "{drawn} past {pick}");
    }
    assert!(boxes.len() > 1, "{boxes:?}");
}

#[test]
fn a_send_whose_function_has_no_value_is_skipped_and_says_why() {
    let sends = planned("/level {scale(1, 0, pick(0, 1), 0, 1)}");
    let skipped: Vec<String> = sends
        .iter()
        .filter_map(|(packet, refers)| match (packet, refers) {
            (None, Some(Refers::Dangling(skip))) => Some(skip.text()),
            _ => None,
        })
        .collect();
    assert!(!skipped.is_empty() && skipped.len() < sends.len());
    assert!(skipped.iter().all(
        |text| text == "Clip 'Rise' skipped /level: scale(1, 0, pick(0, 1), 0, 1) has no value"
    ));
}
