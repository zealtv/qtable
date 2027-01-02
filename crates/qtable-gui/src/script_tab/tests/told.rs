//! What the Info View says of the script's words.
use super::*;
use crate::control::tall_text::Letter;
use crate::info::{Id as Help, Subject};
use crate::script_tab::Told;

impl Tab {
    /// A tab beside an open Info View, its cursor at `line` and `column` of `script`.
    fn told_at(script: &str, line: usize, column: usize) -> (Self, Option<Told>) {
        let mut tab = Self::open(script);
        tab.window.app.chrome.info_open = true;
        // The window stands otherwise with it open, and the keys begin again.
        tab.focus();
        let told = tab.at(line, column);
        (tab, told)
    }

    /// Moves the cursor, by a key at last, and says what the Info View has then.
    fn at(&mut self, line: usize, column: usize) -> Option<Told> {
        self.page_text().select(line, column..column);
        self.window.key(Key::Named(Named::Shift));
        crate::script_tab::told(&self.window.app)
    }

    fn page_text(&self) -> &crate::control::tall_text::TallText {
        &self.pages().page(self.clip).unwrap().text
    }

    fn about(script: &str, line: usize, column: usize) -> String {
        let told = Self::told_at(script, line, column).1;
        told.and_then(|told| told.about).unwrap_or_default()
    }
}

#[test]
fn the_word_at_the_cursor_is_told_as_it_is_typed() {
    let (mut tab, told) = Tab::told_at("x... swing 1/3 /kick 1", 0, 7);
    let told = told.unwrap();
    assert_eq!(told.head, "swing 1/3");
    assert!(told.example.contains("swing"), "{told:?}");
    assert_eq!(told.about, None);
    assert_eq!(tab.at(0, 4).unwrap().head, ".");
    tab.window.type_text("X");
    assert_eq!(crate::script_tab::told(&tab.window.app).unwrap().head, "X");
}

#[test]
fn a_blank_line_and_a_word_with_no_entry_show_the_tab_s_own() {
    for (script, column) in [("", 0), ("wobble /kick 1", 2)] {
        let (tab, told) = Tab::told_at(script, 0, column);
        assert_eq!(told, None, "{script:?}");
        assert_eq!(tab.window.app.info.id(), Help::ScriptText);
        let said = Help::ScriptText.entry().text;
        assert!(said.ends_with("⌘? lists what can be typed."), "{said}");
    }
}

#[test]
fn a_control_is_told_with_what_the_track_has() {
    let script = "control busy 20 0..100\nx... /kick {surface.busy}";
    let (mut tab, told) = Tab::told_at(script, 1, 15);
    assert_eq!(
        told.unwrap().about.unwrap(),
        "busy isn't on this track: it reads 20, from line 1. Add controls makes it."
    );
    tab.act(Action::AddControls);
    let about = tab.at(1, 16).unwrap().about.unwrap();
    assert!(about.starts_with("busy is 20 on this track's "), "{about}");
    assert_eq!(
        Tab::about("x... /kick {surface.busy}", 0, 15),
        "busy isn't on this track, and no control line names it."
    );
    for (line, reads) in [
        ("control busy on", "on"),
        ("control busy 0.25 0..1", "0.25"),
        ("control busy low, mid", "low"),
    ] {
        let about = Tab::about(line, 0, 9);
        let reads = format!("busy isn't on this track: it reads {reads}, from line 1.");
        assert!(about.starts_with(&reads), "{about}");
    }
}

#[test]
fn a_step_that_names_a_row_says_which_line_does() {
    let about = Tab::about("-- a beat\nbeat = x...\nbeat _ /kick 1", 2, 1);
    assert_eq!(about, "beat is named on line 2.");
}

#[test]
fn nothing_is_told_with_the_info_view_closed() {
    let mut tab = Tab::open("x... /kick 1");
    assert_eq!(tab.at(0, 1), None);
    assert_ne!(tab.window.app.info.id(), Help::ScriptText);
}

#[test]
fn a_place_the_text_no_longer_has_does_no_harm() {
    let (mut tab, _) = Tab::told_at("x... /kick 1\nx", 1, 1);
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("é".into())));
    for (line, column) in [(0, 1), (0, 9), (3, 0)] {
        let letter = Letter {
            line,
            column,
            caret: false,
        };
        let subject = Subject::Word(tab.clip, letter);
        tab.window.app.info.show(Help::ScriptText, subject);
        let told = crate::script_tab::told(&tab.window.app);
        assert!(told.is_none() || line == 0, "{told:?}");
    }
}
