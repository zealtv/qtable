//! What is refused for its size, and texts that are large, awkward or damaged.
use super::*;
use qtable_engine::oscquery::json::{Json, parse};
use qtable_engine::script::{MAX_DEEP, MAX_LINES, MAX_STEPS, MAX_STEPS_IN_TEXT, What};
use std::time::{Duration, Instant};

fn refusal(text: &str) -> String {
    match read(text) {
        Ok(_) => panic!("read: {}", &text[..text.len().min(80)]),
        Err(mistakes) => mistakes[0].said.clone(),
    }
}

#[test]
fn the_limits_hold_at_their_edges() {
    program(&format!("x*{MAX_STEPS} in 16 /a 1"));
    let over = refusal(&format!("x*{} in 16 /a 1", MAX_STEPS + 1));
    assert_eq!(
        over,
        "this row holds 4097 steps, opened out; a row takes 4096 at most"
    );
    // Holds and rests count, however they come.
    assert!(
        refusal(&format!("x{} in 16 /a 1", "_".repeat(4096))).starts_with("this row holds 4097")
    );
    assert!(refusal("x*99999999999999999999999 in 16 /a 1").starts_with("this row holds"));
    let nested = |deep: usize| format!("{}x{} /a 1", "(".repeat(deep), ")".repeat(deep));
    program(&nested(MAX_DEEP));
    assert_eq!(
        refusal(&nested(MAX_DEEP + 1)),
        "brackets and names go 16 deep at most"
    );
    let chain = |deep: usize| {
        let mut text = "n0 = x\n".to_owned();
        for row in 1..=deep {
            text += &format!("n{row} = n{}\n", row - 1);
        }
        text + &format!("n{deep} /a 1")
    };
    program(&chain(MAX_DEEP - 1));
    assert_eq!(
        refusal(&chain(MAX_DEEP)),
        "brackets and names go 16 deep at most"
    );
    // Each row twice the one before: 4096 steps in the twelfth, and no more.
    let doubled = |times: usize| {
        let mut text = "n0 = x\n".to_owned();
        for row in 1..=times {
            text += &format!("n{row} = n{} n{}\n", row - 1, row - 1);
        }
        text
    };
    program(&doubled(12));
    assert!(refusal(&doubled(13)).starts_with("this row holds 8192 steps"));
    program("x*960 in 1 /a 1");
    let thick = "this row asks for 961 hits a beat; a row takes 960 at most";
    assert_eq!(refusal("x*961 in 1 /a 1"), thick);
    let most = MAX_STEPS_IN_TEXT / MAX_STEPS;
    let full = format!("x*{MAX_STEPS} in 16 /a 1\n").repeat(most as usize);
    program(&full);
    assert!(refusal(&format!("{full}x /a 1")).contains("holds more than 65536 steps"));
    program(&"\n".repeat(MAX_LINES - 1));
    program(&format!("{}x /a 1", "\n".repeat(MAX_LINES - 1)));
    let long = refusal(&format!("{}x /a 1", "\n".repeat(MAX_LINES)));
    assert_eq!(long, "a script takes at most 65535 lines");
    let messages = |count| format!("x\n{}", " /a 1\n".repeat(count));
    program(&messages(16));
    let many = read(&messages(40)).err().unwrap();
    assert_eq!((many.len(), many[0].at.line), (1, 18));
    assert_eq!(many[0].said, "a row takes 16 messages at most");
}

#[test]
fn what_cuts_time_too_fine_is_refused() {
    let mut text = "x".to_owned();
    for _ in 0..12 {
        text = format!("({text} . . . . . . . . . .)");
    }
    assert!(refusal(&format!("{text} /a 1")).starts_with("these marks cut a beat too fine"));
    for fine in [
        "x in 1/1000001 /a 1",
        "x in 0.0000001 /a 1",
        "x x swing 1/99999999999999999999 /a 1",
    ] {
        assert_eq!(
            refusal(fine),
            "a length or a share goes to millionths at most: in 5/4"
        );
    }
}

/// Far past what a text at the limits takes in a debug build, and far short of one whose time grows
/// with its square.
const SOON: Duration = Duration::from_secs(20);

/// Texts as large and as awkward as the limits let through, each read and played soon.
#[test]
fn the_largest_texts_are_quick() {
    let chords = "changes = Dm7 Gm7 A7 Bbmaj7 in 16\n";
    let numbers: String = (1..1000).map(|n| format!("{} ", n % 20)).collect();
    let texts = [
        "x*4096 in 16 swing 1/3 /a 1\n".repeat(16),
        "x /a 1\n".repeat(MAX_LINES),
        "? chance {hit.level * 100} /a {hit.n}\n".repeat(MAX_LINES),
        format!(
            "key d minor\n{chords}{}",
            format!("{numbers} in 16 over changes /b {{hit.note}}\n").repeat(60)
        ),
        format!(
            "{}\nx over nobody /a 1",
            (0..20_000)
                .map(|n| format!("c{n} = Dm\n"))
                .collect::<String>()
        ),
        "(".repeat(200_000),
        "x".repeat(200_000),
        "C".repeat(200_000),
        format!("x /a {}", "{".repeat(200_000)),
        format!("x /a {}", "{hit.nope} ".repeat(20_000)),
        format!("x {}", "surface.a = ".repeat(20_000)),
        format!("control a {}", "b,".repeat(100_000)),
        format!("control a {}", "9".repeat(100_000)),
        (0..30_000).map(|n| format!("x over n{n} /a 1\n")).collect(),
        "é".repeat(100_000),
    ];
    for text in texts {
        let start = Instant::now();
        let shown: String = text.chars().take(40).collect();
        if let Ok(program) = read(&text) {
            Launch {
                step: 1920,
                tempo: 999.0,
                ..Launch::default()
            }
            .play(&program, 32);
        }
        assert!(start.elapsed() < SOON, "{shown}: {:?}", start.elapsed());
        println!("{shown}: {:?}", start.elapsed());
    }
}

/// A small generator of its own, so a text that fails is found again.
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % count.max(1)
    }
}

const PIECES: [&str; 52] = [
    " ",
    "\n",
    "\n  ",
    "(",
    ")",
    "_",
    ".",
    "x",
    "?",
    "*3",
    "*",
    "0",
    "-",
    "--",
    "\"",
    "{",
    "}",
    "/",
    "/a 1",
    "in ",
    "swing 1/3",
    "chance 50",
    "chance {",
    "key d minor",
    "over beat",
    "octave 2",
    "octave",
    "control a 1",
    "control ",
    "surface.a",
    "surface.a = ",
    "hit.value",
    "{hit.note}",
    "hit.",
    "0>1",
    "~",
    "Dm7",
    "c3.754",
    "d",
    "#",
    "b",
    "é",
    "\t",
    "\r\n",
    "beat = ",
    "beat",
    "=",
    "+=",
    "1..2",
    ",",
    "lua",
    "99999999999",
];

#[test]
fn damaged_texts_are_read_or_refused() {
    let file = parse(include_str!("../fixtures/rows/cases.json"), 16).unwrap();
    let cases = file.get("cases").and_then(Json::as_array).unwrap();
    let texts: Vec<&str> = cases
        .iter()
        .filter_map(|case| case.get("text").and_then(Json::as_str))
        .collect();
    let mut dice = Dice(20_270_101);
    let mut reads = 0;
    for round in 0..20_000 {
        let mut text: Vec<char> = texts[round % texts.len()].chars().collect();
        for _ in 0..=dice.below(4) {
            let at = dice.below(text.len() + 1);
            let to = (at + dice.below(6)).min(text.len());
            match dice.below(5) {
                0 => drop(text.drain(at..to)),
                1 | 2 => drop(text.splice(at..at, PIECES[dice.below(PIECES.len())].chars())),
                3 => {
                    let copied = text[at..to].to_vec();
                    let into = dice.below(text.len() + 1);
                    text.splice(into..into, copied);
                }
                _ => {
                    let other: Vec<char> = texts[dice.below(texts.len())].chars().collect();
                    text.splice(at..to, other[dice.below(other.len())..].iter().copied());
                }
            }
        }
        let text: String = text.into_iter().collect();
        let held = std::panic::catch_unwind(|| check_damaged(&text));
        reads += u32::from(held.unwrap_or_else(|_| panic!("this text panics:\n{text}")));
    }
    // Enough of both for the test to mean something.
    assert!((1000..19_000).contains(&reads), "{reads} read");
}

/// Whether `text` reads; it is played if so, and its refusals' places are checked if not.
fn check_damaged(text: &str) -> bool {
    let program = match read(text) {
        Ok(program) => program,
        Err(mistakes) => {
            assert!(!mistakes.is_empty());
            let lines: Vec<&str> = text.split('\n').collect();
            for mistake in &mistakes {
                let length = lines[usize::from(mistake.at.line) - 1].chars().count() as u32;
                let (from, to) = (mistake.at.from, mistake.at.to);
                assert!(1 <= from && from <= to && to <= length, "{mistake:?}");
                assert!(!mistake.said.is_empty(), "{mistake:?}");
            }
            assert!(
                mistakes
                    .windows(2)
                    .all(|pair| pair[0].at.line < pair[1].at.line)
            );
            return false;
        }
    };
    let (emits, _) = Launch {
        step: 1000,
        ..Launch::default()
    }
    .play(&program, 12);
    for emit in emits {
        assert!(program.mark(emit.line, emit.mark).is_some());
        assert_eq!(emit.what, What::Line);
        assert!(!program.line(emit.line).unwrap().lines.is_empty());
    }
    true
}
