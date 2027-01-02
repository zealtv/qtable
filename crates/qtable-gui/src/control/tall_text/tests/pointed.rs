//! What the page says is asked about, as the pointer and the caret move.
use super::*;

const NONE: Modifiers = Modifiers::NONE;

fn under(line: usize, column: usize) -> Pointed {
    Pointed::At(Letter {
        line,
        column,
        caret: false,
    })
}

fn caret(line: usize, column: usize) -> Pointed {
    Pointed::At(Letter {
        line,
        column,
        caret: true,
    })
}

impl Bench {
    fn pointing(text: &str) -> Self {
        let mut bench = Self::new(text);
        bench.points = true;
        bench
    }

    /// What was said to be asked about since this was last called.
    fn pointed(&mut self) -> Vec<Pointed> {
        let said = std::mem::take(&mut self.said).into_iter();
        said.filter_map(|said| match said {
            Said::Point(at) => Some(at),
            _ => None,
        })
        .collect()
    }

    fn drawn(&mut self) {
        let now = std::time::Instant::now();
        self.send(Event::Window(window::Event::RedrawRequested(now)));
    }
}

#[test]
fn the_last_to_move_is_asked_about() {
    let mut bench = Bench::pointing("x... /kick 1\nsecond");
    bench.move_to(Bench::letter(0, 6));
    assert_eq!(bench.pointed(), [under(0, 6)]);
    // Within the letter, and as the page is drawn, nothing is news.
    bench.move_to(Bench::letter(0, 6) + Vector::new(2.0, 1.0));
    bench.drawn();
    assert_eq!(bench.pointed(), []);
    bench.click(1, 2);
    assert_eq!(bench.pointed(), [caret(1, 2)]);
    bench.named(Named::ArrowRight, NONE);
    assert_eq!(bench.pointed(), [caret(1, 3)]);
    bench.move_to(Bench::letter(0, 0));
    assert_eq!(bench.pointed(), [under(0, 0)]);
    bench.type_in("d");
    assert_eq!(bench.pointed(), [caret(1, 4)]);
}

#[test]
fn the_page_beside_its_lines_is_said_as_such_and_leaving_it_too() {
    let mut bench = Bench::pointing("x... /kick 1\nsecond");
    // Right of a line is its end.
    bench.move_to(Bench::letter(1, 30));
    bench.move_to(Bench::letter(5, 3));
    bench.move_to(Point::new(AT.x + 3.0, Bench::letter(0, 0).y));
    bench.move_to(Bench::letter(0, 1));
    bench.move_to(Point::ORIGIN);
    assert_eq!(
        bench.pointed(),
        [under(1, 6), Pointed::Page, under(0, 1), Pointed::Left]
    );
    // The caret keeps the keys, and is asked about again as it moves.
    bench.move_to(Bench::letter(0, 3));
    bench.click(0, 3);
    bench.pointed();
    bench.move_to(Point::ORIGIN);
    assert_eq!(bench.pointed(), [Pointed::Left]);
    bench.named(Named::ArrowLeft, NONE);
    assert_eq!(bench.pointed(), [caret(0, 2)]);
}

#[test]
fn a_column_counts_bytes() {
    let mut bench = Bench::pointing("-- é /a");
    bench.move_to(Bench::letter(0, 4));
    assert_eq!(bench.pointed(), [under(0, 5)]);
}

#[test]
fn the_list_of_names_has_the_word_while_it_is_open() {
    let mut bench = Bench::pointing("/a ");
    bench.offers = true;
    bench.click(0, 3);
    bench.pointed();
    bench.type_in("{");
    assert_eq!(bench.pointed(), [caret(0, 4)]);
    bench.type_in("ve");
    bench.move_to(Bench::letter(0, 1));
    assert_eq!(bench.pointed(), []);
    bench.named(Named::Escape, NONE);
    bench.drawn();
    assert_eq!(bench.pointed().last(), Some(&caret(0, 6)));
}

#[test]
fn nothing_is_asked_about_under_a_menu() {
    let mut bench = Bench::pointing("x... /kick 1");
    bench.quiet = true;
    bench.move_to(Bench::letter(0, 1));
    assert_eq!(bench.pointed(), []);
}
