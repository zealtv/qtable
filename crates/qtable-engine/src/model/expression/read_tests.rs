//! A Surface value inside an expression (built 2026-12-22): what each operator, function and set
//! makes of each type it may have, what an address takes, and how its calls draw.
use super::grammar::Reader;
use super::*;

use FieldType::{Bool, Float, Int, String as Text};

fn argument(text: &str) -> Expression {
    Expression::parse(text, Place::Argument).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn address(text: &str) -> Expression {
    Expression::parse(text, Place::Address).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn f(value: f32) -> OscArgument {
    OscArgument::Float(value)
}

fn i(value: i32) -> OscArgument {
    OscArgument::Int(value)
}

fn b(value: bool) -> OscArgument {
    OscArgument::Bool(value)
}

fn s(value: &str) -> OscArgument {
    OscArgument::String(value.into())
}

fn type_of(value: &OscArgument) -> FieldType {
    match value {
        OscArgument::Int(_) => Int,
        OscArgument::Float(_) => Float,
        OscArgument::Bool(_) => Bool,
        OscArgument::String(_) => Text,
        OscArgument::Colour(_) => FieldType::Colour,
    }
}

/// What `expression` sends at `draw` with its reads, in order, holding `values`.
fn sent_at(expression: &Expression, draw: &Draw, values: &[OscArgument]) -> Option<OscArgument> {
    expression.evaluate_with(draw, &|reference| {
        let at = expression
            .references()
            .iter()
            .position(|read| read == reference)?;
        Some(ReadValue {
            ty: type_of(&values[at]),
            value: Some(values[at].clone()),
        })
    })
}

#[test]
fn each_operator_and_function_types_and_sends_by_what_it_reads() {
    // The text, the value read, and what it sends or why it is refused on a track of that type.
    let text_refused = "text can't take part in arithmetic: surface.a";
    for (text, read, sends) in [
        ("surface.a * 2", i(3), Ok(i(6))),
        ("surface.a * 2", f(0.25), Ok(f(0.5))),
        ("surface.a * 2", b(true), Ok(i(2))),
        ("surface.a * 2", s("add"), Err(text_refused)),
        ("2 - surface.a", i(3), Ok(i(-1))),
        ("surface.a / 2", i(3), Ok(f(1.5))),
        ("surface.a / 2", b(true), Ok(f(0.5))),
        ("surface.a % 8", i(-1), Ok(i(7))),
        ("surface.a % 8", f(9.5), Ok(f(1.5))),
        ("surface.a + hit.n", i(2), Ok(i(2))),
        ("(surface.a + 1) * 2", f(0.5), Ok(f(3.0))),
        ("min(surface.a, 1)", i(3), Ok(i(1))),
        // A Float as the read is one, though the smaller is the 1.
        ("min(surface.a, 1)", f(3.0), Ok(f(1.0))),
        ("max(0, surface.a)", b(true), Ok(i(1))),
        ("clamp(surface.a, 0, 10)", i(20), Ok(i(10))),
        ("clamp(surface.a, 0, 10)", f(20.0), Ok(f(10.0))),
        ("abs(surface.a)", i(-3), Ok(i(3))),
        ("abs(surface.a)", f(-0.5), Ok(f(0.5))),
        ("round(surface.a)", f(2.6), Ok(i(3))),
        ("round(surface.a)", b(true), Ok(i(1))),
        ("float(surface.a)", i(3), Ok(f(3.0))),
        ("sign(surface.a)", f(-0.5), Ok(i(-1))),
        ("scale(surface.a, 0, 1, 0, 127)", b(true), Ok(f(127.0))),
        ("mix(0, 10, surface.a)", f(0.5), Ok(f(5.0))),
        (
            "round(surface.a)",
            s("add"),
            Err("round takes numbers, and surface.a is text"),
        ),
        ("chance(surface.a * 100)", f(1.0), Ok(b(true))),
        ("chance(surface.a * 100)", i(0), Ok(b(false))),
        ("pick(surface.a)", i(3), Ok(i(3))),
        ("pick(surface.a)", f(0.5), Ok(f(0.5))),
        ("pick(surface.a)", b(true), Ok(b(true))),
        ("pick(surface.a)", s("add"), Ok(s("add"))),
        ("pick(surface.a) * 2", b(true), Ok(i(2))),
        ("step(0, surface.a)", i(3), Ok(i(0))),
        // The set is a Float where the read is one, though the send takes its 0.
        ("step(0, surface.a)", f(0.5), Ok(f(0.0))),
        ("step(0.5, surface.a)", i(3), Ok(f(0.5))),
        ("step(add, surface.a)", s("screen"), Ok(s("add"))),
        (
            "step(0, surface.a)",
            b(true),
            Err("step from one type of value in an argument"),
        ),
        (
            "step(0, surface.a)",
            s("add"),
            Err("step from one type of value in an argument"),
        ),
        (
            "step(add, surface.a)",
            i(1),
            Err("step from one type of value in an argument"),
        ),
        // Bounds that come out equal give that number (decided 2026-12-22).
        ("rand(0, surface.a)", f(0.0), Ok(f(0.0))),
        ("rand(0, surface.a)", i(0), Ok(i(0))),
        ("rand(1.0, surface.a)", i(1), Ok(f(1.0))),
        (
            "rand(0, surface.a)",
            s("add"),
            Err("rand takes two numbers: rand(0.2, 0.8)"),
        ),
        ("(surface.a)", s("add"), Ok(s("add"))),
    ] {
        let expression = argument(text);
        let types = [type_of(&read)];
        let what = format!("{text} reading {read:?}");
        match sends {
            Ok(value) => {
                assert_eq!(
                    expression.typed_on(&types).map_err(|e| e.0),
                    Ok(type_of(&value)),
                    "{what}"
                );
                assert!(expression.fits(&types), "{what}");
                assert_eq!(
                    sent_at(&expression, &Draw::default(), &[read]),
                    Some(value),
                    "{what}"
                );
            }
            Err(error) => {
                assert_eq!(
                    expression.typed_on(&types).map_err(|e| e.0),
                    Err(error.to_owned()),
                    "{what}"
                );
                assert!(!expression.fits(&types), "{what}");
            }
        }
    }
}

/// What a set opens with no track to ask: whatever some track takes is taken, and the walk a send
/// asks (`fits`) says what the typed check says.
#[test]
fn what_some_track_accepts_is_accepted_with_none_and_a_send_agrees_with_the_typing() {
    let arguments = [
        "surface.a",
        "(surface.a)",
        "surface.a + surface.b",
        "surface.a / surface.b",
        "surface.a - surface.a % 3",
        "min(surface.a, surface.b, 1)",
        "round(surface.a) + surface.b",
        "scale(surface.a, 0, 1, surface.b, 10)",
        "pick(surface.a, surface.b)",
        "pick(0, surface.a) + surface.b",
        "pick(0.5, surface.a)",
        "pick(true, surface.a)",
        "pick(add, surface.a)",
        // Two sets of two types: no one type for every read passes this.
        "pick(true, surface.a) + pick(0, surface.b)",
        "pick(pick(true, surface.a), surface.b)",
        "shuffle(surface.a * 2, surface.b, 7)",
        "rand(0, surface.a)",
        "rand(surface.a, surface.b)",
        "chance(surface.a) + surface.b",
        "ms(surface.a)",
        "pick(0, surface.a; x) * hit.n",
    ];
    let addresses = [
        "surface.a",
        "surface.a / 2",
        "max(0, surface.a)",
        "max(0, round(surface.a))",
        "clamp(round(surface.a), 0, 48) + max(0, surface.b)",
        "pick(box, max(0, surface.a))",
        "pick(surface.a, surface.b)",
        "rand(0, max(0, surface.a))",
        "round(8 / max(1, surface.a))",
        "surface.a % max(1, surface.b)",
        "shuffle(0..3, clamp(surface.a, 4, 8))",
    ];
    let types = [Int, Float, Bool, Text];
    let mut accepted = 0;
    for (place, texts) in [
        (Place::Argument, arguments.as_slice()),
        (Place::Address, addresses.as_slice()),
    ] {
        for text in texts {
            let opened = Expression::parse(text, place);
            for a in types {
                for b in types {
                    let what = format!("{place:?} {text} reading {a:?} and {b:?}");
                    let read = |reference: &Reference| {
                        Some(if reference.parameter.0 == "a" { a } else { b }.into())
                    };
                    let on_track = Reader::typed(text, place, &read).expression().is_ok();
                    accepted += usize::from(on_track);
                    let expression = match &opened {
                        Ok(expression) => expression,
                        Err(error) => {
                            assert!(!on_track, "{what}: refused with no track: {error}");
                            continue;
                        }
                    };
                    let mix = &[a, b][..expression.references().len()];
                    let typed = expression.typed_on(mix);
                    assert_eq!(typed.is_ok(), on_track, "{what}");
                    assert_eq!(expression.fits(mix), on_track, "{what}");
                    let (Ok(ty), Place::Argument) = (typed, place) else {
                        continue;
                    };
                    let value = |ty: FieldType| match ty {
                        Int => i(3),
                        Float => f(0.5),
                        Bool => super::super::OscArgument::Bool(true),
                        Text => s("add"),
                        FieldType::Colour => OscArgument::Colour(Rgba::BLACK),
                    };
                    let values = [value(a), value(b)];
                    for count in 0..4 {
                        let draw = Draw {
                            count,
                            beat: BeatTime(count * 480),
                            time: SendTime {
                                tempo: 120.0,
                                ..SendTime::default()
                            },
                            ..Draw::default()
                        };
                        let sent = sent_at(expression, &draw, &values)
                            .unwrap_or_else(|| panic!("{what}: no value"));
                        assert_eq!(type_of(&sent), ty, "{what}: {sent:?}");
                    }
                }
            }
        }
    }
    assert!(accepted > 150, "the table accepts little: {accepted}");
}

#[test]
fn an_address_takes_a_surface_value_only_where_its_range_is_shown() {
    for (text, ty, refusal) in [
        (
            "surface.a",
            Int,
            "an address takes a number of 0 or more, and surface.a can go below; \
             write max(0, surface.a)",
        ),
        (
            "surface.a",
            Float,
            "an address takes a whole number, and surface.a gives a Float; \
             write max(0, round(surface.a))",
        ),
        (
            "surface.a",
            Bool,
            "an address takes a whole number, and surface.a is a Bool; write max(0, surface.a)",
        ),
        (
            "surface.a",
            Text,
            "an address can't take text read from the Surface: surface.a",
        ),
        (
            "pick(box, surface.a)",
            Int,
            "an address takes a number of 0 or more, and surface.a can go below; \
             write max(0, surface.a)",
        ),
        (
            "pick(box, surface.a)",
            Text,
            "an address can't take text read from the Surface: surface.a",
        ),
        (
            "rand(0, max(0, surface.a))",
            Float,
            "an address can't take max(0, surface.a)",
        ),
        (
            "round(8 / surface.a)",
            Int,
            "an address needs a value at every send, and surface.a can be 0: / 0 has none",
        ),
    ] {
        let expression = address(text);
        assert_eq!(
            expression.typed_on(&[ty]).map_err(|e| e.0),
            Err(refusal.to_owned()),
            "{text} on {ty:?}"
        );
        assert!(!expression.fits(&[ty]), "{text} on {ty:?}");
        // The spelling it offers is taken there.
        if let Some((_, fix)) = refusal.split_once("; write ") {
            address(fix)
                .typed_on(&[ty])
                .unwrap_or_else(|e| panic!("{fix} on {ty:?}: {e}"));
        }
    }
    for (text, reads, part) in [
        ("clamp(round(surface.a), 0, 48)", f(60.0), "48"),
        ("clamp(round(surface.a * 100), 0, 100)", f(0.75), "75"),
        ("clamp(round(surface.a / 0.5 - 1), 0, 9)", f(2.0), "3"),
        ("clamp(round(surface.a), 0, 48)", i(-3), "0"),
        ("clamp(round(surface.a), 0, 48)", b(true), "1"),
        ("rand(0, max(0, surface.a))", i(0), "0"),
        ("step(max(0, surface.a), box)", i(7), "7"),
    ] {
        let expression = address(text);
        assert_eq!(expression.typed_on(&[type_of(&reads)]), Ok(Text), "{text}");
        assert_eq!(written(&expression, &reads).as_deref(), Some(part));
    }
}

/// `expression` as address text, its one read holding `read`; None where it writes none.
fn written(expression: &Expression, read: &OscArgument) -> Option<String> {
    let mut text = String::new();
    expression.write_to(&mut text, &Draw::default(), &|_| {
        Some(ReadValue {
            ty: type_of(read),
            value: Some(read.clone()),
        })
    })?;
    Some(text)
}

/// The second guard, for a Surface that changed after the message was typed: whatever is read, no
/// send gets an address part that isn't a whole number of 0 or more or a valid name.
#[test]
fn a_value_no_address_can_take_is_never_written() {
    let alone = address("surface.a");
    assert_eq!(written(&alone, &i(5)).as_deref(), Some("5"));
    for read in [
        i(-1),
        f(2.0),
        s(""),
        s("two words"),
        s("a/b"),
        s("a#b"),
        s("tab\t"),
    ] {
        assert_eq!(written(&alone, &read), None, "{read:?}");
    }
}

#[test]
fn a_read_with_no_value_stops_a_send_only_where_the_draw_reaches_it() {
    let expression = argument("step(1.5, surface.a)");
    let at = |count: u64| {
        let draw = Draw {
            count,
            ..Draw::default()
        };
        expression.evaluate_with(&draw, &|_| {
            Some(ReadValue {
                ty: Float,
                value: None,
            })
        })
    };
    assert_eq!(at(0), Some(f(1.5)));
    assert_eq!(at(1), None);
    // One that names nothing has no type, so nothing is sent whatever is drawn.
    assert_eq!(
        expression.evaluate_with(&Draw::default(), &no_references),
        None
    );
}

/// Two calls that read alike draw alike, whichever scope word and whatever spacing; two that read
/// apart draw apart, though only a space tells them apart.
#[test]
fn a_call_that_reads_the_surface_draws_by_what_it_reads() {
    let key = |text: &str| argument(text).key();
    for (one, other) in [
        ("rand(0, surface.gain - 2)", "rand( 0,surface.gain  -  2 )"),
        ("rand(0, surface.gain - 2)", "rand(0, target.gain - 2)"),
        ("pick(0, surface.a)", "pick(0,target.a)"),
        ("pick(0, (surface.a))", "pick(0, ( target.a ))"),
    ] {
        assert_eq!(key(one), key(other), "{one} and {other}");
    }
    for (one, other) in [
        ("rand(0, surface.gain - 2)", "rand(0, surface.gain-2)"),
        ("pick(0, surface.a)", "pick(0, surface.b)"),
        ("pick(0, surface.a)", "pick(0, \"surface.a\")"),
        ("pick(0, surface.a)", "pick(surface.a, 0)"),
    ] {
        assert_ne!(
            Expression::parse(one, Place::Argument)
                .map(|e| e.key())
                .ok(),
            Expression::parse(other, Place::Argument)
                .map(|e| e.key())
                .ok(),
            "{one} and {other}"
        );
    }
    // Inside a larger expression, and in an address, the call draws as it does alone.
    let alone = argument("pick(0, surface.a)");
    let inside = argument("pick(0, target.a) * 1");
    let part = address("pick(0, max(0, surface.a))");
    let same = argument("pick(0, max(0, surface.a))");
    let mut seen = [false; 2];
    for beat in 0..64 {
        let draw = Draw {
            seed: 7,
            voice: 3,
            beat: BeatTime(beat * 480),
            ..Draw::default()
        };
        let value = sent_at(&alone, &draw, &[i(5)]).unwrap();
        assert_eq!(sent_at(&inside, &draw, &[i(5)]), Some(value.clone()));
        seen[usize::from(value == i(5))] = true;
        let mut text = String::new();
        part.write_to(&mut text, &draw, &|_| {
            Some(ReadValue {
                ty: Int,
                value: Some(i(5)),
            })
        })
        .unwrap();
        assert_eq!(sent_at(&same, &draw, &[i(5)]), text.parse().ok().map(i));
    }
    assert_eq!(seen, [true, true], "both values are drawn");
}

#[test]
fn a_misspelt_read_inside_an_expression_is_refused_as_one_alone_is() {
    for (text, error) in [
        ("surface.Cutoff * 2", "a key is lowercase: cutoff"),
        ("2 * surface.Cutoff", "a key is lowercase: cutoff"),
        (
            "pick(0, surface.pos .y)",
            "a read has no spaces in it: surface.pos.y",
        ),
        (
            "1 + surface.pos[1]",
            "name an argument by its key: surface.pos.y",
        ),
        (
            "1 + surface.device_on",
            "Device On can't be read in a message",
        ),
        (
            "1 + surface.a(2)",
            "a reference takes no brackets: {surface.a}",
        ),
        (
            "-surface.pan",
            "a minus goes between two values; to negate, write 0 - surface.pan",
        ),
        (
            "surface.a, 1",
            "braces in a message hold an expression: {pick(surface.a, 1)}",
        ),
    ] {
        assert_eq!(
            Expression::parse(text, Place::Argument).map_err(|e| e.0),
            Err(error.to_owned()),
            "{text}"
        );
    }
}

#[test]
fn an_expression_says_what_it_reads_once_each_and_what_it_can_give() {
    let expression = argument("surface.a + target.a * surface.pos.y");
    let names: Vec<_> = expression
        .references()
        .iter()
        .map(Reference::text)
        .collect();
    assert_eq!(names, ["surface.a", "surface.pos.y"]);
    assert_eq!(expression.reference(), None, "it isn't a read alone");
    assert_eq!(
        (expression.gives(), expression.field_type()),
        (Gives::Surface, None)
    );
    // Settled whatever it reads.
    assert_eq!(argument("round(surface.a)").gives(), Gives::Int);
    assert_eq!(argument("surface.a / 2").gives(), Gives::Float);
    assert_eq!(argument("pick(0.5, surface.a)").gives(), Gives::Float);
    assert_eq!(argument("pick(add, surface.a)").gives(), Gives::String);
    assert_eq!(
        argument("clamp(surface.a, 0, 1)").reach_on(&[Float]),
        Some(Reach::Float {
            low: 0.0,
            high: 1.0
        })
    );
    assert_eq!(
        argument("clamp(surface.a, 0, 1)").reach_on(&[Int]),
        Some(Reach::Int { low: 0, high: 1 })
    );
    // A Surface value has no end worth saying, scaled or not.
    for text in ["surface.a * 0.5", "1 - surface.a * 100"] {
        assert_eq!(
            argument(text).reach_on(&[Float]),
            Some(Reach::AnyFloat),
            "{text}"
        );
    }
    for (text, alone) in [
        ("surface.a", true),
        ("surface.a * 2", true),
        ("pick(0, surface.a)", false),
        ("surface.a + rand(0, 1)", false),
        ("surface.a + hit.n", false),
        ("surface.a * clip.phase", false),
        ("ms(surface.a)", false),
        ("1 + 2", false),
    ] {
        assert_eq!(argument(text).only_reads(), alone, "{text}");
    }
}

/// The example in `docs/expressions.md`.
#[test]
fn a_number_in_a_set_loses_its_leading_zeros_unless_quoted() {
    for (text, sends) in [("pick(007)", i(7)), ("pick(\"007\")", s("007"))] {
        assert_eq!(
            sent_at(&argument(text), &Draw::default(), &[]),
            Some(sends),
            "{text}"
        );
    }
}
