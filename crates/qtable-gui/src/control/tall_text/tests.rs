//! The widget laid out and sent real events, as the window sends them.
use super::*;
use crate::control::LIVE_DARK;
use crate::style::detail::{TALL_TEXT_GUTTER, TALL_TEXT_INSET, TALL_TEXT_ROW};
use iced::advanced::clipboard;
use iced::advanced::text::editor::{Cursor, Position};
use iced::keyboard::{self, Key, key::Named};
use iced::keyboard::{Location, Modifiers};
use iced::{Point, Vector};

mod app;
mod colour;
mod damaged;
mod keys;
mod lit;
mod names;
mod pictures;
mod pointed;
mod rest;
mod scroll;
mod steps;

/// Twelve rows, and a little more.
const SIZE: Size = Size::new(400.0, 12.0 * TALL_TEXT_ROW + 11.0);
const WINDOW: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 900.0,
    height: 900.0,
};
/// Where the page stands on the window.
const AT: Vector = Vector::new(20.0, 40.0);
/// A letter's advance, near enough to aim at one.
const LETTER: f32 = 7.2246;

#[derive(Debug, Clone, PartialEq)]
enum Said {
    Changed,
    Taken,
    Menu(Point),
    /// The name lit in the list, or that it closed.
    Lit(Option<String>),
    Point(Pointed),
}

#[derive(Default)]
struct Board(Option<String>);
impl Clipboard for Board {
    fn read(&self, _: clipboard::Kind) -> Option<String> {
        self.0.clone()
    }
    fn write(&mut self, _: clipboard::Kind, text: String) {
        self.0 = Some(text);
    }
}

/// A page on a window, kept from event to event as the app and iced keep it.
struct Bench {
    text: TallText,
    tree: Tree,
    size: Size,
    coloured: bool,
    edge: usize,
    offers: bool,
    quiet: bool,
    points: bool,
    board: Board,
    pointer: Point,
    said: Vec<Said>,
}

impl Bench {
    fn new(text: &str) -> Self {
        Self {
            text: TallText::new(text),
            tree: Tree::empty(),
            size: SIZE,
            coloured: false,
            edge: 0,
            offers: false,
            quiet: false,
            points: false,
            board: Board::default(),
            pointer: Point::ORIGIN,
            said: vec![],
        }
    }

    /// One with the keyboard, its caret at `line` and `byte`.
    fn typing(text: &str, line: usize, byte: usize) -> Self {
        let mut bench = Self::new(text);
        bench.click(line, byte);
        bench.said.clear();
        bench
    }

    fn page<'a>(&self, text: &'a TallText) -> Element<'a, Said> {
        let mut page = tall_text(LIVE_DARK, text)
            .on_change(Said::Changed)
            .on_take(Said::Taken)
            .on_menu(|at, _| Said::Menu(at))
            .quiet(self.quiet);
        if self.coloured {
            let inks = colour::inks(&LIVE_DARK);
            page = page.colour(colour::colour, inks).edge(self.edge);
        }
        if self.points {
            page = page.on_point(|_, at| Said::Point(at));
        }
        if self.offers {
            page = page.completing(Some(Completing::new(names::Few, LIVE_DARK)));
        }
        page.into()
    }

    /// Sends `event` as iced does, to what lies over the page first; whether either took it.
    fn send(&mut self, event: Event) -> bool {
        let pointer = self.pointer;
        let (over, mut said) = self.with_overlay(|list, node, board| {
            let mut said = vec![];
            let Some(list) = list else {
                return (false, said);
            };
            let mut shell = Shell::new(&mut said);
            list.as_overlay_mut().update(
                &event,
                Layout::new(node),
                mouse::Cursor::Available(pointer),
                &crate::grid::test_renderer(),
                board,
                &mut shell,
            );
            (shell.is_event_captured(), said)
        });
        self.said.append(&mut said);
        if over {
            return true;
        }
        let text = std::mem::replace(&mut self.text, TallText::new(""));
        let mut widget = self.page(&text);
        self.tree.diff(&widget);
        let renderer = crate::grid::test_renderer();
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = (widget.as_widget_mut()).layout(&mut self.tree, &renderer, &limits);
        let mut shell = Shell::new(&mut self.said);
        widget.as_widget_mut().update(
            &mut self.tree,
            &event,
            Layout::with_offset(AT, &node),
            mouse::Cursor::Available(self.pointer),
            &renderer,
            &mut self.board,
            &mut shell,
            &WINDOW,
        );
        let took = shell.is_event_captured();
        drop(widget);
        self.text = text;
        took
    }

    /// Has a look at what lies over the page, if anything does.
    fn with_overlay<T>(
        &mut self,
        look: impl FnOnce(
            Option<&mut overlay::Element<'_, Said, iced::Theme, Renderer>>,
            &layout::Node,
            &mut Board,
        ) -> T,
    ) -> T {
        let text = std::mem::replace(&mut self.text, TallText::new(""));
        let mut widget = self.page(&text);
        self.tree.diff(&widget);
        let renderer = crate::grid::test_renderer();
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = (widget.as_widget_mut()).layout(&mut self.tree, &renderer, &limits);
        let mut over = widget.as_widget_mut().overlay(
            &mut self.tree,
            Layout::with_offset(AT, &node),
            &renderer,
            &WINDOW,
            Vector::ZERO,
        );
        let node = match &mut over {
            Some(over) => over.as_overlay_mut().layout(&renderer, WINDOW.size()),
            None => layout::Node::new(Size::ZERO),
        };
        let seen = look(over.as_mut(), &node, &mut self.board);
        drop(over);
        drop(widget);
        self.text = text;
        seen
    }

    fn mouse(&mut self, event: mouse::Event) -> bool {
        self.send(Event::Mouse(event))
    }

    /// Where the letter at `byte` of the row `row` from the top stands: a little right of its left edge.
    fn letter(row: usize, byte: usize) -> Point {
        let left = TALL_TEXT_GUTTER + TALL_TEXT_INSET + byte as f32 * LETTER + 1.0;
        let top = TALL_TEXT_INSET + (row as f32 + 0.5) * TALL_TEXT_ROW;
        Point::new(left, top) + AT
    }

    fn press_at(&mut self, row: usize, byte: usize) -> bool {
        self.pointer = Self::letter(row, byte);
        self.mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    fn move_to(&mut self, at: Point) {
        self.pointer = at;
        self.mouse(mouse::Event::CursorMoved { position: at });
    }

    fn release(&mut self) {
        self.mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    }

    fn click(&mut self, row: usize, byte: usize) {
        self.press_at(row, byte);
        self.release();
    }

    fn key(&mut self, key: Key, modifiers: Modifiers, text: Option<&str>) -> bool {
        self.send(pressed(key, modifiers, text))
    }

    fn named(&mut self, key: Named, modifiers: Modifiers) -> bool {
        // What the system reports with a key that isn't a letter: a control letter, for some.
        let text = match key {
            Named::Enter => Some("\r"),
            Named::Backspace => Some("\u{8}"),
            Named::Delete => Some("\u{7f}"),
            Named::Tab => Some("\t"),
            Named::Escape => Some("\u{1b}"),
            Named::Space => Some(" "),
            _ => None,
        };
        self.key(Key::Named(key), modifiers, text)
    }

    /// A letter with `modifiers`: the system gives its text whatever they are.
    fn chord(&mut self, letter: &str, modifiers: Modifiers) -> bool {
        self.key(Key::Character(letter.into()), modifiers, Some(letter))
    }

    fn type_in(&mut self, text: &str) {
        for letter in text.chars() {
            match letter {
                '\n' => self.named(Named::Enter, Modifiers::NONE),
                ' ' => self.named(Named::Space, Modifiers::NONE),
                _ => self.chord(&letter.to_string(), Modifiers::NONE),
            };
        }
    }
}

fn pressed(key: Key, modifiers: Modifiers, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

fn caret(line: usize, column: usize) -> Cursor {
    Cursor {
        position: Position { line, column },
        selection: None,
    }
}

fn selected(from: (usize, usize), to: (usize, usize)) -> Cursor {
    Cursor {
        selection: Some(Position {
            line: from.0,
            column: from.1,
        }),
        ..caret(to.0, to.1)
    }
}

const THREE: &str = "x..x  /kick 1\nx.x.  /hat 0.5\n-- a note";

#[test]
fn a_text_comes_back_as_it_went_in() {
    for text in ["", "one", "one\n", "\n\n", THREE, "é→\u{1f941}\n\tb"] {
        assert_eq!(TallText::new(text).text(), text);
    }
    assert_eq!(TallText::new("a\r\nb\rc").text(), "a\nb\nc");
}

#[test]
fn a_click_gives_the_keys_and_puts_the_caret_at_the_letter() {
    let mut bench = Bench::new(THREE);
    bench.type_in("lost");
    assert_eq!((bench.text.text(), bench.said.len()), (THREE.into(), 0));
    assert!(bench.press_at(1, 6));
    assert_eq!(bench.text.caret(), caret(1, 6));
    bench.release();
    bench.click(2, 3);
    assert_eq!(bench.text.caret(), caret(2, 3));
    assert_eq!(bench.said, [Said::Taken]);
    // Right of a line's end, and under the last line.
    bench.click(0, 30);
    assert_eq!(bench.text.caret(), caret(0, 13));
    bench.click(8, 30);
    assert_eq!(bench.text.caret(), caret(2, 9));
    // A press elsewhere takes the keys away, and the text stays.
    bench.pointer = Point::new(5.0, 5.0);
    assert!(!bench.mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
    assert!(!bench.chord("x", Modifiers::NONE));
    assert_eq!(bench.text.text(), THREE);
}

#[test]
fn typing_goes_in_at_the_caret_and_each_change_is_told_once() {
    let mut bench = Bench::typing(THREE, 0, 4);
    bench.type_in(" y");
    assert_eq!(bench.text.held().line(0), "x..x y  /kick 1");
    assert_eq!(bench.said, [Said::Changed, Said::Changed]);
    assert!(bench.named(Named::Backspace, Modifiers::NONE));
    assert!(bench.named(Named::Delete, Modifiers::NONE));
    assert_eq!(bench.text.held().line(0), "x..x  /kick 1");
    assert_eq!(bench.said.len(), 4);
    // Moving changes nothing.
    let revision = bench.text.revision();
    assert!(bench.named(Named::ArrowDown, Modifiers::NONE));
    assert_eq!(bench.text.caret(), caret(1, 5));
    assert!(bench.named(Named::ArrowLeft, Modifiers::SHIFT));
    assert_eq!(bench.text.caret(), selected((1, 5), (1, 4)));
    assert_eq!((bench.text.revision(), bench.said.len()), (revision, 4));
}

#[test]
fn a_new_line_keeps_the_indent_before_the_caret() {
    let mut bench = Bench::typing("  one two\n", 0, 5);
    bench.type_in("\n");
    assert_eq!(bench.text.text(), "  one\n   two\n");
    assert_eq!(bench.text.caret(), caret(1, 2));
    // At the start of a line there is none to keep.
    let mut bench = Bench::typing("  one", 0, 0);
    bench.type_in("\n");
    assert_eq!(bench.text.text(), "\n  one");
    // Over a selection, the indent is of the line it begins in.
    let mut bench = Bench::typing(" ab\ncd", 0, 2);
    bench.named(Named::ArrowDown, Modifiers::SHIFT);
    bench.type_in("\n");
    assert_eq!(bench.text.text(), " a\n ");
}

#[test]
fn a_drag_selects_over_lines_both_ways() {
    let mut bench = Bench::new(THREE);
    bench.press_at(0, 6);
    bench.move_to(Bench::letter(1, 4));
    assert_eq!(bench.text.caret(), selected((0, 6), (1, 4)));
    assert_eq!(
        bench.text.held().selected().as_deref(),
        Some("/kick 1\nx.x.")
    );
    bench.release();
    bench.move_to(Bench::letter(2, 1));
    assert_eq!(bench.text.caret(), selected((0, 6), (1, 4)));
    // Typing takes its place.
    bench.type_in("z");
    assert_eq!(bench.text.held().line(0), "x..x  z  /hat 0.5");
    bench.press_at(1, 4);
    bench.move_to(Bench::letter(0, 2));
    assert_eq!(bench.text.caret(), selected((1, 4), (0, 2)));
    // Back where it began, nothing is selected.
    bench.move_to(Bench::letter(1, 4));
    assert_eq!(bench.text.caret(), caret(1, 4));
}

#[test]
fn cut_copy_and_paste_take_many_lines() {
    let mut bench = Bench::typing(THREE, 0, 0);
    let command = Modifiers::COMMAND;
    // Nothing selected: the clipboard keeps what it has.
    bench.board.0 = Some("kept".into());
    assert!(bench.chord("c", command) && bench.chord("x", command));
    assert_eq!(bench.board.0.as_deref(), Some("kept"));
    bench.chord("a", command);
    bench.chord("c", command);
    assert_eq!(bench.board.0.as_deref(), Some(THREE));
    assert!(bench.said.is_empty());
    bench.chord("x", command);
    assert_eq!((bench.text.text().as_str(), bench.said.len()), ("", 1));
    bench.chord("v", command);
    bench.board.0 = Some("\r\nend".into());
    bench.chord("v", command);
    assert_eq!(bench.text.text(), format!("{THREE}\nend"));
    assert_eq!(bench.said.len(), 3);
}

#[test]
fn the_wheel_scrolls_the_lines_and_stops_at_the_ends() {
    let lines: Vec<_> = (0..40).map(|line| format!("line {line}")).collect();
    let mut bench = Bench::new(&lines.join("\n"));
    bench.pointer = Bench::letter(3, 3);
    let wheel = |y| mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0.0, y },
    };
    assert!(bench.mouse(wheel(-1.0)));
    assert_eq!(bench.text.held().in_sight(), 4..16);
    // The caret stays where it was, out of sight, and a click lands on the letter under it.
    assert_eq!(bench.text.caret(), caret(0, 0));
    bench.click(3, 5);
    assert_eq!(bench.text.caret(), caret(7, 5));
    bench.mouse(wheel(-100.0));
    assert_eq!(bench.text.held().in_sight(), 28..40);
    bench.mouse(wheel(100.0));
    assert_eq!(bench.text.held().in_sight(), 0..12);
    // A trackpad's small steps add up.
    for _ in 0..8 {
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -1.0 };
        bench.mouse(mouse::Event::WheelScrolled { delta });
    }
    assert_eq!(bench.text.held().in_sight(), 2..14);
    // Typing brings the caret's line back.
    bench.mouse(wheel(-3.0));
    bench.chord("!", Modifiers::NONE);
    assert!(bench.text.held().in_sight().contains(&7));
}

#[test]
fn a_page_of_another_height_keeps_the_caret_s_line() {
    let mut bench = Bench::typing(&"\n".repeat(30), 0, 0);
    bench.named(Named::ArrowDown, Modifiers::NONE);
    for height in [5.0, 60.0, 300.0, 0.0] {
        bench.size.height = height;
        bench.named(Named::ArrowDown, Modifiers::NONE);
        let held = bench.text.held();
        assert!(held.in_sight().contains(&held.caret().position.line));
    }
}
