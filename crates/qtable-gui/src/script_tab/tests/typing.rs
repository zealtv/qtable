//! What is typed, applied and taken back.
use super::*;

/// A page whose caret stands at its end. What it holds is a comment, which plays.
fn at_end(script: &str) -> Tab {
    let mut tab = Tab::open(script);
    tab.window
        .chord(Key::Named(Named::ArrowDown), Modifiers::COMMAND);
    tab
}

#[test]
fn return_makes_a_line_and_command_return_applies_as_one_step() {
    let mut tab = at_end("");
    tab.window.type_text("--a");
    tab.window.key(Key::Named(Named::Enter));
    tab.window.type_text("--b");
    assert_eq!(tab.typed(tab.clip), "--a\n--b");
    assert_eq!(tab.applied(tab.clip), "", "typing is no edit of the set's");
    assert!(tab.edited(tab.clip));
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "--a\n--b");
    assert!(!tab.edited(tab.clip));
    assert_eq!(tab.window.app.engine.undo_label(), Some("Edit Script"));
    // Typing goes on where it was.
    tab.window.type_text("c");
    assert_eq!(tab.typed(tab.clip), "--a\n--bc");
}

#[test]
fn undo_takes_back_typing_to_the_applied_text_and_then_is_the_sets() {
    let mut tab = at_end("--one");
    tab.window.type_text("2");
    tab.apply();
    tab.window.type_text("3");
    assert_eq!(tab.typed(tab.clip), "--one23");
    tab.command("z");
    assert_eq!(tab.typed(tab.clip), "--one2");
    assert_eq!(tab.applied(tab.clip), "--one2", "only typing went");
    tab.command("z");
    assert_eq!(tab.applied(tab.clip), "--one", "then the last Apply");
    assert_eq!(tab.typed(tab.clip), "--one2", "the text has a step to redo");
    assert!(tab.edited(tab.clip));
    // Redo is the text's first, and then the set's.
    tab.command_shift_z();
    assert_eq!(tab.typed(tab.clip), "--one23");
    assert_eq!(tab.applied(tab.clip), "--one");
    tab.command_shift_z();
    assert_eq!(tab.applied(tab.clip), "--one2");
    assert_eq!(tab.typed(tab.clip), "--one23");
}

#[test]
fn undo_with_nothing_to_redo_in_the_text_shows_the_sets() {
    let mut tab = at_end("--one");
    tab.window.type_text("2");
    tab.apply();
    tab.command("z");
    assert_eq!(tab.applied(tab.clip), "--one");
    assert_eq!(tab.typed(tab.clip), "--one");
    tab.command_shift_z();
    assert_eq!(tab.applied(tab.clip), "--one2");
    assert_eq!(tab.typed(tab.clip), "--one2");
}

#[test]
fn the_button_acts_only_on_an_edit() {
    let mut tab = at_end("--");
    let content = tab.window.app.engine.content_id();
    tab.click(APPLY);
    assert_eq!(tab.window.app.engine.content_id(), content);
    tab.focus();
    tab.window.type_text("x");
    tab.click(APPLY);
    assert_eq!(tab.applied(tab.clip), "--x");
    // Typed back to what it was, it is no edit.
    tab.focus();
    tab.window.type_text("y");
    assert!(tab.edited(tab.clip));
    tab.window.key(Key::Named(Named::Backspace));
    assert!(!tab.edited(tab.clip));
}

#[test]
fn command_slash_makes_the_line_a_comment_and_back() {
    let mut tab = Tab::open("x... /kick 1\n  /tom");
    tab.command("/");
    assert_eq!(tab.typed(tab.clip), "-- x... /kick 1\n  /tom");
    tab.command("/");
    assert!(!tab.edited(tab.clip));
    tab.act(Action::SelectAll);
    tab.command("/");
    assert_eq!(tab.typed(tab.clip), "-- x... /kick 1\n--   /tom");
}

#[test]
fn revert_puts_back_the_applied_text_and_undo_the_typing() {
    let mut tab = Tab::open("one");
    tab.window.type_text("new ");
    tab.act(Action::Menu(iced::Point::new(700.0, 700.0), None));
    let rows = crate::script_tab::menu::entries(&tab.window.app, tab.clip, None);
    let lit: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            crate::context_menu::Entry::Command { label, enabled, .. } => Some((*label, *enabled)),
            _ => None,
        })
        .collect();
    assert_eq!(
        lit,
        [
            ("Cut", false),
            ("Copy", false),
            ("Paste", true),
            ("Select All", true),
            ("Revert to Applied", true),
            ("Show in Reference", true),
            ("Save as Preset", false)
        ]
    );
    assert!(tab.window.app.overlay.is_some());
    // No key reaches the text while its menu is open.
    tab.window.type_text("q");
    assert_eq!(tab.typed(tab.clip), "new one");
    tab.act(Action::Revert);
    assert!(tab.window.app.overlay.is_none());
    assert_eq!(tab.typed(tab.clip), "one");
    tab.command("z");
    assert_eq!(tab.typed(tab.clip), "new one");
}

#[test]
fn the_menu_cuts_and_pastes() {
    let mut tab = Tab::open("one two");
    tab.act(Action::SelectAll);
    let text = &tab.pages().page(tab.clip).unwrap().text;
    assert_eq!(text.cut().as_deref(), Some("one two"));
    tab.act(Action::Pasted(Some("three\r\nfour".into())));
    assert_eq!(tab.typed(tab.clip), "three\nfour");
    tab.act(Action::Pasted(None));
    assert_eq!(tab.typed(tab.clip), "three\nfour");
}

#[test]
fn keys_typed_in_the_text_do_nothing_to_the_clip_behind_it() {
    let mut tab = Tab::open("");
    let content = tab.window.app.engine.content_id();
    for key in ["0", "b", "/"] {
        tab.window.key(Key::Character(key.into()));
    }
    tab.window.key(Key::Named(Named::Delete));
    tab.command("d");
    tab.command("a");
    tab.window.key(Key::Named(Named::Backspace));
    assert_eq!(tab.window.app.engine.content_id(), content);
    assert_eq!(tab.typed(tab.clip), "");
}

#[test]
fn a_script_of_other_line_ends_is_no_edit_until_it_is_typed_in() {
    let mut tab = at_end("--a\r\n--b");
    assert!(!tab.edited(tab.clip));
    assert_eq!(tab.applied(tab.clip), "--a\r\n--b");
    tab.window.type_text("x");
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "--a\n--bx");
}

#[test]
fn the_first_script_applied_in_a_new_clip_switches_its_loop_on_and_one_undo_takes_back_both() {
    let mut tab = Tab::open("");
    let (track, _) = tab.place(tab.clip);
    let at = tab.window.app.project().scenes.len();
    let name = String::new();
    tab.edit(ProjectEdit::AddScene { at, name });
    tab.edit(ProjectEdit::CreateClip {
        track,
        slot: at,
        length: qtable_engine::model::BeatTime::from_beats(4).unwrap(),
    });
    let held = |tab: &Tab| {
        let clip = tab.window.app.project().clip(track, at).unwrap();
        (clip.script.clone(), clip.looping)
    };
    tab.clip = tab.window.app.project().clip(track, at).unwrap().id;
    tab.show(tab.clip);
    tab.focus();
    tab.window.type_text("x... /kick");
    assert_eq!(held(&tab), (String::new(), false));
    tab.apply();
    assert_eq!(held(&tab), ("x... /kick".to_owned(), true));
    tab.undo_app();
    assert_eq!(held(&tab), (String::new(), false));
}

#[test]
fn an_empty_page_says_what_to_type_and_takes_it_from_the_start() {
    use super::super::view::PLACEHOLDER;
    assert_eq!(
        PLACEHOLDER,
        "Type a row, such as x... x... x... x...   /kick 1"
    );
    // The tab shows 76 letters at its least.
    assert!(PLACEHOLDER.len() <= 76);
    let mut tab = Tab::open("");
    let mut text = super::shown::Area(None);
    tab.window.operate(&mut text);
    let text = text.0.expect("the text is shown");
    tab.window
        .click(text.position() + iced::Vector::new(200.0, 12.0));
    tab.window.type_text("x");
    assert_eq!(tab.typed(tab.clip), "x");
}
