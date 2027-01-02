//! The maths functions (decided 2026-12-21, built 2026-12-22): `sin`, `cos` and `tan` in cycles,
//! `sqrt`, `pow`, `exp`, `log`, `pi()`, `mix`, `sign` and `not`. Each gives a Float but the last two, has no
//! value where its result isn't a finite number, bounds the range it reaches so an address may
//! hold it, and gives the same bits on every platform.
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

/// The one Float an expression sends at every draw.
fn float(text: &str) -> f32 {
    match argument(text).evaluate(&Draw::default()) {
        Some(OscArgument::Float(value)) => value,
        other => panic!("{text}: {other:?} isn't a Float"),
    }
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
fn sin_cos_and_tan_count_cycles_and_land_exactly_on_the_quarters() {
    for (text, value) in [
        ("sin(0)", 0.0),
        ("sin(0.25)", 1.0),
        ("sin(0.5)", 0.0),
        ("sin(0.75)", -1.0),
        ("sin(1)", 0.0),
        ("sin(-0.25)", -1.0),
        ("sin(2.25)", 1.0),
        ("cos(0)", 1.0),
        ("cos(0.25)", 0.0),
        ("cos(0.5)", -1.0),
        ("cos(1)", 1.0),
        ("tan(0)", 0.0),
        ("tan(0.125)", 1.0),
        ("tan(-0.125)", -1.0),
        ("tan(0.5)", 0.0),
    ] {
        let got = float(text);
        assert_eq!(got, value, "{text}");
        // No negative zero goes out.
        assert_eq!(got.to_bits(), (value + 0.0).to_bits(), "{text}");
    }
    // A wave every 16 beats is sin(beat / 16).
    assert_eq!(float("sin(4 / 16)"), 1.0);
    assert_eq!(argument("sin(1)").gives(), Gives::Float);
}

#[test]
fn the_other_maths_functions_give_their_known_values() {
    for (text, value) in [
        ("sqrt(16)", 4.0),
        ("sqrt(0)", 0.0),
        ("pow(2, 3)", 8.0),
        ("pow(2, -1)", 0.5),
        ("pow(-2, 3)", -8.0),
        ("pow(9, 0.5)", 3.0),
        ("exp(0)", 1.0),
        ("log(1)", 0.0),
        ("log(8, 2)", 3.0),
        ("log(1000, 10)", 3.0),
        ("pi()", std::f32::consts::PI),
        ("pi() * 2", std::f32::consts::TAU),
        ("mix(0.2, 0.8, 0.5)", 0.5),
        ("mix(10, 20, 0)", 10.0),
        ("mix(10, 20, 1)", 20.0),
        // Not clamped.
        ("mix(10, 20, 2)", 30.0),
        ("mix(10, 20, true)", 20.0),
    ] {
        assert_eq!(float(text), value, "{text}");
    }
    for (text, value) in [
        ("sign(-3)", -1),
        ("sign(0)", 0),
        ("sign(0.25)", 1),
        ("sign(-0.0)", 0),
        ("sign(true)", 1),
    ] {
        assert_eq!(
            argument(text).evaluate(&Draw::default()),
            Some(OscArgument::Int(value)),
            "{text}"
        );
    }
    assert_eq!(argument("sign(pick(-3..3))").gives(), Gives::Int);
    // Every other one gives a Float, from Ints too.
    for text in [
        "sqrt(4)",
        "pow(2, 2)",
        "exp(1)",
        "log(1)",
        "pi()",
        "mix(1, 2, 1)",
        "tan(0)",
    ] {
        assert_eq!(argument(text).gives(), Gives::Float, "{text}");
    }
}

/// The bits each sends, as `libm` works them out (captured 2026-12-22 on macOS). The engine takes
/// its maths from `libm` rather than the platform, so these hold on Linux too; a platform `sin`
/// may differ in the last bit.
#[test]
fn the_maths_gives_the_same_bits_on_every_platform() {
    for (text, bits) in [
        ("sin(0.1)", 0x3f16_7918_u32),
        ("cos(0.3)", 0xbe9e_377c),
        ("tan(0.1)", 0x3f39_feb1),
        ("sin(1.0 / 3)", 0x3f5d_b3d7),
        ("cos(1.7)", 0xbe9e_3770),
        ("sin(0.4) * 0.5", 0x3e96_7918),
        ("sqrt(2)", 0x3fb5_04f3),
        ("pow(2, 0.5)", 0x3fb5_04f3),
        ("pow(1.5, 2.5)", 0x4030_5cff),
        ("exp(1)", 0x402d_f854),
        ("exp(-2.5)", 0x3da8_1c2e),
        ("log(10)", 0x4013_5d8e),
        ("log(8, 2)", 0x4040_0000),
        ("mix(0.2, 0.8, 0.3)", 0x3ec2_8f5d),
        ("pi()", 0x4049_0fdb),
    ] {
        assert_eq!(float(text).to_bits(), bits, "{text}: {}", float(text));
    }
}

#[test]
fn a_result_that_isnt_a_finite_number_has_no_value() {
    for text in [
        "sqrt(-1)",
        "log(0)",
        "log(-1)",
        "log(8, 1)",
        "log(8, 0)",
        "tan(0.25)",
        "tan(0.75)",
        "pow(-8, 1 / 3)",
        "pow(0, -1)",
        "exp(1000)",
    ] {
        assert_eq!(
            refused(text, Place::Argument),
            format!("{text} has no value"),
            "{text}"
        );
    }
    // Drawn, that send has none.
    let roots = sent("sqrt(pick(-1, 4))", 200);
    assert!(roots.contains(&None) && roots.contains(&Some(OscArgument::Float(2.0))));
    let logs = sent("log(pick(0, 1))", 200);
    assert!(logs.contains(&None) && logs.contains(&Some(OscArgument::Float(0.0))));
}

#[test]
fn each_works_out_the_range_it_reaches() {
    let float = |low: f32, high: f32| Reach::Float { low, high };
    assert_eq!(reach("sin(rand(0, 1.0))"), float(-1.0, 1.0));
    assert_eq!(reach("cos(pick(0..9))"), float(-1.0, 1.0));
    assert_eq!(reach("3.5 + 3.5 * sin(rand(0, 1.0))"), float(0.0, 7.0));
    assert_eq!(reach("sqrt(pick(0, 49))"), float(0.0, 7.0));
    assert_eq!(reach("sqrt(pick(-1, 4))"), float(0.0, 2.0));
    assert_eq!(reach("exp(pick(0, 1))"), float(1.0, std::f32::consts::E));
    assert_eq!(reach("log(pick(1, 1000), 10)"), float(0.0, 3.0));
    assert_eq!(reach("pow(2, pick(0..3))"), float(1.0, 8.0));
    assert_eq!(reach("pow(pick(1..4), 0.5)"), float(1.0, 2.0));
    assert_eq!(reach("mix(0, 7, rand(0, 1.0))"), float(0.0, 7.0));
    assert_eq!(reach("tan(rand(0, 0.125))"), float(0.0, 1.0));
    assert_eq!(reach("tan(rand(0, 0.5))"), Reach::AnyFloat);
    assert_eq!(reach("pow(pick(-2..2), 2)"), Reach::AnyFloat);
    assert_eq!(reach("sign(pick(-3..3))"), Reach::Int { low: -1, high: 1 });
    assert_eq!(reach("sign(pick(1..3))"), Reach::Int { low: 1, high: 1 });
}

#[test]
fn in_an_address_sin_and_cos_pass_inside_round_and_the_others_where_they_are_bounded() {
    assert_eq!(
        address_parts("round(3.5 + 3.5 * sin(rand(0, 1.0)))", 4000),
        numbers(0..=7)
    );
    assert_eq!(
        address_parts("round(3.5 + 3.5 * cos(rand(0, 1.0)))", 4000),
        numbers(0..=7)
    );
    assert_eq!(
        address_parts("round(sqrt(pick(0..49)))", 2000),
        numbers(0..=7)
    );
    assert_eq!(
        address_parts("round(exp(rand(0, 1.0)))", 2000),
        numbers(1..=3)
    );
    assert_eq!(
        address_parts("round(log(pick(1..100), 10))", 2000),
        numbers(0..=2)
    );
    assert_eq!(
        address_parts("round(pow(2, pick(0..3)))", 400),
        ["1", "2", "4", "8"].map(String::from).into()
    );
    assert_eq!(
        address_parts("round(tan(rand(0, 0.125)))", 400),
        numbers(0..=1)
    );
    assert_eq!(
        address_parts("round(mix(0, 7, rand(0, 1.0)))", 2000),
        numbers(0..=7)
    );
    assert_eq!(address_parts("sign(pick(-3..3)) + 1", 400), numbers(0..=2));
    for (text, error) in [
        (
            "sin(rand(0, 1.0))",
            "an address takes a whole number, and sin(rand(0, 1.0)) gives a Float; write \
             max(0, round(sin(rand(0, 1.0))))",
        ),
        (
            "round(sin(rand(0, 1.0)))",
            "an address can't take -1, which round(sin(rand(0, 1.0))) can reach; write max(0, \
             round(sin(rand(0, 1.0))))",
        ),
        (
            "round(sqrt(pick(-1, 4)))",
            "an address needs a value at every send, and round(sqrt(pick(-1, 4))) may have none",
        ),
        (
            "round(log(pick(0..9)))",
            "an address needs a value at every send, and round(log(pick(0..9))) may have none",
        ),
        (
            "round(log(8, pick(1..3)))",
            "an address needs a value at every send, and round(log(8, pick(1..3))) may have none",
        ),
        (
            // A base below 0 has no log, though its range alone looks bounded.
            "round(0 - log(8, pick(-1, 0.5)))",
            "an address needs a value at every send, and round(0 - log(8, pick(-1, 0.5))) may have \
             none",
        ),
        (
            "clamp(round(tan(rand(0, 0.5))), 0, 7)",
            "an address needs a value at every send, and clamp(round(tan(rand(0, 0.5))), 0, 7) \
             may have none",
        ),
        (
            "round(pow(pick(-2..2), 2))",
            "an address needs a value at every send, and round(pow(pick(-2..2), 2)) may have none",
        ),
    ] {
        assert_eq!(refused(text, Place::Address), error, "{text}");
        if let Some((_, fix)) = error.split_once("; write ") {
            address(fix);
        }
    }
    // Where a bound is shown, a clamp makes any of them safe.
    assert_eq!(
        address_parts("clamp(round(exp(rand(0, 5.0))), 0, 7)", 2000),
        numbers(1..=7)
    );
}

#[test]
fn pi_takes_its_brackets_and_each_takes_its_count_of_numbers() {
    // A bare pi is text, as any bare word.
    assert_eq!(argument("pick(pi, rho)").gives(), Gives::String);
    for (text, error) in [
        ("pi(1)", "pi takes nothing: pi()"),
        ("sin()", "sin takes one number: sin(x)"),
        ("sin(0, 1)", "sin takes one number: sin(x)"),
        ("pow(2)", "pow takes two numbers: pow(x, 2)"),
        ("log()", "log takes one number or two: log(x) or log(x, 10)"),
        (
            "log(1, 2, 3)",
            "log takes one number or two: log(x) or log(x, 10)",
        ),
        ("mix(1, 2)", "mix takes three numbers: mix(a, b, 0.5)"),
        ("sign(a)", "sign takes numbers, and a is text"),
        (
            "lerp(1, 2, 0.5)",
            "no function 'lerp': pick, shuffle, step, rand, chance, min, max, clamp, scale, round, floor, ceil, int, float, abs, sin, cos, tan, sqrt, pow, exp, log, pi, mix, sign, not, ms, sec, beats, truepick, trueshuffle, truerand, truechance",
        ),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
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
fn maths_goes_out_in_a_messages_address_and_arguments() {
    let sends = planned("/{round(3.5 + 3.5 * sin(pick(0..7) / 8))}/on {cos(pick(0..7) / 8)}");
    assert!(!sends.is_empty());
    let mut boxes = BTreeSet::new();
    for (packet, refers) in sends {
        let (Some(OscPacket::Message(message)), None) = (packet, refers) else {
            panic!("every hit has a value");
        };
        let OscType::Float(cos) = message.args[0] else {
            panic!("{:?}", message.args);
        };
        // One pick, drawn alike in both: the point sits on the unit circle.
        let part: f32 = message.addr[1..2].parse().unwrap();
        let sin = (part - 3.5) / 3.5;
        assert!(
            (sin * sin + cos * cos - 1.0).abs() < 0.2,
            "{} {cos}",
            message.addr
        );
        boxes.insert(message.addr);
    }
    assert!(boxes.len() > 1, "{boxes:?}");
}

#[test]
fn a_send_whose_maths_has_no_value_is_skipped_and_says_why() {
    let sends = planned("/level {sqrt(pick(-1, 4))}");
    let skipped: Vec<String> = sends
        .iter()
        .filter_map(|(packet, refers)| match (packet, refers) {
            (None, Some(Refers::Dangling(skip))) => Some(skip.text()),
            _ => None,
        })
        .collect();
    assert!(!skipped.is_empty() && skipped.len() < sends.len());
    assert!(
        skipped
            .iter()
            .all(|text| text == "Clip 'Rise' skipped /level: sqrt(pick(-1, 4)) has no value")
    );
}

#[test]
fn not_is_true_where_its_argument_is_false_or_0() {
    for (text, value) in [
        ("not(true)", false),
        ("not(false)", true),
        ("not(0)", true),
        ("not(-0.0)", true),
        ("not(0.25)", false),
        ("not(-3)", false),
        ("not(not(5))", true),
    ] {
        let sent = argument(text).evaluate(&Draw::default());
        assert_eq!(sent, Some(OscArgument::Bool(value)), "{text}");
    }
    assert_eq!(argument("not(pick(0, 1))").gives(), Gives::Bool);
    let both = [true, false].map(|on| Some(OscArgument::Bool(on)));
    let drawn = sent("not(pick(0, 1))", 200);
    assert!(both.iter().all(|value| drawn.contains(value)));
    // A Bool, which counts as 1 or 0 where an address asks for a whole number.
    assert_eq!(
        refused("not(pick(0, 1))", Place::Address),
        "an address takes a whole number, and not(pick(0, 1)) is a Bool; write max(0, \
         not(pick(0, 1)))"
    );
    assert_eq!(
        address_parts("max(0, not(pick(0, 1)))", 200),
        numbers(0..=1)
    );
    assert_eq!(address_parts("1 + not(pick(3..5))", 200), numbers(1..=1));
    for (text, error) in [
        ("not()", "not takes true, false or a number: not(x)"),
        ("not(1, 2)", "not takes true, false or a number: not(x)"),
        ("not(a)", "not takes numbers, and a is text"),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
}
