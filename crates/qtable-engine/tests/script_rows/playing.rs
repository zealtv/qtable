//! What plays: chances, controls, and what is dropped past a limit.
use super::*;
use qtable_engine::model::{Expression, Place};
use qtable_engine::script::{Hit, MAX_EMITS, Ramp, What};
use std::collections::BTreeSet;

/// The ticks at which the row on `line` plays.
fn times(emits: &[Emit], line: u16) -> Vec<u64> {
    emits
        .iter()
        .filter(|emit| emit.line == line)
        .map(|emit| emit.at.0)
        .collect()
}

#[test]
fn a_rows_chances_are_its_own() {
    let launch = Launch::default();
    let plays = |text: &str, line| times(&launch.play(&program(text), 64).0, line);
    let row = "xxxxxxxx chance 50 /hat \"a  b\"";
    let alone = plays(row, 1);
    assert!((40..88).contains(&alone.len()), "{}", alone.len());
    // Nothing outside the row moves its draws, nor its own spacing or comments.
    for (text, line) in [
        (format!("x... chance 50 /kick 1\n{row}"), 2),
        (format!("-- hats\n\ncontrol busy 0.5\n{row} -- here"), 4),
        ("  xxxxxxxx   chance\t50    /hat   \"a  b\"  ".to_owned(), 1),
        (format!("{row}\n{row}"), 1),
    ] {
        assert_eq!(alone, plays(&text, line), "{text}");
    }
    // Anything the row says does, and so does a row above spelled just the same.
    for (text, line) in [
        ("xxxxxxxx chance 50 /hat \"a b\"".to_owned(), 1),
        ("xxxxxxxx chance 50 /bell \"a  b\"".to_owned(), 1),
        (format!("{row}\n  /more 1"), 1),
        (format!("{row}\n{row}"), 2),
    ] {
        assert_ne!(alone, plays(&text, line), "{text}");
    }
    // No pass repeats the one before, and another launch draws afresh.
    let bars: BTreeSet<Vec<u64>> = (0..16)
        .map(|bar| {
            let of_bar = alone.iter().filter(|at| **at / (4 * BEAT) == bar);
            of_bar.map(|at| at % (4 * BEAT)).collect()
        })
        .collect();
    assert!(bars.len() > 12, "{bars:?}");
    let text = program(row);
    let on = |origin, session| {
        let launch = Launch {
            origin,
            session,
            ..Launch::default()
        };
        times(&launch.play(&text, 64).0, 1)
    };
    assert_ne!(alone, on(4 * BEAT, 1));
    // The same launch in the set opened again plays the same.
    assert_eq!(alone, on(0, 2));
}

#[test]
fn chances_come_out_as_often_as_they_say() {
    let text = program(
        "xxxx chance 70 /a 1\n????  /b 1\n???? chance 70 /c 1\nx?x? chance 0 /d 1\nxxxx chance 100 /e 1\nxxxx chance 2.5 /f 1",
    );
    let launch = Launch {
        tempo: 30.0,
        ..Launch::default()
    };
    let (emits, dropped) = launch.play(&text, 4000);
    assert_eq!(dropped, 0);
    for (line, share) in [
        (1, 0.7),
        (2, 0.5),
        (3, 0.35),
        (4, 0.0),
        (5, 1.0),
        (6, 0.025),
    ] {
        let got = times(&emits, line).len() as f64 / 4000.0;
        assert!(
            (got - share).abs() < 0.03,
            "line {line}: {got}, not {share}"
        );
    }
    // A chord comes whole or not at all.
    let chords = Launch::default()
        .play(&program("Dm Am chance 50 /pad {hit.note}"), 400)
        .0;
    let mut at: Vec<u64> = times(&chords, 1);
    assert_eq!(at.len() % 3, 0);
    at.dedup();
    assert_eq!(at.len() * 3, chords.len());
    assert!((60..140).contains(&at.len()), "{}", at.len());
}

#[test]
fn a_chance_reads_a_control() {
    let text = program(
        "control busy 70 0..100\nxxxx chance {surface.busy} /a 1\nx /b {surface.gone}\n  surface.busy += 1",
    );
    let reads: Vec<_> = text
        .reads()
        .iter()
        .map(|n| (n.name.text(), n.control, n.read, n.set))
        .collect();
    assert_eq!(
        reads,
        [
            ("surface.busy".to_owned(), Some(0), true, true),
            ("surface.gone".to_owned(), None, true, false),
        ]
    );
    let busy = &text.controls()[0];
    assert_eq!((&*busy.name, busy.line), ("busy", 1));
    assert_eq!(busy.default(None), Some(OscArgument::Int(70)));
    let count = |busy: Option<OscArgument>| {
        let launch = Launch {
            controls: vec![busy, None],
            ..Launch::default()
        };
        times(&launch.play(&text, 400).0, 2).len()
    };
    assert_eq!(count(Some(OscArgument::Int(0))), 0);
    assert_eq!(count(Some(OscArgument::Int(250))), 400);
    assert!((60..140).contains(&count(Some(OscArgument::Float(25.0)))));
    // A control there isn't: the hit is skipped.
    assert_eq!(count(None), 0);
}

#[test]
fn the_lower_lines_are_dropped_first() {
    // 300 hits on one tick.
    let text = program(&"x /a 1\n".repeat(300));
    let (emits, dropped) = Launch::default().play(&text, 1);
    assert_eq!((emits.len(), dropped), (MAX_EMITS, 300 - MAX_EMITS as u32));
    assert!(emits.iter().map(|emit| emit.line).eq(1..=MAX_EMITS as u16));
    // 960 and then 240 a second, where 1000 may go: the upper row keeps all of its own.
    let text = program("x*480 in 1 /a 1\nx*120 in 1 /b 1");
    let launch = Launch {
        step: 40,
        ..Launch::default()
    };
    let (emits, dropped) = launch.play(&text, 40);
    assert_eq!(times(&emits, 1).len(), 480 * 40);
    let lower = times(&emits, 2).len() as u32;
    // 40 a second of 20 seconds, and the burst.
    assert!((1050..=1057).contains(&lower), "{lower}");
    assert_eq!(lower + dropped, 120 * 40);
}

#[test]
fn too_many_a_second_are_held_to_the_rate() {
    let text = program("x*960 in 1 /a 1\nx*960 in 1 /b 1");
    for step in [7, 40, 240, 1920] {
        let launch = Launch {
            step,
            ..Launch::default()
        };
        let (emits, dropped) = launch.play(&text, 20);
        assert_eq!(emits.len() as u32 + dropped, 2 * 960 * 20, "by {step}");
        // 10 seconds: the burst, and 1000 in each, unless a long stretch holds fewer.
        let most = if step == 1920 { 10 * MAX_EMITS } else { 10_256 };
        let least = most - most / 50;
        assert!(
            (least..=most).contains(&emits.len()),
            "{} by {step}",
            emits.len()
        );
    }
    // Each output a track sends to takes its own.
    let twice = Launch {
        step: 40,
        outputs: Outputs {
            count: 2,
            frames: 60.0,
        },
        ..Launch::default()
    };
    let sent = twice.play(&text, 20).0.len();
    assert!((5000..=5128).contains(&sent), "{sent}");
}

#[test]
fn ramps_are_paid_before_hits_and_dropped_whole() {
    // 30 a second each: 33 of 40 may run at once, the upper ones.
    let ramps = "0>1 . in 40 /r {hit.value}\n".repeat(40);
    let launch = Launch {
        step: 40,
        ..Launch::default()
    };
    let (emits, dropped) = launch.play(&program(&ramps), 20);
    assert_eq!((emits.len(), dropped), (33, 7));
    assert!(emits.iter().map(|emit| emit.line).eq(1..=33));
    // What they leave is the hits': 10 a second of 1000.
    let (emits, _) = launch.play(&program(&format!("{ramps}x*240 in 1 /a 1")), 20);
    let hits = times(&emits, 41).len();
    assert!((100..=300).contains(&hits), "{hits}");
}

#[test]
fn a_turn_takes_only_what_is_in_its_stretch() {
    let text = program("x /a 1");
    let stretch = Stretch {
        from: BeatTime(100),
        to: BeatTime(200),
        place: None,
        seconds: 0.0,
        tempo: 120.0,
    };
    let mut run = Run::new(&Draw::default());
    let mut turn = Turn::new(&*text, stretch, &[], Draw::default(), ONE_OUTPUT, &mut run);
    assert_ne!(turn.random(), turn.random());
    let emit = |at, args| Emit {
        at: BeatTime(at),
        line: 1,
        mark: 0,
        hit: Hit::default(),
        what: What::Message {
            piece: "/a".into(),
            args: vec![OscArgument::Int(1); args],
        },
    };
    for (at, args) in [(99, 0), (200, 0), (150, 513), (199, 512), (100, 1)] {
        turn.emit(emit(at, args));
    }
    let (emits, dropped) = turn.finish();
    assert_eq!(dropped, 3);
    assert_eq!(emits, [emit(100, 1), emit(199, 512)]);
}

#[test]
fn a_ramp_keeps_both_its_ends() {
    for smooth in [false, true] {
        let ramp = Ramp { to: 0.1, smooth };
        assert_eq!((ramp.at(0.7, 0.0), ramp.at(0.7, 1.0)), (0.7, 0.1));
    }
}

#[test]
fn only_a_row_reads_what_a_row_lends() {
    for read in [
        "hit.note",
        "hit.value",
        "hit.length",
        "hit.level",
        "hit.level * 2",
    ] {
        assert!(Expression::parse(read, Place::Argument).is_err(), "{read}");
        program(&format!("key c major\n1 2 /a {{{read}}}"));
    }
}

/// A clip that took over from one at half speed counts from before the set's first beat.
#[test]
fn an_origin_before_the_first_beat_draws_and_reads_the_beat_itself() {
    let text = program("x /a 1");
    let heard = |origin: i64, from: u64| {
        let stretch = Stretch {
            from: BeatTime(from),
            to: BeatTime(from + BEAT),
            place: None,
            seconds: 0.0,
            tempo: 120.0,
        };
        let launch = Draw {
            seed: 7,
            beat: BeatTime(origin as u64),
            ..Draw::default()
        };
        let mut run = Run::new(&launch);
        let turn = Turn::new(&*text, stretch, &[], launch, ONE_OUTPUT, &mut run);
        let draw = turn.draw(BeatTime(from), &Hit::default());
        let chance = turn.chance(5, BeatTime(from), 0);
        (draw.beat, draw.time.set_beat, chance.to_bits())
    };
    let before = heard(-(3 * BEAT as i64), 5 * BEAT);
    assert_eq!((before.0, before.1), (BeatTime(2 * BEAT), 2.0));
    assert_eq!(before, heard(0, 2 * BEAT));
}
