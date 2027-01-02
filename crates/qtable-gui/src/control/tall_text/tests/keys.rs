//! What each key does to the text.
use super::*;

const COMMAND: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const MAC: bool = cfg!(target_os = "macos");
/// The key that goes by words.
const WORD: Modifiers = if MAC { Modifiers::ALT } else { Modifiers::CTRL };

#[test]
fn the_caret_goes_by_words_to_line_ends_and_to_the_text_s_ends() {
    let mut bench = Bench::typing("one two\nthree\nfour five", 1, 2);
    bench.named(Named::ArrowRight, WORD);
    assert_eq!(bench.text.caret(), caret(1, 5));
    bench.named(Named::ArrowLeft, WORD);
    assert_eq!(bench.text.caret(), caret(1, 0));
    bench.named(Named::End, Modifiers::NONE);
    assert_eq!(bench.text.caret(), caret(1, 5));
    bench.named(Named::Home, SHIFT);
    assert_eq!(bench.text.caret(), selected((1, 5), (1, 0)));
    let (first, last) = if MAC {
        bench.named(Named::ArrowRight, COMMAND);
        assert_eq!(bench.text.caret(), caret(1, 5));
        bench.named(Named::ArrowLeft, COMMAND);
        assert_eq!(bench.text.caret(), caret(1, 0));
        (Named::ArrowUp, Named::ArrowDown)
    } else {
        (Named::Home, Named::End)
    };
    bench.named(last, COMMAND);
    assert_eq!(bench.text.caret(), caret(2, 9));
    bench.named(first, COMMAND | SHIFT);
    assert_eq!(bench.text.caret(), selected((2, 9), (0, 0)));
    assert!(bench.said.is_empty());
}

#[test]
fn words_and_lines_are_deleted_back_and_forward() {
    let mut bench = Bench::typing("one two three\nfour", 0, 7);
    bench.named(Named::Backspace, WORD);
    assert_eq!(bench.text.held().line(0), "one  three");
    bench.named(Named::Delete, WORD);
    assert_eq!(bench.text.held().line(0), "one ");
    if MAC {
        bench.named(Named::Backspace, COMMAND);
        assert_eq!(bench.text.text(), "\nfour");
        // At the line's start there is nothing to take, and it isn't told as a change.
        bench.said.clear();
        assert!(bench.named(Named::Backspace, COMMAND));
        assert_eq!(
            (bench.text.text().as_str(), bench.said.len()),
            ("\nfour", 0)
        );
    }
    // A selection goes, and no more than it.
    let mut bench = Bench::typing("one two", 0, 3);
    bench.named(Named::ArrowLeft, SHIFT);
    bench.named(Named::Backspace, WORD);
    assert_eq!(bench.text.text(), "on two");
}

#[test]
fn tab_puts_two_spaces_in_and_shift_tab_takes_two_from_the_line_s_start() {
    let mut bench = Bench::typing("ab\n   cd", 0, 1);
    bench.named(Named::Tab, Modifiers::NONE);
    assert_eq!(bench.text.held().line(0), "a  b");
    bench.named(Named::Tab, SHIFT);
    assert_eq!(bench.text.held().line(0), "a  b");
    bench.click(1, 4);
    bench.named(Named::Tab, SHIFT);
    assert_eq!(
        (bench.text.held().line(1), bench.text.caret()),
        (" cd", caret(1, 2))
    );
    bench.named(Named::Tab, SHIFT);
    bench.said.clear();
    bench.named(Named::Tab, SHIFT);
    assert_eq!((bench.text.held().line(1), bench.said.len()), ("cd", 0));
}

#[test]
fn tab_over_several_lines_moves_them_and_keeps_them_selected() {
    let mut bench = Bench::typing("ab\n\ncd\nef", 0, 1);
    bench.named(Named::ArrowDown, SHIFT);
    bench.named(Named::ArrowDown, SHIFT);
    bench.named(Named::Tab, Modifiers::NONE);
    assert_eq!(bench.text.text(), "  ab\n\n  cd\nef");
    let held = bench.text.caret();
    assert_eq!((held.position.line, held.selection.unwrap().line), (2, 0));
    bench.named(Named::Tab, SHIFT);
    assert_eq!(bench.text.text(), "ab\n\ncd\nef");
}

#[test]
fn lines_are_replaced_whole_and_the_caret_keeps_its_letter() {
    let bench = Bench::typing(THREE, 1, 6);
    bench.text.replace_lines(1..2, "-- x.x.  /hat 0.5");
    assert_eq!(
        bench.text.text(),
        "x..x  /kick 1\n-- x.x.  /hat 0.5\n-- a note"
    );
    assert_eq!(bench.text.caret(), caret(1, 9));
    bench.text.replace_lines(0..3, "");
    assert_eq!(
        (bench.text.text().as_str(), bench.text.caret()),
        ("", caret(0, 0))
    );
    bench.text.replace_lines(0..9, "é\nb");
    assert_eq!(bench.text.text(), "é\nb");
}

#[test]
fn a_letter_types_whatever_makes_it_and_a_chord_types_none() {
    let mut bench = Bench::typing("", 0, 0);
    for letter in ["0", "b", "/", "é", "?", "B"] {
        assert!(bench.chord(letter, Modifiers::NONE), "{letter}");
    }
    assert_eq!(bench.text.text(), "0b/é?B");
    // Option types letters of its own on a Mac; Alt elsewhere is the window's.
    let option = bench.key(Key::Character("1".into()), Modifiers::ALT, Some("¡"));
    assert_eq!(option, MAC);
    let text = if MAC { "0b/é?B¡" } else { "0b/é?B" };
    assert_eq!(bench.text.text(), text);
    // The window's own chords pass.
    for (letter, modifiers) in [
        ("s", COMMAND),
        ("s", COMMAND | SHIFT),
        ("n", COMMAND),
        ("o", COMMAND),
        (",", COMMAND),
        ("k", COMMAND),
        ("m", COMMAND),
        ("t", COMMAND),
        ("i", COMMAND),
        ("b", COMMAND | Modifiers::ALT),
    ] {
        assert!(!bench.chord(letter, modifiers), "{letter} {modifiers:?}");
    }
    // Those of the grid behind stay here, and do nothing.
    for (letter, modifiers) in [
        ("d", COMMAND),
        ("r", COMMAND),
        ("g", COMMAND),
        ("g", COMMAND | SHIFT),
        ("e", COMMAND),
        ("m", COMMAND | SHIFT),
    ] {
        assert!(bench.chord(letter, modifiers), "{letter} {modifiers:?}");
    }
    assert!(!bench.named(Named::F5, Modifiers::NONE));
    assert_eq!(bench.text.text(), text);
}

#[test]
#[cfg(target_os = "macos")]
fn the_control_keys_of_a_mac_move_and_delete() {
    let mut bench = Bench::typing("abcd", 0, 2);
    for (letter, at) in [("a", 0), ("f", 1), ("e", 4), ("b", 3)] {
        assert!(bench.key(
            Key::Character(letter.into()),
            Modifiers::CTRL,
            Some("\u{1}")
        ));
        assert_eq!(bench.text.caret(), caret(0, at), "{letter}");
    }
    bench.chord("h", Modifiers::CTRL);
    bench.chord("d", Modifiers::CTRL);
    assert_eq!(bench.text.text(), "ab");
    assert!(!bench.chord("x", Modifiers::CTRL));
}

#[test]
fn escape_gives_the_keys_back_and_keeps_the_text_and_the_selection() {
    let mut bench = Bench::typing(THREE, 0, 0);
    bench.chord("!", Modifiers::NONE);
    bench.named(Named::ArrowRight, SHIFT);
    let held = (bench.text.text(), bench.text.caret());
    assert!(bench.named(Named::Escape, Modifiers::NONE));
    assert!(!bench.chord("x", Modifiers::NONE));
    assert!(!bench.named(Named::Escape, Modifiers::NONE));
    assert_eq!((bench.text.text(), bench.text.caret()), held);
}
