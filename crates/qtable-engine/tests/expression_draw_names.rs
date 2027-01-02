//! Draw names (decided 2026-12-16, built 2026-12-22): a call that draws may end with `; name`,
//! which keys its draw on the name in place of its spelling. Calls that share a name share one
//! draw, each mapping it onto its own values; calls spelled alike with different names draw
//! apart. The scope stays the clip's: the set's seed, the voice, the beat and the name.
use qtable_engine::file;
use qtable_engine::model::*;
use std::collections::BTreeSet;
use std::path::Path;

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

/// What two argument expressions send side by side over a run of draws.
fn pairs(a: &str, b: &str, count: u64) -> Vec<(OscArgument, OscArgument)> {
    let (a, b) = (argument(a), argument(b));
    draws(count)
        .map(|draw| (a.evaluate(&draw).unwrap(), b.evaluate(&draw).unwrap()))
        .collect()
}

fn int(value: &OscArgument) -> i32 {
    match value {
        OscArgument::Int(value) => *value,
        other => panic!("{other:?} isn't an Int"),
    }
}

fn float(value: &OscArgument) -> f32 {
    match value {
        OscArgument::Float(value) => *value,
        other => panic!("{other:?} isn't a Float"),
    }
}

#[test]
fn calls_that_share_a_name_share_one_draw_each_over_its_own_values() {
    let colours = ["red", "green", "blue", "white"];
    let paired = pairs("pick(0..3; a)", "pick(red, green, blue, white; a)", 400);
    for (index, colour) in &paired {
        assert_eq!(
            *colour,
            OscArgument::String(colours[int(index) as usize].into())
        );
    }
    assert_eq!(
        paired.iter().map(|(i, _)| int(i)).collect::<BTreeSet<_>>(),
        (0..=3).collect()
    );
    // Two rands rise and fall together.
    for (low, high) in pairs("rand(0, 1.0; a)", "rand(100, 200.0; a)", 400) {
        let (low, high) = (float(&low), float(&high));
        assert!((high - (100.0 + 100.0 * low)).abs() < 0.01, "{low} {high}");
    }
    // A shuffle's order is shared too.
    for (index, letter) in pairs("shuffle(0..3; s)", "shuffle(a, b, c, d; s)", 400) {
        assert_eq!(
            letter,
            OscArgument::String(["a", "b", "c", "d"][int(&index) as usize].into())
        );
    }
    // Inside arithmetic and in an address.
    for (index, shifted) in pairs("pick(0..3; a)", "pick(0..3; a) * 10 + 1", 200) {
        assert_eq!(int(&shifted), int(&index) * 10 + 1);
    }
    let (part, index) = (address("pick(0..3; a)"), argument("pick(10..13; a)"));
    for draw in draws(200) {
        let mut text = String::new();
        part.write_to(&mut text, &draw, &qtable_engine::model::no_references);
        assert_eq!(
            text.parse::<i32>().unwrap() + 10,
            int(&index.evaluate(&draw).unwrap())
        );
    }
}

#[test]
fn calls_spelled_alike_with_different_names_draw_apart() {
    let apart = pairs("pick(0..48; x)", "pick(0..48; y)", 400);
    assert!(apart.iter().filter(|(x, y)| x != y).count() > 300);
    // The name keys the draw in place of the spelling: a named call draws apart from the call
    // without it, and alike however it is spaced.
    let unnamed = pairs("pick(0..48; x)", "pick(0..48)", 400);
    assert!(unnamed.iter().filter(|(x, y)| x != y).count() > 300);
    for (a, b) in pairs("pick(0..48; x)", "pick( 0..48 ;x )", 200) {
        assert_eq!(a, b);
    }
    // A true twin draws from the session's seed as well, so shares no draw with the plain call.
    let fresh = pairs("pick(0..48; x)", "truepick(0..48; x)", 400);
    assert!(fresh.iter().filter(|(x, y)| x != y).count() > 300);
}

#[test]
fn a_name_links_hits_on_one_beat_of_one_clip_only() {
    let (a, b) = (argument("pick(0..999; a)"), argument("pick(0..999; a)"));
    let at = |voice: u64, beat: u64| Draw {
        seed: 99,
        session: 5,
        voice,
        beat: BeatTime(beat),
        tie: 0,
        count: 0,
        time: Default::default(),
        row: Default::default(),
    };
    assert_eq!(a.evaluate(&at(1, 480)), b.evaluate(&at(1, 480)));
    // Another clip (its voice) or another beat draws anew.
    assert_ne!(a.evaluate(&at(1, 480)), b.evaluate(&at(2, 480)));
    assert_ne!(a.evaluate(&at(1, 480)), b.evaluate(&at(1, 960)));
}

#[test]
fn a_draw_name_ends_a_drawing_call_and_is_one_word() {
    assert_eq!(argument("pick(0..48; box)").draw_name(), Some("box"));
    assert_eq!(argument("pick(\"a;b\", c; n_2)").draw_name(), Some("n_2"));
    assert_eq!(argument("pick(0..48)").draw_name(), None);
    // Only the call an expression is says its name: one inside arithmetic is said by its reach.
    assert_eq!(argument("pick(0..3; a) + 1").draw_name(), None);
    assert_eq!(
        argument("pick(0..3; a)").summary(),
        Summary::Pick { count: 4 }
    );
    for (text, error) in [
        (
            "step(0..3; a)",
            "step draws nothing, so it takes no draw name",
        ),
        (
            "min(1, 2; a)",
            "min draws nothing, so it takes no draw name",
        ),
        (
            "1 + 2; a",
            "a draw name ends the call that draws, inside its brackets: pick(0..48; box)",
        ),
        (
            "pick(0..3); a",
            "a draw name ends the call that draws, inside its brackets: pick(0..48; box)",
        ),
        (
            "pick(0..3; )",
            "a draw name follows the ;, as in pick(0..48; box)",
        ),
        (
            "pick(0..3; a b)",
            "a b isn't a draw name: one word of letters, digits and _, as in pick(0..48; box)",
        ),
        (
            "rand(0, 1; a-b)",
            "a-b isn't a draw name: one word of letters, digits and _, as in rand(0, 1.0; box)",
        ),
        (
            "pick(0..3; a; b)",
            "a; b isn't a draw name: one word of letters, digits and _, as in pick(0..48; box)",
        ),
        ("pick(; a)", "pick takes a set: pick(0..48)"),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
    // A quoted name keeps its `;`, and a `;` no longer sits inside a bare name.
    assert_eq!(
        argument("pick(\"a;b\")").evaluate(&Draw::default()),
        Some(OscArgument::String("a;b".into()))
    );
    assert_eq!(
        refused("pick(a;b, c)", Place::Argument),
        "a ; ends the items, before a draw name; quote a name that holds one: \"a;b\""
    );
}

fn fixture(path: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path),
    )
    .unwrap()
}

#[test]
fn an_older_set_opens_with_a_semicolon_in_a_bare_name_quoted() {
    let fixture = fixture("format-28/message-expressions.ron");
    let from = "Expr(\"rand(0.2, 0.8)\")";
    assert!(fixture.contains(from));
    let older = fixture.replacen(from, "Expr(\"pick(a;b, c)\")", 1);
    let path = std::env::temp_dir().join(format!("qtable-draw-names-{}.ron", std::process::id()));
    std::fs::write(&path, &older).unwrap();
    let loaded = file::load(&path);
    let _ = std::fs::remove_file(&path);
    let project = loaded.unwrap();
    let texts: Vec<String> = project.tracks[0].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .filter_map(|lane| match lane {
            Lane::Message(lane) => Some(lane.text()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|text| text.contains("{pick(\"a;b\", c)}")),
        "{texts:?}"
    );
}
