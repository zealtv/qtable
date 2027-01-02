//! The widened expression grammar (decided 2026-12-21): operators beside numbers, calls and
//! reads; brackets and precedence; calls inside calls and set items that are expressions; one
//! type rule; saturating Ints; a range worked out for an address and for Info View; a result
//! with no value skipped as it is sent; and an older set's number-only names quoted as it opens.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner, Refers};
use rosc::{OscPacket, OscType};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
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

/// What an argument expression sends over a run of draws.
fn sent(text: &str, count: u64) -> Vec<Option<OscArgument>> {
    let expression = argument(text);
    draws(count)
        .map(|draw| expression.evaluate(&draw))
        .collect()
}

/// The one value an expression sends at any draw.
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

#[test]
fn adding_subtracting_and_multiplying_give_an_int_from_two_ints_else_a_float() {
    assert_eq!(one("1 + 2"), OscArgument::Int(3));
    assert_eq!(one("7 - 10"), OscArgument::Int(-3));
    assert_eq!(one("6 * 7"), OscArgument::Int(42));
    assert_eq!(one("1 + 0.5"), OscArgument::Float(1.5));
    assert_eq!(one("2.5 - 1"), OscArgument::Float(1.5));
    assert_eq!(one("2 * 0.25"), OscArgument::Float(0.5));
    assert_eq!(argument("pick(0..3) + 1").gives(), Gives::Int);
    assert_eq!(argument("pick(0..3) * 0.5").gives(), Gives::Float);
    assert_eq!(argument("rand(0.2, 0.8) - 1").gives(), Gives::Float);
    assert_eq!(ints("pick(0..3) + 1", 400), BTreeSet::from([1, 2, 3, 4]));
    assert_eq!(
        ints("pick(1..3) * pick(3..1)", 800),
        BTreeSet::from([1, 2, 3, 4, 6, 9])
    );
}

#[test]
fn dividing_always_gives_a_float() {
    assert_eq!(one("1 / 4"), OscArgument::Float(0.25));
    assert_eq!(one("60000 / 128"), OscArgument::Float(468.75));
    assert_eq!(one("4 / 2"), OscArgument::Float(2.0));
    let halves = argument("pick(4, 8) / 4");
    assert_eq!(halves.gives(), Gives::Float);
    let values: BTreeSet<String> = draws(200)
        .map(|draw| format!("{:?}", halves.evaluate(&draw).unwrap()))
        .collect();
    assert_eq!(
        values,
        BTreeSet::from(["Float(1.0)".into(), "Float(2.0)".into()])
    );
}

#[test]
fn a_remainder_takes_the_sign_of_its_right_side() {
    assert_eq!(one("7 % 3"), OscArgument::Int(1));
    assert_eq!(one("-7 % 3"), OscArgument::Int(2));
    assert_eq!(one("7 % -3"), OscArgument::Int(-2));
    assert_eq!(one("-7 % -3"), OscArgument::Int(-1));
    assert_eq!(one("6 % 3"), OscArgument::Int(0));
    assert_eq!(one("7.5 % 2"), OscArgument::Float(1.5));
    assert_eq!(one("-0.5 % 2"), OscArgument::Float(1.5));
    assert_eq!(argument("pick(0..9) % 4").gives(), Gives::Int);
    assert_eq!(argument("pick(0..9) % 2.5").gives(), Gives::Float);
    // x % 8 lands in 0 to 7 for any x.
    assert_eq!(
        ints("(pick(0..40) - 20) % 8", 2000),
        (0..8).collect::<BTreeSet<_>>()
    );
}

#[test]
fn times_divide_and_remainder_bind_tighter_and_brackets_group() {
    assert_eq!(one("1 + 2 * 3"), OscArgument::Int(7));
    assert_eq!(one("(1 + 2) * 3"), OscArgument::Int(9));
    assert_eq!(one("10 - 4 - 3"), OscArgument::Int(3));
    assert_eq!(one("2 * 3 % 4"), OscArgument::Int(2));
    assert_eq!(one("8 / 2 / 2"), OscArgument::Float(2.0));
    assert_eq!(one("(2 * (3 + 1))"), OscArgument::Int(8));
    assert_eq!(one("1 - (2 - 3)"), OscArgument::Int(2));
}

#[test]
fn spaces_are_free_and_a_call_keeps_its_draw_however_it_is_spaced() {
    for text in ["1+2", "1 + 2", " 1+2 ", "1 +2"] {
        assert_eq!(one(text), OscArgument::Int(3), "{text}");
    }
    assert_eq!(sent("pick(0..3)+1", 64), sent("pick( 0..3 ) + 1", 64));
}

#[test]
fn a_number_carries_its_sign_where_a_value_is_expected_and_a_minus_after_a_value_subtracts() {
    assert_eq!(one("3 - -4"), OscArgument::Int(7));
    assert_eq!(one("5 -1"), OscArgument::Int(4));
    assert_eq!(one("-2 * 3"), OscArgument::Int(-6));
    assert_eq!(ints("pick(-1, 1) * 2", 200), BTreeSet::from([-2, 2]));
    // No minus before anything else: a bare name keeps its hyphen.
    assert_eq!(argument("pick(-a, b)").gives(), Gives::String);
}

#[test]
fn a_bare_name_is_taken_whole_and_operators_split_beside_numbers_calls_and_reads() {
    let names = |text: &str| -> BTreeSet<String> {
        sent(text, 400)
            .into_iter()
            .map(|value| match value {
                Some(OscArgument::String(name)) => name,
                other => panic!("{text}: {other:?}"),
            })
            .collect()
    };
    assert_eq!(
        names("pick(kick-1, a/b)"),
        BTreeSet::from(["kick-1".into(), "a/b".into()])
    );
    assert_eq!(
        names("pick(4x4, 1-a, 50%)"),
        BTreeSet::from(["4x4".into(), "1-a".into(), "50%".into()])
    );
    assert_eq!(names("pick(x*, *y, a+b)").len(), 3);
    // Beside a number or a call, an operator splits.
    assert_eq!(ints("2*pick(0..3)", 400), BTreeSet::from([0, 2, 4, 6]));
    assert_eq!(ints("pick(0..3)+1", 400), BTreeSet::from([1, 2, 3, 4]));
    assert_eq!(
        ints("pick(1..2)*pick(2..1)", 400),
        BTreeSet::from([1, 2, 4])
    );
    // A call spelled alike is one draw, so this square only squares.
    assert_eq!(
        ints("pick(1..3)*pick(1..3)", 400),
        BTreeSet::from([1, 4, 9])
    );
    // A set item made only of numbers and operators is arithmetic now; quoted, it stays text.
    let quarters = argument("pick(1/4, 1/8)");
    assert_eq!(quarters.gives(), Gives::Float);
    assert_eq!(argument("pick(\"1/4\", \"1/8\")").gives(), Gives::String);
    assert_eq!(
        ints("pick(2024-01-05, 2024-01-06)", 200),
        BTreeSet::from([2017, 2018])
    );
    // A read is taken as far as its key goes, and a key may hold a hyphen.
    let key = argument("surface.gain-2");
    assert_eq!(key.reference().unwrap().parameter.0, "gain-2");
    for (text, value) in [
        ("surface.gain - 2", 5),
        ("surface.gain*2", 14),
        ("surface.gain+2", 9),
        ("1 + surface.gain", 8),
    ] {
        let expression = argument(text);
        assert_eq!(expression.references()[0].parameter.0, "gain", "{text}");
        assert_eq!(
            expression.evaluate_with(&Draw::default(), &|_| Some(ReadValue {
                ty: FieldType::Int,
                value: Some(OscArgument::Int(7)),
            })),
            Some(OscArgument::Int(value)),
            "{text}"
        );
    }
}

#[test]
fn a_bool_counts_as_one_or_zero_and_text_in_arithmetic_is_refused() {
    let flips = argument("pick(true, false)");
    assert_eq!(flips.gives(), Gives::Bool);
    assert_eq!(flips.field_type(), Some(FieldType::Bool));
    let seen: BTreeSet<String> = draws(200)
        .map(|draw| format!("{:?}", flips.evaluate(&draw).unwrap()))
        .collect();
    assert_eq!(
        seen,
        BTreeSet::from(["Bool(false)".into(), "Bool(true)".into()])
    );
    assert_eq!(
        ints("pick(true, false) * 127", 200),
        BTreeSet::from([0, 127])
    );
    assert_eq!(one("true + true"), OscArgument::Int(2));
    assert_eq!(
        refused("pick(true, true)", Place::Argument),
        "pick(true, true): true is there twice"
    );
    assert_eq!(
        refused("pick(true, 1)", Place::Argument),
        "pick from one type of value in an argument"
    );
    assert_eq!(
        refused("pick(a, b) + 1", Place::Argument),
        "text can't take part in arithmetic: pick(a, b)"
    );
    assert_eq!(
        refused("\"x\" * 2", Place::Argument),
        "text can't take part in arithmetic: \"x\""
    );
    // The message names the function typed.
    assert_eq!(
        refused("shuffle(1, a)", Place::Argument),
        "shuffle from one type of value in an argument"
    );
}

#[test]
fn an_int_stops_at_the_ends_of_its_range() {
    assert_eq!(one("2147483647 + 1"), OscArgument::Int(i32::MAX));
    assert_eq!(one("-2147483648 - 1"), OscArgument::Int(i32::MIN));
    assert_eq!(one("65536 * 65536"), OscArgument::Int(i32::MAX));
    assert_eq!(one("-2147483648 % -1"), OscArgument::Int(0));
    assert_eq!(
        ints("pick(2147483647, 2147483646) * -2", 200),
        BTreeSet::from([i32::MIN])
    );
}

#[test]
fn a_result_with_no_value_is_refused_when_typed_and_sends_nothing_when_drawn() {
    assert_eq!(refused("1 / 0", Place::Argument), "1 / 0 has no value");
    assert_eq!(refused("1 % 0", Place::Argument), "1 % 0 has no value");
    assert_eq!(refused("1.5 % 0", Place::Argument), "1.5 % 0 has no value");
    assert_eq!(
        refused("1e38 * 10", Place::Argument),
        "1e38 * 10 has no value: it lies past the largest Float"
    );
    assert_eq!(
        refused("pick(1, 1 / 0)", Place::Argument),
        "1 / 0 has no value"
    );
    let values = sent("1 / pick(0, 1)", 200);
    assert!(values.contains(&None), "a division by 0 sends nothing");
    assert!(values.contains(&Some(OscArgument::Float(1.0))));
    assert!(
        sent("pick(1..3) % step(0..0)", 8)
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn calls_nest_and_a_sets_items_may_be_expressions() {
    assert_eq!(
        ints("pick(pick(1, 2), 10)", 400),
        BTreeSet::from([1, 2, 10])
    );
    assert_eq!(
        ints("pick(0, pick(1..3) * 10)", 400),
        BTreeSet::from([0, 10, 20, 30])
    );
    assert_eq!(ints("step(1 + 1, 3 * 3)", 4), BTreeSet::from([2, 9]));
    assert_eq!(argument("pick(1/4, 1/8)").count(), Some(2));
    assert_eq!(
        refused("pick(1/4, 0.25)", Place::Argument),
        "pick(1/4, 0.25): 0.25 is there twice"
    );
    // The inner call counts its lane's hits as one alone does.
    assert!(argument("pick(1, step(0..3))").counts_hits());
    assert!(argument("1 + shuffle(0..3)").counts_hits());
    assert!(!argument("1 + pick(0..3)").counts_hits());
    assert!(argument("1 + truepick(0..3)").is_fresh());
}

#[test]
fn each_call_draws_on_its_own_spelling_wherever_it_sits() {
    let alone = argument("rand(0, 1.0)");
    let inside = argument("100 + rand(0, 1.0) * 100");
    let spaced = argument("100+rand( 0, 1.0 )*100");
    let shifted = argument("pick(0..3) + 1");
    let plain = argument("pick(0..3)");
    for draw in draws(64) {
        let Some(OscArgument::Float(r)) = alone.evaluate(&draw) else {
            panic!("rand sends a Float");
        };
        let expected = (100.0 + f64::from(r) * 100.0) as f32;
        assert_eq!(inside.evaluate(&draw), Some(OscArgument::Float(expected)));
        assert_eq!(spaced.evaluate(&draw), Some(OscArgument::Float(expected)));
        let Some(OscArgument::Int(p)) = plain.evaluate(&draw) else {
            panic!("pick of whole numbers sends an Int");
        };
        assert_eq!(shifted.evaluate(&draw), Some(OscArgument::Int(p + 1)));
    }
    // Another spelling draws apart.
    let other = argument("pick(3..0) + 1");
    assert!(draws(64).any(|draw| other.evaluate(&draw) != shifted.evaluate(&draw)));
}

#[test]
fn a_scope_word_and_a_dot_is_kept_for_reads() {
    for scope in ["track", "mixer"] {
        let name = format!("{scope}.wav");
        assert_eq!(
            refused(&format!("pick({name}, b)"), Place::Argument),
            format!(
                "{scope}. is kept for reads qtable doesn't have yet; quote a name to send it as \
                 text: \"{name}\""
            )
        );
        argument(&format!("pick(\"{name}\", b)"));
        argument(&format!("pick({scope}, b)"));
    }
    // `hit`, `clip` and `set` have reads, and say which for any other key.
    for (name, reads) in [
        ("hit.wav", "hit has one, hit.n"),
        ("clip.wav", "clip has two, clip.phase and clip.beat"),
        ("set.wav", "set has two, set.beat and set.tempo"),
    ] {
        assert_eq!(
            refused(&format!("pick({name}, b)"), Place::Argument),
            format!("{name} isn't a read; {reads}; quote a name to send it as text: \"{name}\"")
        );
        argument(&format!("pick(\"{name}\", b)"));
    }
    argument("pick(clip, set)");
    // `var` alone is a name, as `path` is; with a dot it reads a variable.
    argument("pick(var, path)");
    assert_eq!(argument("pick(var.wav, 1)").references().len(), 1);
    assert!(argument("pick(\"var.wav\", b)").references().is_empty());
    // Each hint offers only a spelling that works where the read stands.
    assert_eq!(
        refused("track.n", Place::Argument),
        "track. is kept for reads qtable doesn't have yet; to send it as text, type track.n without braces"
    );
    assert_eq!(
        refused("track.n % 8", Place::Address),
        "track. is kept for reads qtable doesn't have yet"
    );
}

#[test]
fn braces_holding_one_plain_value_or_braces_inside_are_refused() {
    for (text, shown) in [
        ("5", "5"),
        ("intro", "intro"),
        ("(5)", "5"),
        ("\"a b\"", "\"a b\""),
        ("-1.5", "-1.5"),
    ] {
        assert_eq!(
            refused(text, Place::Argument),
            format!("a plain value needs no braces: {shown}"),
            "{text}"
        );
    }
    assert_eq!(
        refused(" ", Place::Argument),
        "braces in a message hold an expression: {pick(0..48)}"
    );
    for (text, error) in [
        (
            "/x {{surface.cutoff} * 0.5}",
            "one pair of braces holds the whole expression: {surface.cutoff * 0.5}",
        ),
        (
            "/{{pick(0..3)}}/x",
            "one pair of braces holds the whole expression: {pick(0..3)}",
        ),
        ("/x {pick(0..3) +}", "pick(0..3) + needs a value after it"),
        ("/x {(1 + 2}", "the bracket before 1 + 2 is never closed"),
        ("/x {1 + 2)}", "a bracket closes that never opened: 1 + 2)"),
    ] {
        let refusal = parse_message(text).expect_err(text).0;
        assert_eq!(refusal, error, "{text}");
    }
}

#[test]
fn an_address_takes_arithmetic_it_can_show_stays_at_zero_or_more() {
    assert_eq!(
        address_parts("pick(0..3) + 1", 400),
        ["1", "2", "3", "4"].map(String::from).into()
    );
    assert_eq!(
        address_parts("(pick(0..20) - 10) % 8", 2000),
        (0..8).map(|n| n.to_string()).collect()
    );
    assert_eq!(
        address_parts("pick(-1, 1) + 1", 400),
        ["0", "2"].map(String::from).into()
    );
    assert_eq!(address("pick(0..3) * 2").gives(), Gives::Text);
    for (text, error) in [
        (
            "pick(0..3) - 1",
            "an address can't take -1, which pick(0..3) - 1 can reach; write max(0, pick(0..3) - 1)",
        ),
        (
            "pick(1..4) / 2",
            "an address takes a whole number, and pick(1..4) / 2 gives a Float; write round(pick(1..4) / 2)",
        ),
        (
            "pick(0..3) % pick(0..2)",
            "an address needs a value at every send, and pick(0..2) can be 0: % 0 has none",
        ),
        (
            "pick(a, b) + 1",
            "text can't take part in arithmetic: pick(a, b)",
        ),
        ("pick(1, 2 - 3)", "an address can't take 2 - 3"),
        (
            "pick(1, pick(0..2) - 1)",
            "an address can't take -1, which pick(0..2) - 1 can reach; write max(0, pick(0..2) - 1)",
        ),
        (
            "1 / 2",
            "an address takes a whole number, and 1 / 2 gives a Float; write round(1 / 2)",
        ),
    ] {
        assert_eq!(refused(text, Place::Address), error, "{text}");
    }
    // A quoted name makes an address part where it is a valid one, so an older set's text keeps
    // its address.
    assert_eq!(
        address_parts("pick(\"1-2\", 5)", 200),
        ["1-2", "5"].map(String::from).into()
    );
    assert_eq!(
        refused("pick(\"a b\", c)", Place::Address),
        "an address can't take \"a b\": path part cannot contain whitespace"
    );
}

#[test]
fn info_view_reads_what_arithmetic_can_reach() {
    for (text, reach) in [
        ("60 + pick(0, 3, 7, 10)", Reach::Int { low: 60, high: 70 }),
        ("pick(0..3) + 1", Reach::Int { low: 1, high: 4 }),
        ("(pick(0..40) - 20) % 8", Reach::Int { low: 0, high: 7 }),
        ("pick(true, false) * 127", Reach::Int { low: 0, high: 127 }),
        (
            "1 / pick(1, 2)",
            Reach::Float {
                low: 0.5,
                high: 1.0,
            },
        ),
        (
            "rand(0.2, 0.8) * 2",
            Reach::Float {
                low: 0.4,
                high: 1.6,
            },
        ),
        ("1 / pick(-1, 1)", Reach::AnyFloat),
        (
            "60000 / 128",
            Reach::Float {
                low: 468.75,
                high: 468.75,
            },
        ),
        (
            "2147483647 + pick(0..1)",
            Reach::Int {
                low: i32::MAX,
                high: i32::MAX,
            },
        ),
    ] {
        let expression = argument(text);
        assert_eq!(expression.reach(), Some(reach), "{text}");
        assert_eq!(expression.summary(), Summary::Worked(reach), "{text}");
    }
    // One call keeps the line it has.
    assert_eq!(
        argument("pick(1/4, 1/8)").summary(),
        Summary::Pick { count: 2 }
    );
    assert_eq!(argument("pick(1/4, 1/8)").reach(), None);
}

// ---------------------------------------------------------------------------------------------
// Sends.

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

/// A looping one-bar clip named "Rise" whose lane `m1` holds `text`, hit on every eighth note.
fn project(text: &str) -> Project {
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
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        random_seed: 1234,
        ..Project::default()
    }
}

fn plan(project: Project) -> Vec<DueEvent> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(2)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    planner.plan(&clock, start)
}

#[test]
fn a_send_whose_expression_has_no_value_is_skipped_and_says_why() {
    let planned = plan(project("/level {1 / pick(0, 1)}"));
    let (mut sent, mut skipped) = (Vec::new(), Vec::new());
    for event in &planned {
        if let PlannedAction::Send { packet, refers, .. } = &event.action {
            match (packet, refers) {
                (Some(OscPacket::Message(message)), None) => sent.push(message.args.clone()),
                (None, Some(Refers::Dangling(skip))) => skipped.push(skip.text()),
                other => panic!("{other:?}"),
            }
        }
    }
    assert!(
        !sent.is_empty() && !skipped.is_empty(),
        "{sent:?} {skipped:?}"
    );
    assert!(sent.iter().all(|args| args == &[OscType::Float(1.0)]));
    assert!(
        skipped
            .iter()
            .all(|text| text == "Clip 'Rise' skipped /level: 1 / pick(0, 1) has no value")
    );
    // A lane that always has a value plans every hit.
    let whole = plan(project("/level {1 / pick(1, 2)}"));
    assert!(
        whole
            .iter()
            .all(|event| !matches!(&event.action, PlannedAction::Send { packet: None, .. }))
    );
}

#[test]
fn arithmetic_goes_out_in_a_messages_address_and_arguments() {
    let planned = plan(project(
        "/{pick(0..3) + 1}/x {60000 / 128} {pick(0..3) * 2}",
    ));
    let mut boxes = BTreeSet::new();
    for event in &planned {
        if let PlannedAction::Send {
            packet: Some(OscPacket::Message(message)),
            ..
        } = &event.action
        {
            boxes.insert(message.addr.clone());
            assert_eq!(message.args[0], OscType::Float(468.75));
            let OscType::Int(doubled) = message.args[1] else {
                panic!("{:?}", message.args);
            };
            // The address's pick and the argument's are the same call: they draw alike.
            let part: i32 = message.addr[1..2].parse().unwrap();
            assert_eq!(doubled, (part - 1) * 2, "{}", message.addr);
        }
    }
    assert!(boxes.len() > 1, "{boxes:?}");
    assert!(
        boxes
            .iter()
            .all(|a| ["/1/x", "/2/x", "/3/x", "/4/x"].contains(&a.as_str()))
    );
}

// ---------------------------------------------------------------------------------------------
// Older sets.

fn fixture(path: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path),
    )
    .unwrap()
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-grammar-{name}-{}.ron", std::process::id()))
}

fn load_text(name: &str, text: &str) -> Result<Project, file::FileError> {
    let path = scratch(name);
    std::fs::write(&path, text).unwrap();
    let loaded = file::load(&path);
    let _ = std::fs::remove_file(&path);
    loaded
}

fn replace(text: &str, pairs: &[(&str, &str)]) -> String {
    let mut text = text.to_owned();
    for (from, to) in pairs {
        assert!(text.contains(from), "{from}");
        text = text.replacen(from, to, 1);
    }
    text
}

fn lane_texts(project: &Project) -> Vec<String> {
    project.tracks[0].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .filter_map(|lane| match lane {
            Lane::Message(lane) => Some(lane.text()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_older_set_opens_with_its_number_only_and_scoped_names_quoted() {
    let older = replace(
        &fixture("format-28/message-expressions.ron"),
        &[
            (
                "Relative(\"/{pick(0..48)}/debug/id\")",
                "Relative(\"/{pick(1-2, 5)}/debug/id\")",
            ),
            ("Expr(\"rand(0.2, 0.8)\")", "Expr(\"pick(1/4, 1/8)\")"),
            (
                "Expr(\"pick(intro, \\\"two words\\\")\")",
                "Expr(\"pick( hit.wav , var.wav, 2024-01-05, kick-1, 50%, \\\"x\\\")\")",
            ),
        ],
    );
    let project = load_text("older", &older).unwrap();
    let texts = lane_texts(&project);
    assert_eq!(texts[0], "/{pick(\"1-2\", 5)}/debug/id 1");
    assert_eq!(
        texts[1],
        "/trig/gain {pick(\"1/4\", \"1/8\")} {pick( \"hit.wav\" , \"var.wav\", \"2024-01-05\", kick-1, 50%, \"x\")}"
    );
    // The same text in a set of this format reads as arithmetic.
    let current = older.replacen(
        "version: 28,",
        &format!("version: {},", file::FORMAT_VERSION),
        1,
    );
    let error = load_text("current", &current).unwrap_err().to_string();
    assert!(error.contains("an address can't take 1-2"), "{error}");
}

/// Format 28 had one scope word, `target`, so a name that starts `surface.` was text like any
/// other: a set holding one opens, and still sends it.
#[test]
fn an_older_set_opens_with_a_name_that_starts_surface_quoted() {
    let older = replace(
        &fixture("format-28/message-expressions.ron"),
        &[
            (
                "Relative(\"/{pick(0..48)}/debug/id\")",
                "Relative(\"/{pick(surface.a, b)}/debug/id\")",
            ),
            (
                "Expr(\"rand(0.2, 0.8)\")",
                "Expr(\"pick(surface.wav, kick.wav)\")",
            ),
        ],
    );
    let project = load_text("older-surface", &older).unwrap();
    let texts = lane_texts(&project);
    assert_eq!(texts[0], "/{pick(\"surface.a\", b)}/debug/id 1");
    assert!(
        texts[1].starts_with("/trig/gain {pick(\"surface.wav\", kick.wav)}"),
        "{}",
        texts[1]
    );
}

#[test]
fn an_older_triggers_row_opens_with_its_names_quoted() {
    let older = replace(
        &fixture("format-28/triggers.ron"),
        &[(
            "                                    path: Relative(\"/0/debug/id\"),\n",
            "                                    path: Relative(\"/{pick(1-2, a)}/debug/id\"),\n                                    arguments: [Expr(\"shuffle(1-2, 3-4)\")],\n",
        )],
    );
    let project = load_text("older-row", &older).unwrap();
    let row = project.tracks[0]
        .devices
        .iter()
        .find_map(|device| device.triggers())
        .unwrap()
        .entries[0]
        .block
        .text();
    assert_eq!(
        row,
        "/{pick(\"1-2\", a)}/debug/id {shuffle(\"1-2\", \"3-4\")}"
    );
}

#[test]
fn an_older_expression_that_reads_alike_keeps_its_bytes() {
    for text in [
        "pick(0..48)",
        "pick( intro , \"two words\" )",
        "rand(0.2, 0.8)",
        "pick(kick-1, a/b, 4x4, 50%, -a, x*)",
        "target.opacity",
        "step(0..3, 2..1)",
    ] {
        let older = replace(
            &fixture("format-28/message-expressions.ron"),
            &[(
                "Expr(\"rand(0.2, 0.8)\")",
                &format!("Expr({})", ron_string(text)),
            )],
        );
        let project = load_text("alike", &older).unwrap();
        assert!(
            lane_texts(&project)[1].starts_with(&format!("/trig/gain {{{text}}}")),
            "{text}: {:?}",
            lane_texts(&project)
        );
    }
}

fn ron_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[test]
fn an_address_takes_no_empty_name_and_no_whitespace_of_any_kind() {
    for (text, error) in [
        (
            "/{pick(\"\", a)}/x 1",
            "an address can't take \"\": an address part needs at least one character",
        ),
        (
            "/{step(\"\")} 1",
            "an address can't take \"\": an address part needs at least one character",
        ),
        (
            "/a/{pick(\"a\tb\", c)} 1",
            "an address can't take \"a\tb\": path part cannot contain whitespace",
        ),
        (
            "/a/{pick(\"a\u{3000}b\", c)} 1",
            "an address can't take \"a\u{3000}b\": path part cannot contain whitespace",
        ),
        (
            "/a/{pick(\"a\nb\", c)} 1",
            "an address can't take \"a\nb\": path part cannot contain whitespace",
        ),
    ] {
        assert_eq!(parse_message(text).expect_err(text).0, error, "{text:?}");
    }
    // As an argument the same names are text, sent as typed.
    parse_message("/x {pick(\"\", \"a\tb\")}").unwrap();
}

#[test]
fn brackets_nest_32_deep_and_an_expression_holds_256_operators_at_most() {
    let nested = |depth: usize| {
        format!(
            "{}pick(0..1){}",
            "(".repeat(depth - 1),
            ")".repeat(depth - 1)
        )
    };
    assert_eq!(argument(&nested(32)).gives(), Gives::Int);
    assert_eq!(
        refused(&nested(33), Place::Argument),
        "an expression can nest brackets 32 deep at most"
    );
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(
        refused(&deep, Place::Argument),
        "an expression can nest brackets 32 deep at most"
    );
    let calls = |depth: usize| format!("{}0{}", "pick(".repeat(depth), ", 1)".repeat(depth));
    assert_eq!(argument(&calls(32)).count(), Some(2));
    assert!(refused(&calls(33), Place::Argument).starts_with("an expression can nest brackets"));
    let chain = |operators: usize| format!("pick(0..1){}", " + 1".repeat(operators));
    assert_eq!(
        argument(&chain(256)).reach(),
        Some(Reach::Int {
            low: 256,
            high: 257
        })
    );
    assert_eq!(
        refused(&chain(257), Place::Argument),
        "an expression can hold 256 operators at most"
    );
    assert_eq!(
        refused(&chain(30_000), Place::Argument),
        "an expression can hold 256 operators at most"
    );
    // Unspaced, the run is read once whatever its length.
    let unspaced = format!("pick(0..1){}", "+1".repeat(256));
    assert_eq!(
        argument(&unspaced).reach(),
        Some(Reach::Int {
            low: 256,
            high: 257
        })
    );
    let started = std::time::Instant::now();
    let long = format!("1{}", "+1".repeat(100_000));
    assert_eq!(
        refused(&long, Place::Argument),
        "an expression can hold 256 operators at most"
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_float_past_the_largest_has_no_value_and_info_view_never_shows_inf() {
    assert_eq!(
        refused("rand(1e38, 3e38) * 10", Place::Argument),
        "rand(1e38, 3e38) * 10 has no value: it lies past the largest Float"
    );
    assert_eq!(
        refused("pick(1, rand(1e38, 3e38) * 10)", Place::Argument),
        "rand(1e38, 3e38) * 10 has no value: it lies past the largest Float"
    );
    // One that can reach past it sometimes says only that it is a Float.
    assert_eq!(
        argument("rand(1e38, 3e38) * 2").reach(),
        Some(Reach::AnyFloat)
    );
    assert_eq!(
        argument("rand(1e37, 3e37) * 2").reach(),
        Some(Reach::Float {
            low: 2e37,
            high: 6e37
        })
    );
}

#[test]
fn a_refusal_offers_a_spelling_that_works() {
    for (text, error) in [
        (
            "-pick(0..3)",
            "a minus goes between two values; to negate, write 0 - pick(0..3)",
        ),
        (
            "- pick(0..3)",
            "a minus goes between two values; to negate, write 0 - pick(0..3)",
        ),
        (
            "-(1 + pick(0..3))",
            "a minus goes between two values; to negate, write 0 - (1 + pick(0..3))",
        ),
        (
            "pick((0..3))",
            "a range takes no brackets: write 0..3 without them",
        ),
        (
            "pick((0..3), 4)",
            "a range takes no brackets: write 0..3 without them",
        ),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
    // Each offered spelling reads.
    argument("0 - pick(0..3)");
    argument("pick(0..3, 4)");
    parse_message("/x hit.n").unwrap();
    // A sign on a number and a hyphen in a name stay as they were.
    assert_eq!(one("3 - -4"), OscArgument::Int(7));
    assert_eq!(argument("pick(-a, b)").gives(), Gives::String);
}
