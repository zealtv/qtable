//! The list of names, opened and answered in a page of text.
use super::*;
use crate::control::completion::{Held as Value, Offers};
use crate::control::help::Source;
use qtable_engine::model::{Completion, Offer, OfferKind, Reference};

const NONE: Modifiers = Modifiers::NONE;
const NAMES: [&str; 3] = ["velocity", "velour", "step"];

/// Offers the names that begin with the word before the caret, inside braces.
pub(super) struct Few;

impl Offers<Said> for Few {
    fn at(&self, line: &str, caret: usize) -> Option<Completion> {
        let word = line[..caret].rfind('{')? + 1;
        let typed = &line[word..caret];
        let offers: Vec<_> = (NAMES.iter().filter(|name| name.starts_with(typed)))
            .map(|name| Offer {
                inserts: (*name).into(),
                shown: (*name).into(),
                kind: OfferKind::Surface,
                group: None,
                available: true,
            })
            .collect();
        (!offers.is_empty() && !typed.is_empty()).then_some(Completion {
            replaces: word..caret,
            word,
            offers,
            first: 0,
            groups: vec![],
            sets: None,
        })
    }
    fn held(&self, _: &Reference) -> Option<Value> {
        None
    }
    fn lit(&self, _: Source, lit: Option<(&str, &Completion, usize)>) -> Said {
        Said::Lit(lit.map(|(_, completion, at)| completion.offers[at].shown.clone()))
    }
}

impl Bench {
    fn offering(text: &str, line: usize, byte: usize) -> Self {
        let mut bench = Self::typing(text, line, byte);
        bench.offers = true;
        bench
    }

    /// The last row said to be lit.
    fn lit(&self) -> Option<&str> {
        self.said.iter().rev().find_map(|said| match said {
            Said::Lit(lit) => Some(lit.as_deref()),
            _ => None,
        })?
    }

    fn list(&mut self) -> Option<Rectangle> {
        self.with_overlay(|list, node, _| list.map(|_| node.bounds()))
    }
}

#[test]
fn names_are_offered_as_they_are_typed_and_taken_into_the_caret_s_line() {
    let mut bench = Bench::offering("x...  /kick 1\nx...  /hat  0.5\nlast", 1, 11);
    assert_eq!(bench.list(), None);
    bench.type_in("{ve");
    assert_eq!(bench.lit(), Some("velocity"));
    // Under the word it completes, in the second row.
    let list = bench.list().expect("a list");
    let word = Bench::letter(1, 12);
    assert!((list.x - word.x).abs() < 12.0, "{list:?} by {word:?}");
    assert!(
        (0.0..14.0).contains(&(list.y - word.y)),
        "{list:?} by {word:?}"
    );
    // The arrows are the list's, and the caret stays.
    assert!(bench.named(Named::ArrowDown, NONE));
    assert_eq!(
        (bench.lit(), bench.text.caret()),
        (Some("velour"), caret(1, 14))
    );
    bench.said.clear();
    assert!(bench.named(Named::Tab, NONE));
    assert_eq!(
        bench.text.text(),
        "x...  /kick 1\nx...  /hat {velour 0.5\nlast"
    );
    assert_eq!(bench.text.caret(), caret(1, 18));
    assert_eq!(bench.said, [Said::Changed, Said::Lit(None)]);
    assert_eq!(bench.list(), None);
    // The keys are the page's again, and the first undo brings back what was typed.
    bench.type_in("}");
    bench.undo();
    bench.undo();
    assert_eq!(bench.text.line(1), "x...  /hat {ve 0.5");
    assert_eq!(bench.list(), None, "an undo offers nothing");
}

#[test]
fn escape_closes_the_list_first_and_return_on_a_whole_name_is_a_new_line() {
    let mut bench = Bench::offering("/a ", 0, 3);
    bench.type_in("{st");
    assert!(bench.list().is_some());
    assert!(bench.named(Named::Escape, NONE));
    assert_eq!(bench.list(), None);
    // The page still has the keys.
    bench.type_in("e");
    assert!(bench.list().is_some());
    bench.type_in("p");
    bench.named(Named::Enter, NONE);
    assert_eq!(bench.text.text(), "/a {step\n");
    // Moving off the word closes it, and so does losing the keys.
    bench.type_in("{v");
    assert!(bench.list().is_some());
    bench.named(Named::ArrowLeft, NONE);
    assert_eq!(bench.list(), None);
    bench.named(Named::ArrowRight, NONE);
    bench.type_in("e");
    bench.pointer = Point::new(5.0, 5.0);
    bench.mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    assert_eq!(bench.list(), None);
}

#[test]
fn a_press_on_a_row_takes_its_name() {
    let mut bench = Bench::offering("/a ", 0, 3);
    bench.type_in("{ve");
    let list = bench.list().expect("a list");
    bench.pointer = Point::new(list.x + 20.0, list.y + list.height - 8.0);
    assert!(bench.mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
    assert_eq!(bench.text.text(), "/a {velour");
    assert_eq!(bench.list(), None);
}

#[test]
fn a_page_that_offers_nothing_has_no_list() {
    let mut bench = Bench::typing("/a ", 0, 3);
    bench.type_in("{ve");
    assert_eq!(bench.list(), None);
}
