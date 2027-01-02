//! `chance(percent)` (decided 2026-12-21, built 2026-12-22): a Bool, `true` that often, the
//! percentage held between 0 and 100 and counting as 1 or 0 in arithmetic. It draws as `pick`
//! does, keyed on its spelling, so the same spelling on one beat of one clip gives one answer.
//! Every function that draws has a `true` form, made by the prefix, as a rule.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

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
        voice: 1,
        beat: BeatTime(i * 480),
        tie: 0,
        count: i,
        time: Default::default(),
        row: Default::default(),
    })
}

fn bool(value: Option<OscArgument>) -> bool {
    match value {
        Some(OscArgument::Bool(value)) => value,
        other => panic!("{other:?} isn't a Bool"),
    }
}

/// How often `text` is true over `count` beats.
fn rate(text: &str, count: u64) -> f64 {
    let expression = argument(text);
    let trues = draws(count)
        .filter(|draw| bool(expression.evaluate(draw)))
        .count();
    trues as f64 / count as f64
}

#[test]
fn a_chance_is_true_about_as_often_as_its_percentage() {
    for (text, expected) in [
        ("chance(25)", 0.25),
        ("chance(12.5)", 0.125),
        ("chance(90)", 0.9),
        ("chance(1)", 0.01),
        ("chance(50 / 2)", 0.25),
    ] {
        let rate = rate(text, 20_000);
        assert!((rate - expected).abs() < 0.012, "{text}: {rate}");
    }
    // Held between 0 and 100: 0 and below never, 100 and above always.
    for (text, expected) in [
        ("chance(0)", 0.0),
        ("chance(-10)", 0.0),
        ("chance(100)", 1.0),
        ("chance(150)", 1.0),
    ] {
        assert_eq!(rate(text, 2_000), expected, "{text}");
    }
    // A Bool counts as 1: true about one send in a hundred.
    assert!(rate("chance(true)", 20_000) < 0.02);
    let chance = argument("chance(25)");
    assert_eq!(chance.gives(), Gives::Bool);
    assert_eq!(chance.field_type(), Some(FieldType::Bool));
    assert_eq!(chance.summary(), Summary::Chance { percent: 25.0 });
    assert_eq!(
        argument("chance(150)").summary(),
        Summary::Chance { percent: 100.0 }
    );
}

#[test]
fn a_chance_counts_as_1_or_0_in_arithmetic() {
    let (chance, velocity) = (argument("chance(25)"), argument("chance(25) * 127"));
    assert_eq!(velocity.gives(), Gives::Int);
    assert_eq!(velocity.reach(), Some(Reach::Int { low: 0, high: 127 }));
    for draw in draws(400) {
        let expected = if bool(chance.evaluate(&draw)) { 127 } else { 0 };
        assert_eq!(velocity.evaluate(&draw), Some(OscArgument::Int(expected)));
    }
    // One spelling twice is one draw.
    let twice = argument("chance(50) + chance(50)");
    for draw in draws(200) {
        let sent = twice.evaluate(&draw);
        assert!(matches!(sent, Some(OscArgument::Int(0 | 2))), "{sent:?}");
    }
    // What a chance can't change, its reach says.
    assert_eq!(
        argument("chance(0) + 1").reach(),
        Some(Reach::Int { low: 1, high: 1 })
    );
    assert_eq!(
        argument("chance(100) * 5").reach(),
        Some(Reach::Int { low: 5, high: 5 })
    );
    // In an address it writes true or false, or its number in arithmetic.
    let (word, number) = (address("chance(50)"), address("chance(50) * 3"));
    let mut seen = BTreeMap::new();
    for draw in draws(200) {
        let (mut a, mut b) = (String::new(), String::new());
        word.write_to(&mut a, &draw, &qtable_engine::model::no_references);
        number.write_to(&mut b, &draw, &qtable_engine::model::no_references);
        assert_eq!(b, if a == "true" { "3" } else { "0" }, "{a}");
        *seen.entry(a).or_insert(0) += 1;
    }
    assert_eq!(seen.keys().collect::<Vec<_>>(), ["false", "true"]);
}

#[test]
fn a_percentage_may_be_worked_out_at_each_send() {
    // The percentage shares its draw with a pick by name, so each send shows which it took.
    let (chance, pick) = (
        argument("chance(pick(0, 100; p))"),
        argument("pick(0, 100; p)"),
    );
    assert_eq!(chance.summary(), Summary::Worked(Reach::Bool));
    let mut both = 0;
    for draw in draws(400) {
        let always = pick.evaluate(&draw) == Some(OscArgument::Int(100));
        assert_eq!(bool(chance.evaluate(&draw)), always);
        both += usize::from(always);
    }
    assert!((100..300).contains(&both), "{both}");
    // A percentage with no value at a send sends nothing; an address refuses it when typed.
    let none = argument("chance(1 / pick(0, 1))");
    assert!(draws(100).any(|draw| none.evaluate(&draw).is_none()));
    assert_eq!(
        refused("chance(sqrt(pick(-1, 1)))", Place::Address),
        "an address needs a value at every send, and chance(sqrt(pick(-1, 1))) may have none"
    );
}

#[test]
fn chances_sharing_a_draw_name_nest_and_other_names_draw_apart() {
    let (quarter, half) = (argument("chance(25; a)"), argument("chance(50; a)"));
    let other = argument("chance(25; b)");
    let mut apart = 0;
    for draw in draws(2_000) {
        let q = bool(quarter.evaluate(&draw));
        assert!(!q || bool(half.evaluate(&draw)));
        apart += usize::from(q != bool(other.evaluate(&draw)));
    }
    assert!(apart > 400, "{apart}");
    assert_eq!(quarter.draw_name(), Some("a"));
}

#[test]
fn every_function_that_draws_has_a_true_form_by_the_prefix() {
    for text in [
        "truepick(0..3)",
        "trueshuffle(0..3)",
        "truerand(0, 1.0)",
        "truechance(25)",
    ] {
        assert!(argument(text).is_fresh(), "{text}");
    }
    assert!(!argument("chance(25)").is_fresh());
    // A true chance mixes in the session's seed: two engine starts differ.
    let fresh = argument("truechance(50)");
    let session = |session: u64| -> Vec<bool> {
        draws(200)
            .map(|draw| bool(fresh.evaluate(&Draw { session, ..draw })))
            .collect()
    };
    assert_eq!(session(1), session(1));
    assert_ne!(session(1), session(2));
    // What draws nothing has no true form.
    assert_eq!(
        refused("truestep(0..3)", Place::Argument),
        "step draws nothing, so it has no true form"
    );
    assert_eq!(
        refused("truemin(1, 2)", Place::Argument),
        "min draws nothing, so it has no true form"
    );
    assert!(refused("truefoo(1)", Place::Argument).starts_with("no function 'truefoo': "));
    let list = refused("chanse(25)", Place::Argument);
    assert!(
        list.contains(", chance, ") && list.ends_with(", truechance"),
        "{list}"
    );
}

#[test]
fn a_chance_takes_one_number() {
    let usage = "chance takes one number, a percentage: chance(25)";
    for text in [
        "chance()",
        "chance(25, 50)",
        "chance(a)",
        "chance(\"25\")",
        "chance(0..3)",
    ] {
        assert_eq!(refused(text, Place::Argument), usage, "{text}");
    }
    assert_eq!(
        refused("truechance(a)", Place::Argument),
        "truechance takes one number, a percentage: truechance(25)"
    );
    assert_eq!(
        refused("chance(1 / 0)", Place::Argument),
        "1 / 0 has no value"
    );
    assert_eq!(
        refused("chance(25;)", Place::Argument),
        "a draw name follows the ;, as in chance(25; box)"
    );
}

// ---------------------------------------------------------------------------------------------
// Through the planner.

fn key(k: &str) -> MessageKey {
    MessageKey(k.into())
}

/// A looping one-beat clip with the lanes `lanes` (key, text) and the hits `hits` (key,
/// sixteenth), routed to an output under `/out`.
fn beat_loop(lanes: &[(&str, &str)], hits: &[(&str, u64)]) -> Project {
    let mut clip = Clip::new(
        ClipId(7),
        "Chance",
        BeatTime::from_beats(1).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes = lanes
        .iter()
        .map(|(k, text)| {
            Lane::Message(
                MessageLane::parse(key(k), text).unwrap_or_else(|e| panic!("{text}: {e}")),
            )
        })
        .collect();
    clip.events = hits
        .iter()
        .map(|(k, sixteenth)| Event {
            position: BeatTime(BeatTime::from_beats(1).unwrap().ticks() * sixteenth / 4),
            definition: HitRef::Message(key(k)),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    let mut track = Track::new(TRACK, "Track", 1).with_path("/track");
    track.route = Route::single(OUT);
    track.slots[0].clip = Some(clip);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000).with_path("/out")],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        random_seed: 1234,
        ..Project::default()
    }
}

/// A minute of planned sends (about 120 beats at the default tempo), as when and what each
/// address sent, by address.
fn a_minute_of(project: Project) -> BTreeMap<String, Vec<(Instant, bool)>> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(60)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let plan: Vec<DueEvent> = planner.plan(&clock, start);
    let mut sent: BTreeMap<String, Vec<(Instant, bool)>> = BTreeMap::new();
    for event in &plan {
        if let PlannedAction::Send {
            packet: Some(OscPacket::Message(message)),
            ..
        } = &event.action
        {
            let [OscType::Bool(value)] = message.args[..] else {
                panic!("{message:?} sends no one Bool");
            };
            sent.entry(message.addr.clone())
                .or_default()
                .push((event.at, value));
        }
    }
    sent
}

#[test]
fn a_lane_of_chance_strobes_about_as_often_as_its_percentage() {
    let project = beat_loop(
        &[("m1", "/strobe {chance(25)}")],
        &[("m1", 0), ("m1", 1), ("m1", 2), ("m1", 3)],
    );
    let sent = &a_minute_of(project)["/out/track/strobe"];
    assert!(sent.len() >= 400, "{}", sent.len());
    let trues = sent.iter().filter(|(_, value)| *value).count();
    let rate = trues as f64 / sent.len() as f64;
    assert!((0.18..0.32).contains(&rate), "{trues} of {}", sent.len());
}

#[test]
fn the_same_spelling_on_one_beat_gives_one_answer_and_another_draws_apart() {
    let project = beat_loop(
        &[
            ("m1", "/a {chance(50)}"),
            ("m2", "/b {chance( 50 )}"),
            ("m3", "/c {chance(50.0)}"),
            ("m4", "/d {chance(50)}"),
        ],
        &[("m1", 0), ("m2", 0), ("m3", 0), ("m4", 1)],
    );
    let sent = a_minute_of(project);
    let values =
        |address: &str| -> Vec<bool> { sent[address].iter().map(|(_, value)| *value).collect() };
    let (a, b, c, d) = (
        values("/out/track/a"),
        values("/out/track/b"),
        values("/out/track/c"),
        values("/out/track/d"),
    );
    assert!(a.len() >= 100, "{}", a.len());
    // Spaces aside, one spelling on one beat is one draw.
    assert_eq!(a, b);
    // Another spelling, or the same a sixteenth later, draws apart: about half agree.
    let n = a.len().min(c.len()).min(d.len());
    let agree = |x: &[bool], y: &[bool]| x[..n].iter().zip(&y[..n]).filter(|(x, y)| x == y).count();
    for (what, other) in [("another spelling", &c), ("another beat", &d)] {
        let agree = agree(&a, other);
        assert!(agree < n * 3 / 4, "{what}: {agree} of {n}");
    }
    // Each beat draws afresh.
    assert!(a.iter().filter(|value| **value).count() > n / 4);
    assert!(a.iter().filter(|value| !**value).count() > n / 4);
}
