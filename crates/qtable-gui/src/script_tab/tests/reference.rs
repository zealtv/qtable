//! From the text to the Browser's Reference and back.
use super::*;
use crate::browser::{Item, reference::Row};
use crate::focus::Focus;
use crate::script_tab::{can_insert, takes};
use iced::{Event, Rectangle, Vector, keyboard};
use qtable_engine::script::reference::{Entry, Folder, all};

impl Tab {
    /// ⌘ and the key that is `alone` by itself and types `with_shift` with Shift, as macOS sends it.
    fn command_key(&mut self, alone: &str, with_shift: &str, modifiers: Modifiers) {
        let typed = if modifiers.shift() { with_shift } else { alone };
        self.window
            .event(Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character(alone.into()),
                modified_key: Key::Character(typed.into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::COMMAND | modifiers,
                text: Some(typed.into()),
                repeat: false,
            }));
    }

    fn ask(&mut self) {
        self.command_key("/", "?", Modifiers::SHIFT);
    }

    /// How the chosen row of the Reference is written.
    fn chosen(&self) -> Option<&'static str> {
        match self.window.app.browser.selected {
            Some(Item::Reference(Row::Entry(entry))) => Some(entry.form),
            _ => None,
        }
    }

    fn stand(&mut self, line: usize, column: usize) {
        let page = self.pages().page(self.clip).unwrap();
        page.text.select(line, column..column);
    }

    fn text_bounds(&mut self) -> Rectangle {
        struct Find(Option<Rectangle>);
        impl operation::Operation for Find {
            fn traverse(&mut self, on: &mut dyn FnMut(&mut dyn operation::Operation)) {
                on(self);
            }
            fn focusable(
                &mut self,
                id: Option<&Id>,
                bounds: Rectangle,
                _: &mut dyn operation::Focusable,
            ) {
                if id == Some(&Id::new(TEXT)) {
                    self.0 = Some(bounds);
                }
            }
        }
        let mut find = Find(None);
        self.window.operate(&mut find);
        find.0.expect("the text shows")
    }

    /// Whether the chosen row stands whole within the list.
    fn chosen_shows(&mut self) -> bool {
        let (list, row) = self.list_and_chosen();
        list.y <= row.y && row.y + row.height <= list.y + list.height
    }

    fn chosen_row(&mut self) -> iced::Point {
        self.list_and_chosen().1.center()
    }

    /// Where the list stands, and the chosen row as it is scrolled.
    fn list_and_chosen(&mut self) -> (Rectangle, Rectangle) {
        #[derive(Default)]
        struct Seen {
            list: Option<(Rectangle, Vector)>,
            row: Option<Rectangle>,
        }
        impl operation::Operation for Seen {
            fn traverse(&mut self, on: &mut dyn FnMut(&mut dyn operation::Operation)) {
                on(self);
            }
            fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
                if id == Some(&Id::new("browser-reference-chosen")) {
                    self.row = Some(bounds);
                }
            }
            fn scrollable(
                &mut self,
                id: Option<&Id>,
                bounds: Rectangle,
                _: Rectangle,
                by: Vector,
                _: &mut dyn operation::Scrollable,
            ) {
                if id == Some(&crate::browser::list_id()) {
                    self.list = Some((bounds, by));
                }
            }
        }
        let mut seen = Seen::default();
        self.window.operate(&mut seen);
        let ((list, by), row) = seen.list.zip(seen.row).expect("a chosen row in the list");
        (list, row - by)
    }
}

const SCRIPT: &str = "x... x... swing 1/3 /kick {hit.level}\n\nx /a {ceil(beat)}";

#[test]
fn command_question_mark_finds_the_cursor_s_word_and_escape_comes_back() {
    let mut tab = Tab::open(SCRIPT);
    tab.stand(0, 12);
    tab.ask();
    let app = &tab.window.app;
    assert!(crate::sidebar::shows(
        app,
        crate::sidebar::ColumnView::Browser
    ));
    assert_eq!(
        (tab.chosen(), app.focus),
        (Some("swing 1/3"), Focus::Browser)
    );
    assert!(tab.chosen_shows());
    // The keys are the list's now.
    tab.window.key(Key::Named(Named::ArrowDown));
    let next = all().iter().position(|entry| entry.form == "swing 1/3");
    assert_eq!(tab.chosen(), Some(all()[next.unwrap() + 1].form));
    tab.window.key(Key::Named(Named::Escape));
    tab.window.type_text("!");
    assert_eq!(tab.typed(tab.clip), SCRIPT.replacen("swing", "sw!ing", 1));
    assert_eq!(tab.window.app.focus, Focus::Detail);
}

#[test]
fn a_row_far_down_is_scrolled_to() {
    let mut tab = Tab::open(SCRIPT);
    tab.stand(2, 8);
    tab.ask();
    assert!(tab.chosen().is_some_and(|form| form.starts_with("ceil")));
    assert!(tab.chosen_shows());
    // And each one the keys come to.
    for _ in 0..6 {
        tab.window.key(Key::Named(Named::ArrowUp));
        assert!(tab.chosen_shows());
    }
}

/// Which key types ? is the keyboard's to say: Shift-/ here, Shift-ß on a German one, Shift-, on a French one. And
/// where ⌘/ has Shift in it, it isn't this.
#[test]
fn where_the_question_mark_is_differs_and_none_of_them_makes_a_comment() {
    let shift = Modifiers::SHIFT;
    for (alone, with_shift) in [("/", "?"), ("ß", "?"), (",", "?"), ("7", "?"), ("+", "?")] {
        let mut tab = Tab::open(SCRIPT);
        tab.stand(0, 0);
        tab.command_key(alone, with_shift, shift);
        assert_eq!(tab.chosen(), Some("x"), "Shift-{alone}");
        assert_eq!(tab.typed(tab.clip), SCRIPT, "Shift-{alone}");
    }
    let mut tab = Tab::open(SCRIPT);
    tab.command_key("/", "?", Modifiers::NONE);
    assert!(tab.typed(tab.clip).starts_with("-- "), "⌘/ is a comment");
    assert_eq!(tab.chosen(), None);
    tab.command_key("7", "/", shift);
    assert_eq!(tab.chosen(), None, "a German ⌘/");
}

#[test]
fn an_empty_script_and_a_blank_line_land_on_a_row() {
    for (script, line) in [("", 0), (SCRIPT, 1)] {
        let mut tab = Tab::open(script);
        tab.stand(line, 0);
        tab.ask();
        assert_eq!(tab.chosen(), Some(all()[0].form));
    }
}

#[test]
fn the_menu_shows_the_word_under_the_pointer() {
    let mut tab = Tab::open("swing swing\nx... swing 1/3 chance 50 /kick 1");
    // The selection stays where it is, and the press falls on it.
    tab.act(Action::SelectAll);
    let text = tab.text_bounds();
    let at = iced::Point::new(
        text.x + crate::style::detail::TALL_TEXT_GUTTER + 20.0 * 7.2246,
        text.y + 1.5 * crate::style::detail::TALL_TEXT_ROW + 4.0,
    );
    tab.window.choose_in_menu(at, "Show in Reference");
    assert_eq!(tab.chosen(), Some("chance 70"));
    assert!(tab.window.app.overlay.is_none());
}

#[test]
fn the_info_view_tells_the_row_the_keys_are_on() {
    let mut tab = Tab::open(SCRIPT);
    tab.window.app.chrome.info_open = true;
    tab.focus();
    tab.stand(0, 12);
    tab.ask();
    let told = |tab: &Tab| crate::script_tab::told(&tab.window.app).map(|told| told.head);
    assert_eq!(told(&tab).as_deref(), Some("swing 1/3"));
    tab.window.key(Key::Named(Named::ArrowDown));
    assert_eq!(told(&tab).as_deref(), tab.chosen());
    // Back in the text it tells the cursor's word again, and after Return the row typed.
    tab.window.key(Key::Named(Named::Escape));
    assert_eq!(told(&tab).as_deref(), Some("swing 1/3"));
    tab.enter("key d minor");
    assert_ne!(told(&tab).as_deref(), Some("key d minor"));
    tab.ask();
    // A folder has words of its own.
    tab.window.app.browser.selected = Some(Item::Reference(Row::Folder(Folder::Expressions)));
    tab.window.key(Key::Named(Named::ArrowRight));
    assert_eq!(told(&tab), None);
    assert_eq!(tab.window.app.info.id(), crate::info::Id::ReferenceFolder);
}

impl Tab {
    /// Chooses the row of the Reference written `form`, and gives the list the keys.
    fn choose(&mut self, form: &str) {
        let entry = entry(form);
        let task = crate::browser::reference::show(&mut self.window.app, Some(entry));
        self.window.task(task);
        assert_eq!(self.chosen(), Some(entry.form));
    }

    /// Return on that row.
    fn enter(&mut self, form: &str) {
        self.choose(form);
        self.window.key(Key::Named(Named::Enter));
    }

    fn text(&self) -> String {
        self.typed(self.clip)
    }
}

fn entry(form: &str) -> &'static Entry {
    let found = all().iter().find(|entry| entry.form == form);
    found.unwrap_or_else(|| panic!("no entry {form}"))
}

#[test]
fn return_types_a_row_s_example_under_the_cursor_s_line() {
    let mut tab = Tab::open("x /a\nx /b");
    tab.stand(0, 1);
    tab.enter("swing 1/3");
    let example = entry("swing 1/3").example;
    assert_eq!(tab.text(), format!("x /a\n{example}\nx /b"));
    let page = tab.pages().page(tab.clip).unwrap();
    assert_eq!(page.text.copy().as_deref(), Some(example), "selected");
    assert!(page.edited(), "nothing is heard until Apply");
    // One step back, by the text's own keys: it has them again.
    tab.command("z");
    assert_eq!(tab.text(), "x /a\nx /b");
    tab.window.type_text("!");
    assert_eq!(tab.text(), "x! /a\nx /b");
}

#[test]
fn an_example_never_comes_between_a_row_and_its_set_in_lines() {
    for (row, rest, lines) in [
        ("x /a\n  /b\n  /c", "\nx /d", 0..3),
        ("x /a\n  /b\n  /c", "", 0..3),
        ("x /a\n\n-- why\n  /b\n  -- soft", "\n\nx /d", 0..5),
        ("  x /a\n    /b", "\n-- next\n  x /d", 0..2),
        ("x /a\n  /b", "\n-- next\nx /d", 0..2),
    ] {
        let script = format!("{row}{rest}");
        // A text set in throughout stays so, or its rows would be the example's too.
        let edge = &row[..row.len() - row.trim_start().len()];
        let example = format!("{edge}{}", entry("swing 1/3").example);
        for line in lines {
            let mut tab = Tab::open(&script);
            tab.stand(line, 0);
            tab.enter("swing 1/3");
            assert_eq!(tab.text(), format!("{row}\n{example}{rest}"), "line {line}");
            let page = tab.pages().page(tab.clip).unwrap();
            assert_eq!(page.text.copy().as_deref(), Some(&*example), "line {line}");
            tab.command("z");
            assert_eq!(tab.text(), script, "line {line}: one step back");
        }
    }
}

#[test]
fn a_blank_line_is_filled_so_an_empty_script_gets_its_first_beat() {
    let first = all()[0].example;
    for (script, line, then) in [
        ("", 0, first.to_owned()),
        ("x /a\n\nx /b", 1, format!("x /a\n{first}\nx /b")),
    ] {
        let mut tab = Tab::open(script);
        tab.stand(line, 0);
        tab.ask();
        tab.window.key(Key::Named(Named::Enter));
        assert_eq!(tab.text(), then);
    }
}

#[test]
fn return_types_a_name_where_the_cursor_is() {
    for (script, column, then) in [
        ("x /a {} 1", 6, Some("x /a {rand(} 1")),
        ("x /a ", 5, Some("x /a {rand(")),
        ("x. /a", 1, None),
    ] {
        let mut tab = Tab::open(script);
        tab.stand(0, column);
        tab.enter("rand(a, b)");
        assert_eq!(tab.text(), then.unwrap_or(script));
        let Some(then) = then else {
            let said = tab.status().expect("it says where a name goes");
            assert!(said.contains("goes in a message"), "{said}");
            assert_eq!(tab.window.app.focus, Focus::Browser);
            continue;
        };
        // What was selected isn't typed over, and the next letter goes on from it.
        tab.window.type_text("0");
        assert_eq!(tab.text(), then.replacen("rand(", "rand(0", 1));
    }
    let mut tab = Tab::open("x /a 1");
    tab.stand(0, 5);
    tab.act(Action::SelectAll);
    tab.enter("rand(a, b)");
    assert_eq!(tab.text(), "x /a 1{rand(");
}

#[test]
fn what_does_nothing_yet_is_dim_and_types_nothing() {
    let mut tab = Tab::open("x /a");
    for form in ["voice", "lua"] {
        let kept = entry(form);
        assert!(!takes(&tab.window.app, kept) && !can_insert(&tab.window.app, kept));
        tab.enter(form);
        assert_eq!(tab.text(), "x /a");
        assert!(
            tab.status()
                .is_some_and(|said| said.contains("nothing yet"))
        );
    }
    assert!(takes(&tab.window.app, entry("swing 1/3")));
    // With no script in sight the rest keep their ink, and there is nowhere to type them.
    tab.window.app.chrome.detail_open = false;
    assert!(takes(&tab.window.app, entry("swing 1/3")));
    assert!(!takes(&tab.window.app, entry("voice")));
    assert!(!can_insert(&tab.window.app, entry("swing 1/3")));
    tab.enter("swing 1/3");
    assert_eq!(tab.text(), "x /a");
    assert_eq!(tab.window.app.focus, Focus::Browser);
}

#[test]
fn a_double_click_and_the_row_s_menu_type_it_too() {
    let mut tab = Tab::open("");
    tab.choose("swing 1/3");
    let row = tab.chosen_row();
    tab.window.click(row);
    tab.window.click(row);
    assert_eq!(tab.text(), entry("swing 1/3").example);
    let mut tab = Tab::open("");
    tab.choose("swing 1/3");
    let row = tab.chosen_row();
    tab.window.choose_in_menu(row, "Insert at Cursor");
    assert_eq!(tab.text(), entry("swing 1/3").example);
    assert!(tab.window.app.overlay.is_none());
}

#[test]
fn command_c_copies_the_chosen_row_s_example_script_or_no_script() {
    use crate::clip_shortcuts::{Shortcut, update};
    use iced_runtime::{Action, clipboard};
    let read = |task| {
        use iced::futures::{FutureExt, StreamExt};
        let action = iced_runtime::task::into_stream(task)?.next().now_or_never();
        match action?? {
            Action::Clipboard(clipboard::Action::Write { contents, .. }) => Some(contents),
            other => panic!("unexpected action: {other:?}"),
        }
    };
    let mut tab = Tab::open("");
    tab.choose("swing 1/3");
    let app = &mut tab.window.app;
    app.chrome.detail_open = false;
    let copied = read(update(app, Shortcut::Copy));
    assert_eq!(copied.as_deref(), Some(entry("swing 1/3").example));
    tab.choose("voice");
    let copied = read(update(&mut tab.window.app, Shortcut::Copy));
    assert_eq!(copied, None);
}

/// The list of names stands open at the cursor when the keys go to the Reference.
#[test]
fn a_list_of_names_left_open_takes_no_key_once_the_text_has_them_again() {
    let example = entry("0>1").example;
    for key in [Named::ArrowDown, Named::Enter, Named::Tab] {
        let mut tab = Tab::open("x /b");
        tab.act(Action::SelectAll);
        tab.window.type_text("x /hat {ra");
        tab.enter("0>1");
        let typed = format!("x /hat {{ra\n{example}");
        assert_eq!(tab.text(), typed);
        tab.window.key(Key::Named(Named::ArrowUp));
        tab.window.key(Key::Named(key));
        assert!(
            tab.text().starts_with("x /hat {ra"),
            "{key:?}: {}",
            tab.text()
        );
        assert!(!tab.text().contains("rand("), "{key:?}: {}", tab.text());
        assert!(
            tab.text()
                .contains(example.split('\n').next_back().unwrap()),
            "{key:?}"
        );
    }
    // Back by Escape the word is told, as the cursor stands in it.
    let mut tab = Tab::open("x /b");
    tab.window.app.chrome.info_open = true;
    tab.focus();
    tab.act(Action::SelectAll);
    tab.window.type_text("x /hat {rand");
    tab.ask();
    tab.window.key(Key::Named(Named::Escape));
    let told = crate::script_tab::told(&tab.window.app).map(|told| told.head);
    assert_eq!(told.as_deref(), Some("rand(a, b)"));
    tab.window.key(Key::Named(Named::Enter));
    assert_eq!(tab.text(), "x /hat {rand\n");
}

/// `|` is the cursor, before and after.
#[test]
fn return_on_a_name_never_types_it_twice() {
    for (script, form, then) in [
        ("x /a {ra|nd(0, 1)}", "rand(a, b)", "x /a {ra|nd(0, 1)}"),
        ("x /a {|rand(0, 1)}", "rand(a, b)", "x /a {|rand(0, 1)}"),
        ("x /a {ra|", "rand(a, b)", "x /a {rand(|"),
        ("x /a {rand|}", "rand(a, b)", "x /a {rand(|}"),
        ("x /a {1 + hit.|}", "hit.level", "x /a {1 + hit.level|}"),
        (
            "x /a {surface.ga|in}",
            "surface.key",
            "x /a {surface.ga|in}",
        ),
        ("x chance {ra|} /a", "rand(a, b)", "x chance {rand(|} /a"),
        (
            "x /a {rand|(0, 1)}",
            "truerand(a, b)",
            "x /a {truerand|(0, 1)}",
        ),
        ("x /a {|rand(0, 1)}", "round(x)", "x /a {round(|rand(0, 1)}"),
        (
            "x /a {hit.n + | 2}",
            "rand(a, b)",
            "x /a {hit.n + rand(| 2}",
        ),
        ("x /a {hit.n + |", "rand(a, b)", "x /a {hit.n + rand(|"),
    ] {
        let (before, after) = script.split_once('|').unwrap();
        let mut tab = Tab::open(&format!("{before}{after}"));
        tab.stand(0, before.len());
        tab.enter(form);
        tab.window.type_text("!");
        assert_eq!(tab.text(), then.replace('|', "!"), "{script} {form}");
    }
}

#[test]
fn a_return_held_down_types_the_example_and_no_more() {
    let mut tab = Tab::open("x /a");
    tab.stand(0, 1);
    tab.ask();
    crate::browser::choose(
        &mut tab.window.app,
        Item::Reference(Row::Entry(entry("0>1"))),
    );
    let held = Key::Named(Named::Enter);
    tab.window.hold(held.clone());
    let typed = tab.text();
    assert_ne!(typed, "x /a");
    for _ in 0..3 {
        tab.window.repeat(held.clone());
        assert_eq!(tab.text(), typed);
    }
    tab.window.release(held.clone());
    tab.window.key(held);
    assert_ne!(tab.text(), typed, "pressed anew it is the text's");
}
