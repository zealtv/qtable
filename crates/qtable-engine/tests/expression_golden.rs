//! The golden table of every expression form the language shipped with before it gained
//! operators (captured 2026-12-21, before the grammar was widened): each form's type, draw key,
//! summary and the values a fixed run of draws gives it, in an argument and in an address, alone
//! and inside whole messages. The widened grammar must read every one of them exactly as the
//! one-call parser did, so a set made before it sends what it sent. The refusals are kept beside
//! it in their own table, whose changes a grammar build makes on purpose and says why.
//!
//! Run with `QTABLE_BLESS=1` to write the tables again; a change to the accepted table is a change
//! to what shipped sets send.
use qtable_engine::model::*;
use std::fmt::Write as _;
use std::path::PathBuf;

fn table(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/expressions")
        .join(name)
}

/// Every shipped form, as typed between its braces, for each place it may stand.
const ARGUMENTS: &[&str] = &[
    // pick: ranges, lists, signs, Floats, names and quotes.
    "pick(0..48)",
    "pick( 0..48 )",
    "pick (0..48)",
    " pick(0..48) ",
    "pick(0 .. 48)",
    "pick(48..0)",
    "pick(0..47, 48)",
    "pick(0..7, 12, 20..23)",
    "pick(5..5)",
    "pick(1)",
    "pick(-1, 0, 1)",
    "pick(+1, 2)",
    "pick(-3..3)",
    "pick(+1..+4)",
    "pick(-2147483648..2147483647)",
    "pick(0..2147483647)",
    "pick(0.25, 0.5, 1)",
    "pick(.5, 5., 1e3)",
    "pick(-0.25, 2)",
    "pick(1.0)",
    "pick(0..3, 2.5)",
    "pick(1e-3, 2E2, -1.5e+1)",
    "pick(intro, verse)",
    "pick(intro, verse, chorus)",
    "pick(a)",
    "pick(intro, \"two words\")",
    "pick(\"1\", a)",
    "pick(\"1/4\", \"1/8\")",
    "pick(\"true\", \"false\")",
    "pick(\"target.opacity\", b)",
    "pick(\"hit.wav\", b)",
    "pick(\"a\\\"b\", \"a\\\\b\")",
    "pick(\"\", x)",
    "pick(\"a,b\", \"c)d\")",
    "pick(kick-1, a/b)",
    "pick(4x4, 1-a, 50%)",
    "pick(-a, b)",
    "pick(n, s, e, w)",
    "pick(file.wav, take.2)",
    "pick(a^b, c==d, e=f)",
    // Quoted as an older set opens: from draw names on, `;` ends a call's items.
    "pick(\"a;b\", c)",
    "pick(x*, *y, a+b)",
    "pick(_, __a, A, Z9)",
    "pick(é, ü)",
    "pick(nan, inf, NaN)",
    "pick(1.2.3, x)",
    // shuffle
    "shuffle(0..48)",
    "shuffle(a, b, c, d)",
    "shuffle(0..1023)",
    "shuffle(1, 2)",
    "shuffle(7)",
    "shuffle(0.5, 1.5, 2)",
    "shuffle(3..0, 7)",
    // step
    "step(1..8)",
    "step(48..0)",
    "step(0..3, 2..1)",
    "step(0, 4, 8, 12)",
    "step(1, 1, 2)",
    "step(a, b, a)",
    "step(0..5000)",
    "step(0.5, 1)",
    // rand
    "rand(0.2, 0.8)",
    "rand(0.8, 0.2)",
    "rand(0, 127)",
    "rand(5, 1)",
    "rand(-1, 1)",
    "rand(0, 1.0)",
    "rand(1e-3, 2)",
    "rand(-0.5, -0.25)",
    "rand( 0 , 10 )",
    "rand(3, 3)",
    "rand(-2147483648, 2147483647)",
    "rand(+2, -2)",
    // true twins
    "truepick(0..48)",
    "truepick(a, b)",
    "trueshuffle(0..3)",
    "truerand(0.2, 0.8)",
    "truerand(0, 9)",
    // references
    "surface.opacity",
    "target.opacity",
    " surface.opacity ",
    "surface.pos.y",
    "target.pos.y",
    "surface.gain-2",
    "surface.a_b",
    "target.x-1.y",
    "surface.f1",
];

const ADDRESSES: &[&str] = &[
    "pick(0..48)",
    "pick( 0..48 )",
    "pick(48..0)",
    "pick(1..4)",
    "pick(a, b)",
    "pick(0..7, all)",
    "pick(true, false)",
    "pick(kick-1, a_b)",
    "pick(4x4, 1-a)",
    // Quoted as an older set opens: from draw names on, `;` ends a call's items.
    "pick(\"a;b\", c)",
    "pick(x.y, z)",
    "pick(0..2147483647)",
    "shuffle(0..3)",
    "shuffle(a, b, 2)",
    "step(48..0)",
    "step(1, 1, all)",
    "rand(0, 10)",
    "rand(10, 0)",
    "rand(0, 0)",
    "truepick(0..48)",
    "trueshuffle(a, b, c)",
    "truerand(1, 4)",
];

/// Whole messages, so where each expression sits and how the message reads it is kept too.
const MESSAGES: &[&str] = &[
    "/{pick(0..48)}/debug/id",
    "/box{pick(1..4)}/in",
    "/{pick(a, b)}/{pick(1..4)}/go",
    "/{pick(0..48)}/opacity 0.5",
    "/{pick(0..48)}/feedback 100",
    "/trig/gain {rand(0.2, 0.8)}",
    "/x {pick(0..3)} {pick(0..3)} {pick( 0..3 )}",
    "/cue/go {step(1..8)}",
    "abs /log cue {step(1..8)}",
    "/preset/load {shuffle(intro, verse, chorus)}",
    "/a \"{pick(a, b)}\" {pick(a, b)}",
    "/{pick(0..3)}/x {pick(0..3)}",
    "/event 0.0 {surface.opacity} 3000",
    "/x 1/4 kick-1 {pick(1, 2)}",
    "/{ pick(a, b) }/c",
];

/// Texts every build so far refuses, with what it says.
const REFUSED_ARGUMENTS: &[&str] = &[
    "pik(1, 2)",
    // A `;` ends a call's items before its draw name (2026-12-22); an older set's is quoted.
    "pick(a;b, c)",
    "pick()",
    "pick(1, , 2)",
    "rand(1)",
    "rand(1, 2, 3)",
    "rand(a, 2)",
    "rand(0..2, 4)",
    "rand(0.5, 0.5)",
    "pick(1, 1)",
    "pick(3..0, 2)",
    "pick(0..3, 5..2)",
    "pick(a, b, a)",
    "pick(2, 2.0)",
    "pick(0.5, 0.50)",
    "shuffle(0..1024)",
    "pick(1, a)",
    "pick(0.5, a)",
    "box",
    "0..48",
    "a, b",
    "(0, 1)",
    "pick(0..48",
    "pick(a b)",
    "pick(1) 2",
    "pick(0..3) + 1",
    "pick(1.5..3)",
    "pick(true, false)",
    "pick(3000000000)",
    "pick(a..b)",
    "pick(1..2..3)",
    "pick(\"a)",
    "pick(\"a\"b)",
    "pick(\"a\\n\")",
    "pick(a(b)",
    "pick(a{b)",
    "pick(1e40)",
    "pick(0, target.opacity)",
    "pick(0, surface.opacity)",
    "target.opacity; a",
    "surface.opacity(1)",
    "surface.opacity, 1",
    "surface.opacity 2",
    "surface.opacity + 1",
    "surface.opacity+1",
    "surface.opacity*2",
    "surface.",
    "surface.a.b.c",
    "surface..y",
    "surface.Opacity",
    "Surface.opacity",
    "surface. opacity",
    "surface .opacity",
    "surface.pos .y",
    "surface.device_on",
    "surface.op*city",
    "surface.pos[1]",
    "surface",
    "target(1)",
    "",
    "5",
    "intro",
    "1+2",
    "{pick(0..3)}",
];

const REFUSED_ADDRESSES: &[&str] = &[
    "pick(a;b, c)",
    "pick(0.5, 1)",
    "pick(-1, 1)",
    "pick(-4..4)",
    "rand(-1, 4)",
    "pick(0..-1)",
    "rand(0, 1.5)",
    "pick(\"a\", b)",
    "pick(a#b, c)",
    "pick(a*b, c)",
    "surface.opacity",
    "pick(target.box, b)",
];

/// A fixed run of draws that moves every part of the key: seed, session, voice, beat, tie and
/// the lane's count.
fn draws() -> Vec<Draw> {
    (0..16u64)
        .map(|i| Draw {
            seed: 42 + i % 3,
            session: 0x5eed + i / 8,
            voice: i % 4,
            beat: BeatTime(i * 7919),
            tie: i % 2,
            count: i,
            time: Default::default(),
            row: Default::default(),
        })
        .collect()
}

fn argument_text(value: &OscArgument) -> String {
    match value {
        OscArgument::Int(v) => format!("i{v}"),
        OscArgument::Float(v) => format!("f{v:?}#{:08x}", v.to_bits()),
        OscArgument::String(v) => format!("s{v:?}"),
        OscArgument::Bool(v) => format!("b{v}"),
        OscArgument::Colour(v) => format!("r{v}"),
    }
}

fn describe(expression: &Expression, place: Place) -> String {
    let mut out = format!(
        "gives={:?} field={:?} key={:016x} count={:?} counts={} fresh={} shuffle={} reference={:?} summary={:?}",
        expression.gives(),
        expression.field_type(),
        expression.key(),
        expression.count(),
        expression.counts_hits(),
        expression.is_fresh(),
        expression.is_shuffle(),
        expression.reference().map(Reference::text),
        expression.summary(),
    );
    out.push_str("\n    ");
    for draw in draws() {
        match place {
            Place::Argument => match expression.evaluate(&draw) {
                Some(value) => out.push_str(&argument_text(&value)),
                None => out.push('-'),
            },
            Place::Address => {
                let mut text = String::new();
                expression
                    .write_to(&mut text, &draw, &no_references)
                    .expect("what draws alone always has a value");
                write!(out, "{text:?}").unwrap();
            }
        }
        out.push(' ');
    }
    out
}

fn accepted() -> String {
    let mut out = String::new();
    for (place, texts) in [(Place::Argument, ARGUMENTS), (Place::Address, ADDRESSES)] {
        for text in texts {
            let expression = Expression::parse(text, place)
                .unwrap_or_else(|e| panic!("{place:?} {text:?} is refused: {e}"));
            writeln!(
                out,
                "{place:?} {text:?}\n    {}",
                describe(&expression, place)
            )
            .unwrap();
        }
    }
    for text in MESSAGES {
        let (path, arguments) =
            parse_message(text).unwrap_or_else(|e| panic!("{text:?} is refused: {e}"));
        writeln!(out, "Message {text:?} constant={}", path.is_constant()).unwrap();
        for expression in path.expressions() {
            writeln!(
                out,
                "    path {:?} key={:016x}",
                expression.text(),
                expression.key()
            )
            .unwrap();
        }
        for argument in &arguments {
            writeln!(
                out,
                "    argument {:?} {:?}",
                argument.text(),
                argument.field_type()
            )
            .unwrap();
        }
        writeln!(out, "    text {:?}", message_text(&path, &arguments)).unwrap();
        for draw in draws() {
            let address = path.evaluate(&draw, &no_references).unwrap();
            let values: Vec<String> = arguments
                .iter()
                .map(|argument| {
                    argument
                        .evaluate(&draw, &no_references)
                        .map_or("-".into(), |value| argument_text(&value))
                })
                .collect();
            writeln!(out, "    {:?} {}", address.text(), values.join(" ")).unwrap();
        }
    }
    out
}

fn refused() -> String {
    let mut out = String::new();
    for (place, texts) in [
        (Place::Argument, REFUSED_ARGUMENTS),
        (Place::Address, REFUSED_ADDRESSES),
    ] {
        for text in texts {
            match Expression::parse(text, place) {
                Ok(_) => writeln!(out, "{place:?} {text:?}\n    accepted").unwrap(),
                Err(error) => writeln!(out, "{place:?} {text:?}\n    {}", error.0).unwrap(),
            }
        }
    }
    out
}

fn check(name: &str, actual: &str) {
    let path = table(name);
    if std::env::var_os("QTABLE_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run with QTABLE_BLESS=1", path.display()));
    if expected != actual {
        let first = expected
            .lines()
            .zip(actual.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(expected.lines().count().min(actual.lines().count()));
        let context = |text: &str| -> String {
            text.lines()
                .skip(first.saturating_sub(2))
                .take(5)
                .collect::<Vec<_>>()
                .join("\n")
        };
        panic!(
            "{name} differs from line {}:\n--- kept\n{}\n--- now\n{}",
            first + 1,
            context(&expected),
            context(actual)
        );
    }
}

#[test]
fn every_shipped_expression_reads_types_keys_and_draws_as_it_shipped() {
    check("shipped.txt", &accepted());
}

#[test]
fn the_refusals_read_as_kept() {
    check("refused.txt", &refused());
}
