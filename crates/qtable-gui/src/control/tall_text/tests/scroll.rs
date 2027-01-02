//! What is in sight of a text longer or wider than the page, and what the pointer selects in it.
use super::*;

const NONE: Modifiers = Modifiers::NONE;

fn lines(count: usize) -> String {
    let lines: Vec<_> = (0..count).map(|line| format!("line {line}")).collect();
    lines.join("\n")
}

impl Bench {
    /// Whether the caret is drawn whole.
    fn shows_caret(&self) -> bool {
        let held = self.text.held();
        let page = Page::new(
            Rectangle::new(Point::ORIGIN + AT, self.size),
            &LIVE_DARK,
            held.along(),
        );
        draw::caret_at(&held, &page, &LIVE_DARK)
            .is_some_and(|caret| caret.width >= 1.0 && caret.height == TALL_TEXT_ROW)
    }

    fn redraw(&mut self, at: Instant) {
        self.send(Event::Window(window::Event::RedrawRequested(at)));
    }

    pub(super) fn press_again(&mut self) {
        self.mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    }
}

#[test]
fn a_long_line_is_not_wrapped_and_the_caret_stays_in_sight() {
    let mut bench = Bench::typing("", 0, 0);
    for letter in 0..120 {
        bench.chord("x", NONE);
        assert!(bench.shows_caret(), "{letter}");
    }
    assert_eq!(bench.text.held().line_count(), 1);
    let along = bench.text.held().along();
    assert!(along > 400.0, "{along}");
    // Going back scrolls only once the caret comes to the edge.
    bench.named(Named::ArrowLeft, NONE);
    assert_eq!(bench.text.held().along(), along);
    for _ in 0..119 {
        bench.named(Named::ArrowLeft, NONE);
        assert!(bench.shows_caret());
    }
    assert_eq!(bench.text.held().along(), 0.0);
    bench.named(Named::End, NONE);
    assert!(bench.shows_caret() && bench.text.held().along() > 400.0);
    bench.named(Named::Enter, NONE);
    assert_eq!(bench.text.held().along(), 0.0);
}

#[test]
fn a_click_lands_on_the_letter_under_it_however_far_the_text_is_scrolled() {
    let mut bench = Bench::new(&"x".repeat(120));
    bench.pointer = Bench::letter(0, 5);
    let wheel = |x| mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x, y: 0.0 },
    };
    bench.mouse(wheel(-10.0 * LETTER));
    bench.click(0, 5);
    assert_eq!(bench.text.caret(), caret(0, 15));
    // It stops a little past the longest line, and at the start.
    bench.mouse(wheel(-9000.0));
    let (along, most) = (bench.text.held().along(), 120.0 * LETTER);
    assert!(along < most && along > most - SIZE.width, "{along}");
    bench.mouse(wheel(9000.0));
    assert_eq!(bench.text.held().along(), 0.0);
    // A text narrower than the page doesn't move.
    let mut bench = Bench::new("short");
    bench.pointer = Bench::letter(0, 2);
    bench.mouse(wheel(-50.0));
    assert_eq!(bench.text.held().along(), 0.0);
}

#[test]
fn every_way_of_moving_keeps_the_caret_s_line_in_sight() {
    let mut bench = Bench::typing(&lines(100), 0, 0);
    for (key, line) in [
        (Named::PageDown, 12),
        (Named::PageDown, 24),
        (Named::PageUp, 12),
    ] {
        bench.named(key, NONE);
        let at = bench.text.caret().position.line;
        assert!(at.abs_diff(line) <= 2, "{key:?}: {at}");
        assert!(bench.shows_caret());
    }
    for _ in 0..30 {
        bench.named(Named::ArrowDown, NONE);
        assert!(bench.shows_caret());
    }
    for _ in 0..40 {
        bench.named(Named::ArrowUp, NONE);
        assert!(bench.shows_caret());
    }
}

#[test]
fn a_double_click_selects_a_word_and_a_triple_one_its_line() {
    let mut bench = Bench::new("one two_2  /kick\nnext");
    // The right half of the word's last letter is still the word.
    bench.pointer = Bench::letter(0, 8) + Vector::new(LETTER * 0.7, 0.0);
    bench.press_again();
    bench.press_again();
    assert_eq!(bench.text.caret(), selected((0, 4), (0, 9)));
    bench.press_again();
    assert_eq!(bench.text.caret(), selected((0, 0), (0, 16)));
    bench.release();
    // Spaces go together, and marks.
    for (byte, from, to) in [(10, 9, 11), (11, 11, 12), (14, 12, 16), (40, 12, 16)] {
        let mut bench = Bench::new("one two_2  /kick\nnext");
        bench.press_at(0, byte);
        bench.press_again();
        assert_eq!(bench.text.caret(), selected((0, from), (0, to)), "{byte}");
    }
    // An empty line has no word.
    let mut bench = Bench::new("");
    bench.press_at(0, 0);
    bench.press_again();
    assert_eq!(bench.text.caret(), caret(0, 0));
}

#[test]
fn a_double_click_doesn_t_scroll_and_dragging_on_takes_whole_words() {
    let mut bench = Bench::new(&lines(100));
    bench.pointer = Bench::letter(0, 0);
    let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -5.0 };
    bench.mouse(mouse::Event::WheelScrolled { delta });
    assert_eq!(bench.text.held().in_sight(), 20..32);
    for _ in 0..2 {
        bench.press_at(5, 1);
        bench.press_again();
        assert_eq!(bench.text.caret(), selected((25, 0), (25, 4)));
        assert_eq!(bench.text.held().in_sight(), 20..32);
        bench.move_to(Bench::letter(6, 5));
        assert_eq!(bench.text.caret(), selected((25, 0), (26, 7)));
        bench.move_to(Bench::letter(4, 6));
        assert_eq!(bench.text.caret(), selected((25, 4), (24, 5)));
        bench.release();
        // So the next press begins afresh.
        bench.click(11, 30);
    }
}

#[test]
fn a_press_with_shift_selects_from_the_caret() {
    let mut bench = Bench::typing(THREE, 0, 2);
    let shift = |down| {
        let held = if down { Modifiers::SHIFT } else { NONE };
        Event::Keyboard(keyboard::Event::ModifiersChanged(held))
    };
    bench.send(shift(true));
    bench.click(1, 4);
    assert_eq!(bench.text.caret(), selected((0, 2), (1, 4)));
    bench.click(0, 9);
    assert_eq!(bench.text.caret(), selected((0, 2), (0, 9)));
    bench.send(shift(false));
    bench.click(2, 4);
    assert_eq!(bench.text.caret(), caret(2, 4));
}

#[test]
fn a_drag_held_below_the_page_scrolls_a_row_at_a_time() {
    let mut bench = Bench::new(&lines(40));
    bench.press_at(3, 2);
    bench.move_to(Bench::letter(20, 2));
    // To the page's edge at once, and on from there by the clock, however the pointer shakes.
    assert_eq!(bench.text.caret(), selected((3, 2), (11, 2)));
    bench.move_to(Bench::letter(21, 2));
    assert_eq!(bench.text.caret().position.line, 11);
    let start = Instant::now() + DRAG_ROW;
    for row in 0..3 {
        bench.redraw(start + DRAG_ROW * row);
        // One that comes early does nothing.
        bench.redraw(start + DRAG_ROW * row + DRAG_ROW / 4);
        assert_eq!(bench.text.caret().position.line, 12 + row as usize);
        assert!(bench.shows_caret());
    }
    for row in 3..60 {
        bench.redraw(start + DRAG_ROW * row);
    }
    assert_eq!(bench.text.caret(), selected((3, 2), (39, 2)));
    bench.release();
    bench.redraw(start + DRAG_ROW * 90);
    assert_eq!(bench.text.caret(), selected((3, 2), (39, 2)));
}
