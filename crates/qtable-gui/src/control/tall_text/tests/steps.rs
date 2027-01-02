//! Undo and redo.
use super::*;
use crate::gesture_clock::test::Clock;

const NONE: Modifiers = Modifiers::NONE;
const COMMAND: Modifiers = Modifiers::COMMAND;

impl Bench {
    pub(super) fn undo(&mut self) -> bool {
        self.chord("z", COMMAND)
    }
    fn redo(&mut self) -> bool {
        self.chord("z", COMMAND | Modifiers::SHIFT)
    }
    fn now(&self) -> (String, Cursor) {
        (self.text.text(), self.text.caret())
    }
}

#[test]
fn typing_is_one_step_until_it_pauses_the_caret_moves_or_the_line_ends() {
    let clock = Clock::new();
    let mut bench = Bench::typing("", 0, 0);
    assert!(!bench.undo() && !bench.redo());
    bench.type_in("one two");
    clock.advance(Duration::from_millis(600));
    bench.type_in("!");
    clock.advance(Duration::from_millis(700));
    bench.type_in("ab");
    bench.type_in("\ncd");
    bench.named(Named::ArrowLeft, NONE);
    bench.named(Named::ArrowRight, NONE);
    bench.type_in("e");
    bench.named(Named::Backspace, NONE);
    bench.named(Named::Backspace, NONE);
    let texts = [
        "one two!ab\ncde",
        "one two!ab\ncd",
        "one two!ab\n",
        "one two!ab",
        "one two!",
        "",
    ];
    bench.said.clear();
    for text in texts {
        assert!(bench.undo());
        assert_eq!(bench.text.text(), text);
    }
    assert_eq!(bench.said.len(), texts.len());
    assert!(!bench.undo() && !bench.text.can_undo());
    for text in texts.iter().rev().skip(1) {
        assert!(bench.redo());
        assert_eq!(bench.text.text(), *text);
    }
    assert!(bench.redo());
    assert_eq!(bench.now(), ("one two!ab\nc".into(), caret(1, 1)));
    assert!(!bench.redo());
}

#[test]
fn undo_puts_the_selection_back_and_an_edit_drops_what_was_undone() {
    let mut bench = Bench::new(THREE);
    bench.press_at(0, 6);
    bench.move_to(Bench::letter(1, 4));
    bench.release();
    let before = bench.now();
    bench.type_in("zz");
    let after = bench.now();
    // What took the selection's place and the typing that went on from it are one.
    bench.undo();
    assert_eq!(bench.now(), before);
    bench.redo();
    assert_eq!(bench.now(), after);
    bench.undo();
    bench.named(Named::Delete, NONE);
    assert!(!bench.text.can_redo() && !bench.redo());
    bench.undo();
    assert_eq!(bench.now(), before);
}

#[test]
fn whole_lines_are_put_back_wherever_they_were() {
    for (from, to) in [
        ((0, 0), (1, 0)),
        ((1, 0), (2, 0)),
        ((0, 13), (1, 14)),
        ((0, 0), (2, 9)),
    ] {
        let mut bench = Bench::new(THREE);
        bench.text.hold().place(selected(from, to));
        let text = bench.text.cut();
        assert!(text.is_some());
        let cut = bench.text.text();
        assert!(bench.text.undo());
        assert_eq!(bench.now(), (THREE.into(), selected(from, to)));
        assert!(bench.text.redo());
        assert_eq!(bench.text.text(), cut);
        bench.text.paste(&text.unwrap());
        assert_eq!(bench.text.text(), THREE);
        bench.text.undo();
        bench.text.undo();
        assert_eq!(bench.text.text(), THREE);
        assert!(!bench.text.can_undo());
        bench.board.0 = None;
    }
}

#[test]
fn lines_replaced_and_lines_moved_in_are_one_step_each() {
    let mut bench = Bench::typing(THREE, 1, 6);
    let before = bench.now();
    bench.text.replace_lines(1..2, "-- x.x.  /hat 0.5");
    bench.chord("a", COMMAND);
    bench.named(Named::Tab, NONE);
    assert!(bench.text.undo() && bench.text.undo());
    assert_eq!(bench.now(), before);
    assert!(!bench.text.can_undo());
}

#[test]
fn what_changes_nothing_is_no_step_and_isn_t_told() {
    let mut bench = Bench::typing("ab", 0, 0);
    bench.named(Named::Backspace, NONE);
    bench.named(Named::ArrowRight, Modifiers::SHIFT);
    bench.type_in("a");
    bench.board.0 = Some(String::new());
    bench.chord("v", COMMAND);
    assert_eq!(
        (bench.now(), bench.said.len()),
        (("ab".into(), caret(0, 1)), 0)
    );
    assert!(!bench.text.can_undo());
}

#[test]
fn settling_and_another_text_drop_the_steps() {
    let lines = "one\n".repeat(50);
    let mut bench = Bench::typing(&lines, 9, 3);
    bench.type_in("!");
    bench.text.settle();
    assert!(!bench.text.can_undo());
    // Typing goes on in a step of its own.
    bench.type_in("?");
    bench.undo();
    assert_eq!(bench.text.line(9), "one!");
    let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 };
    bench.mouse(mouse::Event::WheelScrolled { delta });
    let sight = bench.text.held().in_sight();
    bench.text.set_text(&"é\n".repeat(50));
    assert!(!bench.text.can_undo() && !bench.text.can_redo());
    assert_eq!(bench.text.caret(), caret(9, 2));
    assert_eq!(bench.text.held().in_sight(), sight);
    bench.text.set_text("x");
    assert_eq!(bench.now(), ("x".into(), caret(0, 1)));
    assert_eq!(bench.text.line_count(), 1);
}

/// Edits without a plan: every one is taken back exactly, and made again.
#[test]
fn any_row_of_edits_goes_back_to_the_start_and_forward_again() {
    for seed in 1..=12_u64 {
        let mut dice = seed;
        let mut roll = |sides: u64| {
            dice = dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(seed);
            (dice >> 33) % sides
        };
        let mut bench = Bench::typing(THREE, 1, 3);
        bench.board.0 = Some("x..x  /kick 1\n\nx".into());
        for _ in 0..80 {
            let held = [NONE, Modifiers::SHIFT][roll(2) as usize];
            match roll(12) {
                0 => bench.type_in("x"),
                1 => bench.type_in("\n"),
                2 => _ = bench.named(Named::Backspace, NONE),
                3 => _ = bench.named(Named::Delete, NONE),
                4 => _ = bench.named(Named::Tab, held),
                5 => _ = bench.chord("v", COMMAND),
                6 => _ = bench.chord("x", COMMAND),
                7 => _ = bench.named(Named::ArrowUp, held),
                8 => _ = bench.named(Named::ArrowDown, held),
                9 => _ = bench.named(Named::ArrowLeft, held),
                10 => _ = bench.named(Named::End, held),
                _ => bench.type_in("é "),
            }
        }
        let end = bench.text.text();
        let mut texts = vec![end];
        while bench.undo() {
            texts.push(bench.text.text());
        }
        assert!(texts.len() > 10, "seed {seed}");
        assert_eq!(texts.last().unwrap(), THREE, "seed {seed}");
        for text in texts.iter().rev().skip(1) {
            assert!(bench.redo());
            assert_eq!(&bench.text.text(), text, "seed {seed}");
        }
        assert!(!bench.redo());
    }
}

/// `cargo test --release -- --ignored a_key_in_two_thousand_lines --nocapture`, on a quiet machine.
#[test]
#[ignore = "a measure"]
fn what_a_key_in_two_thousand_lines_costs() {
    let line = "x..x x..x  /kick 1 0.5 {vel}  -- a note";
    let text = vec![line; 2000].join("\n");
    let mut bench = Bench::typing(&text, 0, 5);
    bench.coloured = true;
    bench.text.hold().place(caret(1000, 5));
    for (name, key, letter) in [
        ("a letter", Key::Character("x".into()), Some("x")),
        ("a letter back", Key::Named(Named::Backspace), None),
        ("a new line", Key::Named(Named::Enter), None),
        ("a line joined", Key::Named(Named::Backspace), None),
    ] {
        let (mut all, mut edits) = (vec![], vec![]);
        for _ in 0..200 {
            // The edit and its step alone, then the whole event, the page laid out around it.
            let ask = match (&key, letter) {
                (_, Some(letter)) => super::super::keys::Ask::Type(letter.into()),
                (Key::Named(Named::Enter), _) => super::super::keys::Ask::Return,
                _ => super::super::keys::Ask::Delete(None),
            };
            let start = Instant::now();
            super::super::keys::perform(ask, &mut bench.text.hold(), &mut Board::default());
            edits.push(start.elapsed().as_secs_f64() * 1e3);
            let start = Instant::now();
            bench.key(key.clone(), NONE, letter);
            all.push(start.elapsed().as_secs_f64() * 1e3);
        }
        for (what, mut times) in [("edit and step", edits), ("whole event", all)] {
            times.sort_by(f64::total_cmp);
            let mean = times.iter().sum::<f64>() / times.len() as f64;
            println!(
                "{name}, {what}: mean {mean:.3} ms, middle {:.3}, 99 of 100 under {:.3}, most {:.3}",
                times[100], times[198], times[199]
            );
        }
    }
}
