//! The list of names, where a script takes an expression and nowhere else in it.
use super::*;
use crate::control::completion::Offers;
use crate::control::help::Source;
use crate::info::{Here, Hover, Id as Info, Subject};
use crate::script_tab::names::InMessages;

/// A tab with `text` pasted in and `typed` after it, whose track has the control `busy`.
fn typing(text: &str, typed: &str) -> Tab {
    let mut tab = Tab::open("control busy 0.5");
    tab.act(Action::AddControls);
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some(text.into())));
    tab.window.type_text(typed);
    tab
}

/// What the page holds after Return.
fn returned(text: &str, typed: &str) -> String {
    let mut tab = typing(text, typed);
    tab.window.key(Key::Named(Named::Enter));
    tab.typed(tab.clip)
}

#[test]
fn return_takes_a_name_inside_a_message() {
    for (text, typed, taken) in [
        ("x... /kick ", "{hit.le", "x... /kick {hit.length"),
        ("x... /kick ", "{hit.lev", "x... /kick {hit.level"),
        ("x... /kick ", "{hit.no", "x... /kick {hit.note"),
        ("-- a\n  /kick ", "{hit.v", "-- a\n  /kick {hit.value"),
        ("x... /kick ", "{surface.bu", "x... /kick {surface.busy"),
        (
            "x... chance {bar} /kick ",
            "{clip.ph",
            "x... chance {bar} /kick {clip.phase",
        ),
        ("x... ", "surface.bu", "x... surface.busy"),
        ("x... chance ", "{surface.bu", "x... chance {surface.busy"),
        (
            "x... chance ",
            "{50 * hit.le",
            "x... chance {50 * hit.length",
        ),
        (
            "a = x... in 4 chance",
            "{clip.ph",
            "a = x... in 4 chance{clip.phase",
        ),
    ] {
        assert_eq!(returned(text, typed), taken, "{text:?} {typed:?}");
    }
}

#[test]
fn elsewhere_return_makes_a_line() {
    for (text, typed) in [
        ("x... ", "{surface.bu"),
        ("x... rand", "{hit.le"),
        ("x... in ", "{hit.le"),
        ("x... chance 70 ", "{hit.le"),
        ("x... chance {bar} ", "{hit.le"),
        ("", "surf"),
        ("-- /kick ", "{hit.le"),
        ("x... /kick ", "{hit.level"),
        ("x... /kick 1 -- ", "{hit.le"),
    ] {
        assert_eq!(returned(text, typed), format!("{text}{typed}\n"));
    }
}

/// The engine holds its list to its grammar; this holds what the tab adds to it, where the tab offers it.
#[test]
fn what_a_row_lends_plays_once_it_is_taken() {
    for name in qtable_engine::model::ROW_NAMES {
        let marks = &name.example[..name.example.find('/').unwrap()];
        let typed = &name.inserts[..name.inserts.len() - 1];
        for (before, after) in [("/a {", "}"), ("/{round(", ")}/on"), ("/a {1 + ", "}")] {
            let taken = returned(&format!("{marks}{before}"), typed);
            assert_eq!(taken, format!("{marks}{before}{}", name.inserts));
            let whole = format!("{taken}{after}");
            let wrong = qtable_engine::clip_script::unplayable(&whole);
            assert!(wrong.is_none(), "{whole}: {wrong:?}");
        }
    }
}

#[test]
fn escape_closes_the_list_before_it_gives_the_keys_back() {
    let mut tab = typing("x... /kick ", "{hit.le");
    tab.window.key(Key::Named(Named::Escape));
    tab.window.key(Key::Named(Named::Enter));
    assert_eq!(tab.typed(tab.clip), "x... /kick {hit.le\n");
}

#[test]
fn a_name_taken_comes_back_as_it_was_typed_with_one_undo() {
    let mut tab = typing("x... /kick ", "{hit.le");
    tab.window.key(Key::Named(Named::Enter));
    tab.command("z");
    assert_eq!(tab.typed(tab.clip), "x... /kick {hit.le");
}

#[test]
fn command_return_applies_with_the_list_open() {
    let mut tab = typing("x... /kick ", "1}");
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("x... /kick {hit.n}".into())));
    tab.window.key(Key::Named(Named::ArrowLeft));
    tab.window.key(Key::Named(Named::Backspace));
    tab.window.type_text("n");
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "x... /kick {hit.n}");
}

/// A tab whose track has a control of each kind, and what the list for `line` holds at its `|`.
struct Asked(Tab, usize);

impl Asked {
    fn new() -> Self {
        let mut tab = Tab::open(
            "control busy 70 0..100\ncontrol double off\ncontrol shape saw, sine, square\ncontrol tone 0.5",
        );
        tab.act(Action::AddControls);
        Self(tab, 0)
    }

    fn with<T>(&self, line: &str, ask: impl FnOnce(&dyn Offers<Inspector>, &str, usize) -> T) -> T {
        let app = &self.0.window.app;
        let (track, _) = self.0.place(self.0.clip);
        let here = Here::of(app.project(), track, &app.snapshot.automation);
        let offers = InMessages(
            crate::completion::offers(here.unwrap(), Inspector::Info),
            || self.1,
        );
        let (before, after) = line.split_once('|').unwrap();
        ask(&offers, &format!("{before}{after}"), before.len())
    }

    /// What taking each would type.
    fn of(&self, line: &str) -> Vec<String> {
        self.with(line, |offers, line, caret| {
            let found = offers.at(line, caret);
            let offers = found.into_iter().flat_map(|found| found.offers);
            offers.map(|offer| offer.inserts).collect()
        })
    }
}

#[test]
fn chance_offers_what_gives_a_number() {
    let asked = Asked::new();
    let keys = |line| {
        let offered = asked.of(line);
        ["busy", "double", "shape", "tone"].map(|key| offered.contains(&format!("surface.{key}")))
    };
    assert_eq!(keys("x chance {surface.|} /a"), [true, false, false, true]);
    assert_eq!(keys("x /a {surface.|}"), [true; 4]);
    let (all, numbers) = (asked.of("x /a {|}"), asked.of("x chance {|} /a"));
    let none = ["chance(", "not(", "truechance("];
    let left: Vec<_> = all
        .iter()
        .filter(|name| !none.contains(&&***name))
        .collect();
    assert_eq!(numbers.iter().collect::<Vec<_>>(), left);
    assert_eq!(all.len(), numbers.len() + none.len());
    assert_eq!(asked.of("x chance {not|} /a"), [""; 0]);
}

/// Chance takes every read the row lends, so each is on offer.
#[test]
fn chance_offers_the_row_s_own_reads_and_takes_them() {
    let asked = Asked::new();
    let offered = asked.of("c3 chance {hit.|");
    for name in qtable_engine::model::ROW_NAMES {
        let marks = &name.example[..name.example.find('/').unwrap()];
        let row = format!("{marks}chance {{{}}} /a", name.inserts);
        assert_eq!(qtable_engine::clip_script::unplayable(&row), None, "{row}");
        assert!(offered.iter().any(|offer| offer == name.inserts), "{row}");
    }
}

#[test]
fn text_to_the_right_never_stops_the_list() {
    let asked = Asked::new();
    let rest = [
        "",
        "}",
        " 1",
        " /kick",
        " /kick 1",
        "} /kick",
        " /b {hit.n}",
        " /b {hit.n",
        " \"a {b\"",
        " -- {c}",
        " 2}",
        " + 1}",
    ];
    for before in [
        "x /hat ",
        "x /hat 1 ",
        "  /hat ",
        "x chance ",
        "x in 4 chance ",
    ] {
        for typed in ["{", "{ra", "{hit.le", "{1 + ra", "{surface.b"] {
            for after in rest {
                let line = format!("{before}{typed}|{after}");
                assert!(!asked.of(&line).is_empty(), "{line}");
            }
        }
    }
    for after in rest {
        let line = format!("x... {{ra|{after}");
        assert_eq!(asked.of(&line), [""; 0], "{line}");
    }
}

#[test]
fn the_info_view_tells_what_chance_is_offered_as_a_read() {
    let asked = Asked::new();
    asked.with("x chance {surface.to| /a", |offers, line, caret| {
        let found = offers.at(line, caret).unwrap();
        let told = offers.lit(Source::new(), Some((line, &found, 0)));
        let Inspector::Info(Hover::Enter(_, Info::MessageField, Some(Subject::Offer(told)))) = told
        else {
            panic!("{told:?}");
        };
        assert_eq!(
            (&*told.head, &*told.example),
            ("surface.tone", "{surface.tone}")
        );
    });
}

/// Every row set in, as one pasted from a guide may be.
#[test]
fn a_script_set_in_throughout_has_the_list_after_chance_too() {
    for (text, typed, taken) in [
        (
            "  x /a\n  x chance ",
            "{surface.bu",
            "  x /a\n  x chance {surface.busy",
        ),
        ("  x chance ", "{hit.le", "  x chance {hit.length"),
        ("  x /a\n    /b ", "{hit.le", "  x /a\n    /b {hit.length"),
    ] {
        assert_eq!(returned(text, typed), taken);
    }
    let mut asked = Asked::new();
    asked.1 = 2;
    assert!(!asked.of("  x chance {|} /a").contains(&"not(".to_owned()));
    assert!(!asked.of("  x chance {|} /a").is_empty());
}

/// How far in the rows start reaches the inks, and keeps up with what is typed.
#[test]
fn the_page_knows_how_far_in_its_rows_start() {
    let mut tab = Tab::open("  x {1} /a\n    /b {hit.n}");
    let edge = |tab: &Tab| {
        let page = tab.pages().page(tab.clip).unwrap();
        page.changed.of(page).edge
    };
    assert_eq!(edge(&tab), 2);
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("x /a".into())));
    assert_eq!(edge(&tab), 0);
}
