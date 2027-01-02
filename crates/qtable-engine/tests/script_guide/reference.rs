//! The reference of what can be typed: each entry holds together with the reader it tells of.
use super::*;
use qtable_engine::script::reference::{
    self, About, Entry, Found, Group, Put, Room, at, at_cursor, at_cursor_in_message, put,
    put_in_message, room, room_in_message,
};
use std::collections::HashSet;

/// Every place of `text` with what is told of it.
fn told(text: &str) -> Vec<(usize, usize, Option<Found>)> {
    let lines = text.split('\n').enumerate();
    lines
        .flat_map(|(line, typed)| {
            (typed.char_indices()).map(move |(column, _)| (line, column, at(text, line, column)))
        })
        .collect()
}

/// An entry's example as a script: a name's is a message, which wants marks before it.
fn script(entry: &Entry) -> String {
    let example = entry.example;
    let Group::Names(_) = entry.group else {
        return example.to_owned();
    };
    if !entry.places.message {
        return example.to_owned();
    }
    let key = example.split_once("surface.").map(|(_, rest)| {
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        &rest[..end.unwrap_or(rest.len())]
    });
    let control = key.map_or(String::new(), |key| format!("control {key} 0.5\n"));
    format!("{control}x {example}")
}

#[test]
fn every_entry_reads_plays_and_is_found_in_its_own_example() {
    let mut forms = HashSet::new();
    for entry in reference::all() {
        let form = entry.form;
        assert!(forms.insert((entry.group, form)), "{form} is there twice");
        assert!(entry.word.chars().count() <= 40, "{}", entry.word);
        assert!(
            entry.line.ends_with('.') && entry.line.len() < 200,
            "{form}: {} bytes",
            entry.line.len()
        );
        if !entry.places.script {
            assert!(entry.example.is_empty(), "{form}");
            let found = at(form, 0, 0).map(|found| found.entry);
            assert_eq!(found, Some(entry), "{form}");
            continue;
        }
        let text = script(entry);
        let program = read(&text).unwrap_or_else(|mistakes| panic!("{text}\n{mistakes:?}"));
        assert!(
            program.notices().is_empty(),
            "{text}\n{:?}",
            program.notices()
        );
        assert!(!play(&text, 16).is_empty(), "{text}\nsends nothing");
        let found = told(&text).into_iter().flat_map(|(.., found)| found);
        // A line itself is told past its end.
        let ends = text.split('\n').enumerate();
        let ends = ends.filter_map(|(line, typed)| at(&text, line, typed.len()));
        assert!(
            found.chain(ends).any(|found| found.entry == entry),
            "{form} isn't found in\n{text}"
        );
    }
}

#[test]
fn the_lists_hold_every_chord_and_scale() {
    let line = |form: &str| {
        let entry = reference::all().iter().find(|entry| entry.form == form);
        let words = entry.unwrap().line.split([' ', ',', '.', ';', ':']);
        words.collect::<Vec<_>>()
    };
    let (chord, key) = (line("Dm7  Bb"), line("key d minor"));
    let (chords, scales): (Vec<_>, Vec<_>) =
        (reference::chords().collect(), reference::scales().collect());
    assert_eq!((chords.len(), scales.len()), (16, 7));
    for name in chords {
        assert!(chord.contains(&name), "{name}");
        assert!(read(&format!("C{name} /a {{hit.note}}")).is_ok(), "{name}");
    }
    for name in scales {
        assert!(key.contains(&name), "{name}");
    }
    // And the reader has no scale that its own refusal leaves out.
    let said = &read("key d nope").err().unwrap()[0].said;
    assert!(
        reference::scales().all(|scale| said.contains(scale)),
        "{said}"
    );
}

/// Every word, mark and message of what ships is told, and every gap.
#[test]
fn every_letter_of_the_shipped_scripts_is_told() {
    for file in shipped::examples() {
        let text = shipped::text(&file.name);
        for (line, column, found) in told(&text) {
            let typed = text.split('\n').nth(line).unwrap();
            assert!(found.is_some(), "{}: {typed:?} at {column}", file.name);
        }
    }
}

/// What is told at each letter of `line` of `text`, as the form of each entry, runs of one told once.
fn forms(text: &str, line: usize) -> Vec<&'static str> {
    let all = told(text).into_iter().filter(|(at, ..)| *at == line);
    let mut forms: Vec<_> = all
        .map(|(.., found)| found.map_or("none", |found| found.entry.form))
        .collect();
    forms.dedup();
    forms
}

#[test]
fn each_part_of_a_line_is_told_as_what_it_is() {
    const PATH: &str = "/path values";
    let one = |text| forms(text, 0);
    assert_eq!(one("x*5 /a"), ["x", "x*5", PATH]);
    assert_eq!(one("xX_ /a"), ["x", "X", "_", PATH]);
    assert_eq!(
        one("(c.7 0>1)*2"),
        ["(x x)", "c.754", "0>1", "(x x)", "x*5"]
    );
    assert_eq!(
        one("x in 4 chance {hit.n}"),
        ["x", "in 8", "chance 70", "hit.n", "chance 70"]
    );
    assert_eq!(one("in 8  swing 1/3"), ["in 8", "swing 1/3"]);
    assert_eq!(
        one("x surface.gain = ms(1) -- {x}"),
        ["x", "surface.key = value", "ms(beats)", "-- words"]
    );
    assert_eq!(one("beat = x"), ["name = marks", "x"]);
    assert_eq!(one("x on 3 /a"), ["x", "on", "none", PATH]);
    // Half typed, or wrong, is no matter: what can be placed is told, and nothing else.
    assert_eq!(one("x qq {"), ["x", "none", "{ }"]);
    assert_eq!(one("x /a {ms(hit.le"), ["x", PATH, "{ }", "ms(beats)"]);
    assert_eq!(one("gain += 1"), ["none"]);
    assert_eq!(
        forms("x\n  /a {hit.n}", 1),
        ["  /message", "{ }", "hit.n", "{ }"]
    );
    assert_eq!(forms("x\n  surface.a = 1", 1)[1], "surface.key = value");
    // A text in Lua is told by its first line alone.
    for (line, wanted) in [(0, vec![]), (1, vec!["lua"]), (2, vec!["none"])] {
        assert_eq!(forms("\n-- lua\nx in 8", line), wanted);
    }
    for control in [
        "tone 0.5",
        "busy 70 0..100",
        "double off",
        "shape saw, sine",
        "pos 0.5 0.5",
    ] {
        let text = format!("control {control}");
        assert_eq!(forms(&text, 0), [text.as_str()]);
    }
    assert_eq!(one("control"), ["control tone 0.5"]);
}

/// A pointer that goes along a line is told a new thing only at a new word: no gap brings up the line between two.
#[test]
fn a_gap_is_told_as_the_word_before_it() {
    const ROW: &str = "marks  words  /message";
    const PATH: &str = "/path values";
    let melody = "1 3 5 7 12 7 5 3  in 2  over ch  /note {hit.note} {ms(hit.length)}";
    let told = [
        "1  0.25",
        "in 8",
        "over changes",
        PATH,
        "{ }",
        "hit.note",
        "{ }",
        "ms(beats)",
        "hit.length",
        "ms(beats)",
        "{ }",
    ];
    let text = format!(
        "ch = Dm7 F  in 2\nkey d minor\n{melody}\nline = {melody}\nx /a\n  /b   1  {{hit.n  +  1}}\n control  busy   20  0..100"
    );
    assert_eq!(forms(&text, 2), told);
    assert_eq!(forms(&text, 3), [&["name = marks"][..], &told].concat());
    assert_eq!(forms(&text, 0), ["name = marks", "Dm7  Bb", "in 8"]);
    let set_in = [
        "  /message",
        "1  1.0  true  #FF8800",
        "{ }",
        "hit.n",
        "+  -  *  /  %",
        "{ }",
    ];
    assert_eq!(forms(&text, 5), set_in);
    assert_eq!(
        forms("control  busy   20  0..100   -- here", 0),
        ["control busy 70 0..100", "-- words"]
    );
    // In the braces of a chance too, and after a word that nothing tells.
    let chance = ["x", "chance 70", "rand(a, b)", "chance 70", PATH];
    assert_eq!(forms("x  chance  {rand(1,  9)}  /a", 0), chance);
    assert_eq!(forms("x  qq  /a", 0), ["x", "none", PATH]);
    // Past its end, and before its first word, the line is told.
    let row = "  x /a  ";
    let form = |column| at(row, 0, column).map(|found| found.entry.form);
    assert_eq!(
        [0, 2, 7, 8, 99].map(form),
        [ROW, "x", PATH, ROW, ROW].map(Some)
    );
}

/// What is told at each letter and each cursor's place is the smallest thing around it: a call is one thing, from its
/// name to its closing bracket.
#[test]
fn a_calls_brackets_commas_and_numbers_are_told_as_the_call() {
    let under = |line: &str, part: &str| {
        let from = line.find(part).unwrap();
        let forms = (from..from + part.len()).map(|column| at(line, 0, column).unwrap().entry.form);
        let mut forms: Vec<_> = forms.collect();
        forms.dedup();
        forms
    };
    let line = "x /a {ms(hit.length)} {36 + pick(0, 3, 7)} {(1 + floor(rand(0, 9) / 2)) * 2}";
    assert_eq!(under(line, "{ms("), ["{ }", "ms(beats)"]);
    assert_eq!(under(line, ")} {36 "), ["ms(beats)", "{ }"]);
    let pick = under(line, "pick(0, 3, 7)");
    assert_eq!(pick.len(), 1, "{pick:?}");
    assert_eq!(under(line, "7)}"), [pick[0], "{ }"]);
    let rand = under(line, "rand(0, 9) ");
    assert_eq!(rand, ["rand(a, b)"]);
    let floor = under(line, "floor(");
    assert_eq!(
        under(line, " 2)) *")[1..],
        [floor[0], "{ }", "+  -  *  /  %"]
    );
    // Where no braces are, and where they are a word's.
    assert_eq!(under("x surface.gain = ms(1)", "ms(1)"), ["ms(beats)"]);
    assert_eq!(
        under("x chance {rand(1, 9)} /a", "{rand(1, 9)}"),
        ["chance 70", "rand(a, b)", "chance 70"]
    );
    // A bracket in quotes opens nothing, and one never closed holds what follows.
    assert_eq!(under("x /a {pick(\")\", 2)}", ", 2)"), pick);
    assert_eq!(under("x /a {ms(1", "ms(1"), ["ms(beats)"]);
    // A cursor is told the word it touches first, then the call.
    let cursor = |line: &str| {
        let column = line.find('|').unwrap();
        let found = at_cursor(&line.replace('|', ""), 0, column);
        found.unwrap().entry.form
    };
    for (line, form) in [
        ("x /a {ms(hit.length|)}", "hit.length"),
        ("x /a {ms(|)}", "ms(beats)"),
        ("x /a {ms(1|)}", "ms(beats)"),
        ("x /a {ms(1)|}", "ms(beats)"),
        ("x /a {ms(1)}|", "{ }"),
        ("x /a {|36}", "{ }"),
    ] {
        assert_eq!(cursor(line), form, "{line}");
    }
}

/// Past its end a line is told, half typed or not; one with no entry of its own tells its last word.
#[test]
fn past_its_end_a_line_is_told_whatever_its_last_word_is() {
    const ROW: &str = "marks  words  /message";
    const SETTER: &str = "surface.key = value";
    for (line, form) in [
        ("x /a 1", ROW),
        ("x /a {pick(", ROW),
        ("x /a {1 + ", ROW),
        ("x in {ra", ROW),
        ("x qq", ROW),
        ("x /a -- here", ROW),
        ("beat = x.", ROW),
        ("x surface.gain = ms(1", SETTER),
        ("in 8", "in 8"),
        ("in 8   ", "in 8"),
        ("in 8  swing 1/3", "swing 1/3"),
        ("in 8 -- here", "-- words"),
        ("-- here", "-- words"),
        ("control tone 0.5", "control tone 0.5"),
    ] {
        for (text, number) in [(line.to_owned(), 0), (format!("  x /z\n  {line}"), 1)] {
            let end = text.split('\n').nth(number).unwrap().len();
            for column in [end, end + 1, end + 90] {
                let found = at(&text, number, column).map(|found| found.entry.form);
                assert_eq!(found, Some(form), "{text:?} at {column}");
            }
        }
    }
    for (set_in, form) in [
        ("  /b {hit.n", "  /message"),
        ("  surface.gain = {", SETTER),
    ] {
        let found = at(&format!("x\n{set_in}"), 1, set_in.len());
        assert_eq!(
            found.map(|found| found.entry.form),
            Some(form),
            "{set_in:?}"
        );
    }
    // Nothing stands there to tell.
    for blank in ["", "   "] {
        assert!(at(blank, 0, blank.len()).is_none());
    }
}

#[test]
fn a_cursor_is_told_the_word_it_stands_in_or_has_just_passed() {
    let text = "x in 8 /a {hit.n}\n\nd\té";
    let form = |line, column| at_cursor(text, line, column).map(|found| found.entry.form);
    assert_eq!(form(0, 0), Some("x"));
    assert_eq!(form(0, 1), Some("x"));
    assert_eq!(form(0, 6), Some("in 8"));
    assert_eq!(form(0, 7), Some("/path values"));
    assert_eq!(form(0, 16), Some("hit.n"));
    assert_eq!(form(1, 0), None);
    assert_eq!(form(2, 1), Some("d  f#  bb3"));
    // Past the end, past the last line, and inside a letter of two bytes.
    for (line, column) in [(2, 3), (2, 4), (2, 90), (9, 0)] {
        at_cursor(text, line, column);
        at(text, line, column);
    }
}

#[test]
fn a_control_is_told_with_its_line_and_a_name_with_the_row_it_is() {
    let text = "control busy 20 0..100\nbeat = x.\nx chance {surface.busy} surface.busy += 1\nbeat /a {surface.gone}";
    let about = |line, word: &str| {
        let column = text.split('\n').nth(line).unwrap().find(word).unwrap();
        at(text, line, column).unwrap().about
    };
    for (line, word) in [(0, "busy"), (2, "surface.busy}"), (2, "surface.busy +")] {
        let Some(About::Control { reference, given }) = about(line, word) else {
            panic!("{word}");
        };
        let given = given.unwrap();
        assert_eq!(
            (reference.text().as_str(), given.line, given.default(None)),
            ("surface.busy", 1, Some(OscArgument::Int(20)))
        );
    }
    assert!(matches!(
        about(3, "surface"),
        Some(About::Control { given: None, .. })
    ));
    assert_eq!(
        about(3, "beat"),
        Some(About::Row {
            name: "beat".into(),
            line: 2
        })
    );
    // Named below where it is used, it isn't the row's.
    assert!(at("beat /a\nbeat = x", 0, 0).is_none());
}

#[test]
fn any_text_at_all_can_be_asked_about() {
    for text in [
        "é(ü{ö}) /å {ß} -- ø",
        "= x",
        "{{}",
        "\"",
        "\\\"",
        "x /a \"é",
        " \u{2003}x",
        "control é",
        "surface(\"",
        "x chance {\"",
        "x*",
        "*",
    ] {
        for column in 0..text.len() + 2 {
            at(text, 0, column);
            at_cursor(text, 0, column);
        }
    }
}

/// Each place of the line: `-` takes no name, `.` takes one as it is, and `{` one with braces of its own.
fn rooms(text: &str, line: usize) -> String {
    let typed = text.split('\n').nth(line).unwrap();
    (0..=typed.len())
        .map(|column| match room(text, line, column) {
            None => '-',
            Some(Room::Bare) => '.',
            Some(Room::Braces) => '{',
        })
        .collect()
}

#[test]
fn a_name_goes_in_where_an_expression_stands() {
    for (text, line, takes) in [
        ("x.x. /a {1} 2", 0, "------{{{..{{{"),
        ("x? chance {70} /a", 0, "-----------...--{{"),
        ("x? chance {", 0, "-----------."),
        ("x /a {1 + ", 0, "---{{{....."),
        ("x /a 1  -- b", 0, "---{{{{{{----"),
        ("  x chance {1} /a", 0, "------------..--{{"),
        ("x {1} in {2} /a", 0, "--------------{{"),
        ("x {1 /a", 0, "--------"),
        ("chance {70}", 0, "--------...-"),
        ("x /a {", 0, "---{{{."),
        ("x /a\n  /b", 1, "---{{"),
        ("x /a\n  surface.b += 1", 1, "--------------..."),
        ("x /a\n  surface.b", 1, "------------"),
        ("kick = x...", 0, "------------"),
        ("control a 1", 0, "------------"),
        ("x /a -- b", 0, "---{{{----"),
        ("", 0, "-"),
        ("-- lua\nx /a", 1, "-----"),
    ] {
        let typed = text.split('\n').nth(line).unwrap();
        assert_eq!(rooms(text, line), takes, "{typed}");
    }
}

/// A name put where it is said to go in reads, once it has its values.
#[test]
fn a_name_put_where_it_goes_reads() {
    for text in [
        "x.x. /a 1 |",
        "x.x. /a | 2",
        "x.x. /a/| 2",
        "x? chance {|} /a",
        "x /a {|}",
        "x /a\n  /c |",
        "x /a\n  surface.b += |",
        "x /a\n  surface.b += | * 2",
    ] {
        let text = format!("control b 1\n{text}");
        let (head, tail) = text.split_once('|').unwrap();
        let (line, last) = (head.split('\n').count() - 1, head.split('\n').next_back());
        let name = match room(&format!("{head}{tail}"), line, last.unwrap().len()) {
            None => panic!("no room in {text}"),
            Some(Room::Bare) => "rand(1, 2)",
            Some(Room::Braces) => "{rand(1, 2)}",
        };
        let typed = format!("{head}{name}{tail}");
        assert!(read(&typed).is_ok(), "{typed}\n{:?}", read(&typed).err());
    }
}

#[test]
fn each_part_of_a_message_is_told_in_a_row_and_in_a_message_of_its_own() {
    const PATH: &str = "/path values";
    const VALUES: &str = "1  1.0  true  #FF8800";
    const QUOTED: &str = "\"two words\"";
    const BRACES: &str = "{ }";
    const SIGNS: &str = "+  -  *  /  %";
    const SET: &str = "a, b, 0..8";
    const SETTER: &str = "surface.key = value";
    for (message, parts) in [
        ("/a", vec![("/a", PATH)]),
        ("/a 1 on", vec![("/a", PATH), ("1", VALUES), ("on", VALUES)]),
        (
            "abs /a 2",
            vec![("abs", "abs /path"), ("/a", PATH), ("2", VALUES)],
        ),
        (
            "/a \"b /c\" 1",
            vec![("b", QUOTED), ("/c", QUOTED), ("1", VALUES)],
        ),
        ("/a abs", vec![("abs", VALUES)]),
        (
            "/b/{clip.beat % 8}/on",
            vec![
                ("/b", PATH),
                ("{", BRACES),
                ("clip", "clip.beat"),
                ("%", SIGNS),
                ("8", BRACES),
                ("/on", PATH),
            ],
        ),
        (
            "/a {pick(red, 0..8, \"x y\")}",
            vec![
                ("pick", "pick(set)"),
                ("red", SET),
                ("0..", SET),
                ("..", SET),
                ("8", SET),
                ("y", QUOTED),
                ("}", BRACES),
            ],
        ),
        (
            "surface.gain += 1 - 2",
            vec![
                ("surface", SETTER),
                ("+=", "+=  -=  *="),
                ("1", SETTER),
                ("- ", SIGNS),
            ],
        ),
        (
            "surface.blend = screen",
            vec![("=", SETTER), ("screen", SETTER)],
        ),
        ("surface.blend = pick(screen, add)", vec![("screen", SET)]),
    ] {
        for (part, form) in parts {
            let column = message.find(part).unwrap();
            // With the cursor inside the part, or after its one letter, whichever it has.
            let found = at_cursor_in_message(message, column).map(|found| found.entry.form);
            let row = at(&format!("x {message}"), 0, column + 2).map(|found| found.entry.form);
            assert_eq!(row, Some(form), "{part} in {message:?}");
            if form != BRACES && form != SETTER {
                assert_eq!(found, Some(form), "{part} in {message:?}");
            }
        }
    }
    let told = |line, column| at_cursor_in_message(line, column).map(|found| found.entry.form);
    assert_eq!(told("", 0), None);
    assert_eq!(told("  ", 1), None);
    assert_eq!(told("-- a", 2), Some("-- words"));
    assert_eq!(told("/a ", 3), Some(PATH));
    for line in ["é {ß", "{", "\"é", "abs", "/", "=", "surface.", "a -- b"] {
        for column in 0..line.len() + 2 {
            told(line, column);
            room_in_message(line, column);
        }
    }
}

#[test]
fn a_message_of_its_own_takes_a_name_as_a_row_s_does() {
    for (line, takes) in [
        ("/a {1} 2", "-{{{..{{{"),
        ("surface.b = 1", "-----------..."),
        ("-- a", "-----"),
        ("", "-"),
    ] {
        let rooms: String = (0..=line.len())
            .map(|column| match room_in_message(line, column) {
                None => '-',
                Some(Room::Bare) => '.',
                Some(Room::Braces) => '{',
            })
            .collect();
        assert_eq!(rooms, takes, "{line:?}");
    }
}

/// What an entry types into a message outside a script is a message there, or a comment, and no row.
#[test]
fn every_entry_for_messages_has_an_example_that_reads_as_one() {
    use qtable_engine::model::MessageBlock;
    for entry in reference::all() {
        let Some(example) = entry.in_message() else {
            assert!(!entry.places.message, "{}", entry.form);
            continue;
        };
        assert!(!example.is_empty(), "{}", entry.form);
        let read = MessageBlock::parse(&example);
        assert!(read.is_ok(), "{}: {example}\n{:?}", entry.form, read.err());
    }
    let of = |form: &str| {
        let entry = reference::all().iter().find(|entry| entry.form == form);
        entry.unwrap().in_message()
    };
    assert_eq!(of("/path values").as_deref(), Some("/light 1"));
    assert_eq!(
        of("+=  -=  *=").as_deref(),
        Some("surface.count += 1\n/after {surface.count}")
    );
    assert_eq!(of("x"), None);
    assert_eq!(of("hit.note"), None);
}

#[test]
fn braces_that_no_row_takes_are_told_where_an_expression_goes() {
    for text in [
        "X... {ra| /kick",
        "X... {|",
        "X... {surface.busy|} /kick",
        "x ({|1} x) /a",
        "x in 4 {ra|",
        "x in {ra|} /a",
    ] {
        let (before, after) = text.split_once('|').unwrap();
        let found = at_cursor(&format!("{before}{after}"), 0, before.len()).expect(text);
        assert_eq!(found.entry.form, "{ }", "{text}");
        assert!(
            found.entry.line.contains("in a message"),
            "{}",
            found.entry.line
        );
        assert!(
            found.entry.line.contains("after chance"),
            "{}",
            found.entry.line
        );
    }
    let found = at_cursor("x chance {rand(0, 1)} /a", 0, 12).unwrap();
    assert_eq!(found.entry.form, "rand(a, b)");
}

#[test]
fn an_expression_among_the_marks_is_refused_with_where_it_goes() {
    for (text, word, from, to) in [
        ("X... rand{ /kick", "rand", 6, 9),
        ("X... {rand(0, 1)} /kick", "{rand(0, 1)}", 6, 17),
        ("X... {rand /kick", "{rand", 6, 10),
        ("X... rand(0, 1) /kick", "rand", 6, 9),
        ("X... {2*3} /kick", "{2*3}", 6, 10),
        ("X... {1>0} /kick", "{1>0}", 6, 10),
        ("x (x {1}) /kick", "{1}", 6, 8),
        ("x in 4 {hit.n * 2} /kick", "{hit.n * 2}", 8, 18),
        ("x hit.level /kick", "hit.level", 3, 11),
    ] {
        let mistakes = read(text).err().expect(text);
        let first = &mistakes[0];
        let goes =
            "an expression goes in the message, in braces, or after chance: x.x. /hat {rand(0, 1)}";
        assert_eq!(first.said, format!("\"{word}\": {goes}"), "{text}");
        assert_eq!((first.at.from, first.at.to), (from, to), "{text}");
    }
    assert!(read("x.x. /hat {rand(0, 1)}").is_ok());
    // A row may have the name of a function.
    assert!(read("step = x.\nstep step /a").is_ok());
}

#[test]
fn inside_braces_still_open_the_cursor_is_told_the_expression() {
    for (line, form) in [
        ("x /a {rand", "rand(a, b)"),
        ("x /a {1 + rand", "rand(a, b)"),
        ("x /a {pi", "pi()"),
        ("x /a {rand(", "rand(a, b)"),
        ("x /a {", "{ }"),
        ("x /a {hit.", "{ }"),
        ("x /a {1 + ", "{ }"),
        ("x /a {1}", "{ }"),
        ("x /a {pick(rand", "a, b, 0..8"),
        ("x /a {1} ", "marks  words  /message"),
        ("x /a {1} 2", "1  1.0  true  #FF8800"),
    ] {
        let found = at_cursor(line, 0, line.len()).expect(line);
        assert_eq!(found.entry.form, form, "{line:?}");
        let message = &line[2..];
        let found = at_cursor_in_message(message, message.len()).expect(line);
        let alone = form.replace("marks  words  /message", "/path values");
        assert_eq!(found.entry.form, alone, "{message:?}");
    }
}

/// `|` is the cursor, before and after.
#[test]
fn a_name_completes_or_replaces_the_one_at_the_cursor() {
    for (line, name, then) in [
        ("/a {ra|nd(0, 1)}", "rand(", "/a {ra|nd(0, 1)}"),
        ("/a {|rand (0, 1)}", "rand(", "/a {|rand (0, 1)}"),
        ("/a {rand(|0, 1)}", "rand(", "/a {rand(rand(|0, 1)}"),
        ("/a {r|", "rand(", "/a {rand(|"),
        ("/a {r|(1)}", "round(", "/a {round|(1)}"),
        ("/a {1+ra|}", "rand(", "/a {1+rand(|}"),
        ("/a {pi|}", "pi()", "/a {pi()|}"),
        ("/a {p|i()}", "pi()", "/a {p|i()}"),
        ("/a {hit|}", "hit.n", "/a {hit.n|}"),
        ("/a {hit.n|}", "hit.n", "/a {hit.n|}"),
        ("/a {hit.n|}", "set.beat", "/a {set.beat|}"),
        ("/a {surface.pos|.x}", "surface.", "/a {surface.pos|.x}"),
        (
            "/a {surface(\"La|yer B\").gain}",
            "surface.",
            "/a {surface(\"La|yer B\").gain}",
        ),
        ("/a {var.bo|x}", "surface.", "/a {surface.|}"),
        ("/a {ra|nd(0, 1)}", "truerand(", "/a {truerand|(0, 1)}"),
        ("/a {|rand(0, 1)}", "round(", "/a {round(|rand(0, 1)}"),
        ("/a {pick(intro, lo|)}", "rand(", "/a {pick(intro, rand(|)}"),
        (
            "/a {pick(intro, zz|)}",
            "rand(",
            "/a {pick(intro, zzrand(|)}",
        ),
        ("/a {2|}", "rand(", "/a {2rand(|}"),
        ("/a {\"ra|\"}", "rand(", "/a {\"rarand(|\"}"),
        ("/a 1 |", "rand(", "/a 1 {rand(|"),
        ("surface.b = ra|", "rand(", "surface.b = rand(|"),
        (
            "surface.b = surface.b|",
            "surface.",
            "surface.b = surface.b|",
        ),
        ("/a {é|", "rand(", "/a {érand(|"),
    ] {
        let (before, after) = line.split_once('|').unwrap();
        let line = format!("{before}{after}");
        let edit = |put: Put| {
            let (head, tail) = (&line[..put.at.start], &line[put.at.end..]);
            format!("{head}{}|{tail}", put.text)
        };
        let put_there = put_in_message(&line, before.len(), name).map(edit);
        assert_eq!(put_there.as_deref(), Some(then), "{line} {name}");
        let row = format!("x. {line}");
        let put_there = put(&row, 0, before.len() + 3, name).expect(&row);
        let edit = put_in_message(&line, before.len(), name).unwrap();
        assert_eq!(
            (put_there.at.start, put_there.at.end),
            (edit.at.start + 3, edit.at.end + 3)
        );
        assert_eq!(put_there.text, edit.text, "{row}");
    }
    assert_eq!(put("x. /a", 0, 1, "rand("), None);
}
