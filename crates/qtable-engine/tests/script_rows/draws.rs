//! Whose a draw is: an unnamed one belongs to its row, and a name links rows (decided 2027-01-02).
use super::*;
use qtable_engine::model::{Expression, MessageLine, Place, no_references};

/// Every call that draws, and the most of 64 draws of it that two rows drawing apart may have alike.
const DRAWS: [(&str, usize); 8] = [
    ("pick(0..999)", 5),
    ("rand(0, 1.0)", 5),
    ("shuffle(0..999)", 5),
    ("chance(50)", 48),
    ("truepick(0..999)", 5),
    ("truerand(0, 999)", 5),
    ("trueshuffle(0..999)", 5),
    ("truechance(50)", 48),
];

fn launch() -> Draw {
    Draw {
        seed: 7,
        session: 1,
        ..Draw::default()
    }
}

/// What the row on `line` sends in `beats`, a hit at a time: each message and set as it goes.
fn sent(text: &str, line: u16, beats: u64) -> Vec<Vec<String>> {
    let timed = timed(text, line, beats).into_iter();
    timed.map(|(_, said)| said).collect()
}

/// The same, each hit with its tick.
fn timed(text: &str, line: u16, beats: u64) -> Vec<(u64, Vec<String>)> {
    let program = program(text);
    let (emits, dropped) = Launch::default().play(&program, beats);
    assert_eq!(dropped, 0, "{text}");
    let stretch = Stretch {
        from: BeatTime(0),
        to: BeatTime(beats * BEAT),
        place: None,
        seconds: 0.0,
        tempo: 120.0,
    };
    let of_row = emits.iter().filter(|emit| emit.line == line);
    let hits = of_row.map(|emit| {
        let draw = stretch.draw(launch(), emit.at, &emit.hit);
        let lines = &program.line(line).unwrap().lines;
        let said = lines.iter().map(|line| match line {
            MessageLine::Message(message) => {
                let path = &message.path;
                let address = match path.is_constant() {
                    true => path.address().clone(),
                    false => path.evaluate(&draw, &no_references).unwrap(),
                };
                let args = message.arguments.iter();
                let args = args.map(|arg| arg.evaluate(&draw, &no_references).unwrap());
                format!("{address:?} {:?}", args.collect::<Vec<_>>())
            }
            MessageLine::Setter(setter) => {
                let value = setter.value().evaluate(&draw, &no_references).unwrap();
                format!("{value:?}")
            }
            MessageLine::Comment(text) => panic!("{text}"),
        });
        (emit.at.0, said.collect())
    });
    hits.collect()
}

#[test]
fn two_rows_never_share_an_unnamed_draw() {
    let messages = DRAWS.map(|(draw, most)| (format!("/a {{{draw}}}"), most));
    let others = [
        ("/{pick(0..999)}/on 1".to_owned(), 5),
        ("surface.cue = pick(0..999)".to_owned(), 5),
        ("/a {100 + pick(0..999) * 2}".to_owned(), 5),
    ];
    for (said, most) in messages.into_iter().chain(others) {
        // The first two are alike to the letter, and the third only sends the same.
        let text = format!("x*4 {said}\nx*4 {said}\nx x x x {said}");
        let rows = [1, 2, 3].map(|line| sent(&text, line, 64));
        for (one, other) in [(0, 1), (0, 2), (1, 2)] {
            let pairs = rows[one].iter().zip(&rows[other]);
            let (all, alike) = (pairs.len(), pairs.filter(|(a, b)| a == b).count());
            assert_eq!(all, 64, "{said}");
            assert!(
                alike <= most,
                "{said}: {alike} alike of rows {one} and {other}"
            );
        }
    }
}

#[test]
fn one_rows_lines_share_a_draw() {
    for (draw, _) in DRAWS {
        let text =
            format!("x*4 surface.cue = {draw}\n  surface.cue = {draw}\n  /a {{{draw}}} {{{draw}}}");
        let hits = sent(&text, 1, 16);
        for hit in &hits {
            let value = &hit[0];
            assert_eq!(&hit[1], value, "{draw}");
            assert!(
                hit[2].ends_with(&format!("[{value}, {value}]")),
                "{draw}: {hit:?}"
            );
        }
        assert!(hits.iter().any(|hit| *hit != hits[0]), "{draw}: {hits:?}");
    }
}

/// The first row plays only where its own draw is 5 or more, so that is all it sends.
#[test]
fn a_rows_chance_shares_its_messages_draw_and_no_other_rows() {
    let chance = "chance {floor(pick(0..9) / 5) * 100}";
    let low = |said: &[Vec<String>]| {
        let is_low = |hit: &&Vec<String>| (0..5).any(|n| hit[0].ends_with(&format!("[Int({n})]")));
        said.iter().filter(is_low).count()
    };
    let text = format!("x*4 {chance} /a {{pick(0..9)}}\nx*4 /a {{pick(0..9)}}");
    let played = timed(&text, 1, 64);
    let count = played.len();
    assert!((16..48).contains(&count), "{count}");
    // On those same beats the second sends what it draws, whatever the first drew.
    let mut beside = timed(&text, 2, 64);
    beside.retain(|(at, _)| played.iter().any(|(played, _)| played == at));
    let said =
        |hits: Vec<(u64, Vec<String>)>| hits.into_iter().map(|(_, said)| said).collect::<Vec<_>>();
    let (played, beside) = (said(played), said(beside));
    assert_eq!((low(&played), beside.len()), (0, count));
    assert!(low(&beside) > count / 4, "{} of {count}", low(&beside));
}

#[test]
fn a_name_links_rows_and_lanes() {
    for (one, other) in [
        ("pick(1..9; k)", "pick(1..9; k)"),
        ("truerand(0, 99; k)", "truerand(0, 99; k)"),
        ("shuffle(1..9; k)", "shuffle(1..9; k)"),
        ("10 + pick(1..9; k)", "pick(11..19; k)"),
    ] {
        let text = format!("x*4 /a {{{one}}}\nx*4 chance 100 /a {{{other}}}\nx*4 /a {{{one}}}");
        let first = sent(&text, 1, 16);
        assert_eq!(first, sent(&text, 2, 16), "{one}");
        assert_eq!(first, sent(&text, 3, 16), "{one}");
        // A message lane of the clip on the same beat draws from the same keys.
        let lane = Expression::parse(one, Place::Argument).unwrap();
        for (hit, said) in first.iter().enumerate() {
            let hit = hit as u64;
            let draw = Draw {
                beat: BeatTime(hit * BEAT),
                count: hit,
                ..launch()
            };
            let value = lane.evaluate(&draw).unwrap();
            assert!(
                said[0].ends_with(&format!("[{value:?}]")),
                "{one}: {said:?}"
            );
        }
    }
    // Two names draw apart, in one row too.
    let hits = sent("x*4 /a {pick(0..999; k)} {pick(0..999; l)}", 1, 16);
    let same = |hit: &&Vec<String>| {
        let (_, args) = hit[0].split_once('[').unwrap();
        let (one, other) = args.trim_end_matches(']').split_once(", ").unwrap();
        one == other
    };
    assert!(hits.iter().filter(same).count() < 3, "{hits:?}");
}

#[test]
fn a_rows_draws_hang_on_nothing_outside_it() {
    let row = "x*4 /a {pick(0..999)}";
    let alone = sent(row, 1, 16);
    for (text, line) in [
        (format!("x*4 /b {{pick(0..999)}}\n{row}"), 2),
        (format!("-- a\n\n{row}   -- here"), 3),
        (format!("{row}\n{row}"), 1),
        // Read again, as a set opened again is.
        (row.to_owned(), 1),
    ] {
        assert_eq!(alone, sent(&text, line, 16), "{text}");
    }
}

/// `shuffle` goes by a row's own count, so under one name two rhythms take one order, each at its own pace.
#[test]
fn a_named_shuffle_is_one_order_that_each_row_goes_through_by_its_own_count() {
    let text = "x*4 /a {shuffle(1..9; k)}\nx*2 /a {shuffle(1..9; k)}";
    let (quick, slow) = (sent(text, 1, 8), sent(text, 2, 8));
    assert_eq!(quick[..4], slow[..]);
    assert_ne!(quick[2], slow[1], "both on beat 2");
}

/// A chord's chance is asked once, and each of its notes draws for itself.
#[test]
fn each_note_of_a_chord_draws_its_own() {
    let hits = timed("Dm in 1 /a {pick(0..999)}", 1, 16);
    assert_eq!(hits.len(), 48);
    for chord in hits.chunks(3) {
        assert!(chord.iter().all(|(at, _)| *at == chord[0].0));
        assert!(
            chord.iter().any(|(_, said)| *said != chord[0].1),
            "{chord:?}"
        );
    }
}
