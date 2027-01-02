//! Saving, quitting and opening another set with an edit that isn't applied.
use super::*;
use crate::files::{
    CANCEL_LABEL, GO_ON_LABEL, Intent, QUIT_LABEL, SAVE_LABEL, SaveStamp, question, quit_would_lose,
};
use crate::messages::FileMessage;
use crate::status::Severity;
use rfd::MessageDialogResult as Answer;

/// A saved set, with one clip, `Mixed`, whose script has an edit.
fn edited() -> Tab {
    let mut tab = Tab::open("--");
    tab.window.app.mark_saved();
    assert!(!quit_would_lose(&tab.window.app));
    tab.window.type_text("x");
    tab
}

fn close() -> Intent {
    Intent::Close(iced::window::Id::unique())
}

fn file(tab: &mut Tab, message: FileMessage) {
    tab.send(Message::Files(message));
}

fn saved(tab: &mut Tab, after: Option<Intent>) {
    let stamp = SaveStamp::capture(&tab.window.app);
    let path = Ok("set.qtable".into());
    file(tab, FileMessage::ProjectSaved(path, stamp, after));
}

#[test]
fn a_save_says_that_the_edit_is_not_in_it() {
    let mut tab = edited();
    saved(&mut tab, None);
    assert_eq!(
        tab.status(),
        Some("Saved. Mixed has a script edit that isn't applied, and not saved.")
    );
    assert_eq!(tab.window.app.status.severity(), Severity::Notice);
    assert!(tab.edited(tab.clip));
    // Applied and saved, there is nothing to say.
    tab.window.key(Key::Named(Named::Backspace));
    saved(&mut tab, None);
    assert_eq!(tab.status(), None);
}

#[test]
fn leaving_the_set_asks_and_names_the_clip() {
    let tab = edited();
    let app = &tab.window.app;
    assert!(!app.is_dirty() && quit_would_lose(app));
    let asked = |intent| question(app, intent).unwrap().text;
    let edit = "Mixed has a script edit that isn't applied.";
    assert_eq!(asked(close()), format!("{edit} Quitting loses it."));
    assert_eq!(asked(Intent::New), format!("{edit} A new set loses it."));
    let opens = format!("{edit} Opening another set loses it.");
    assert_eq!(asked(Intent::Open), opens);
    assert_eq!(asked(Intent::Handed), opens);
}

#[test]
fn several_clips_are_named() {
    let mut tab = edited();
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DuplicateClip { track, slot });
    let copy = tab.window.app.project().clip(track, slot + 1).unwrap().id;
    tab.show(copy);
    tab.focus();
    tab.window.type_text("y");
    let text = question(&tab.window.app, close()).unwrap().text;
    assert_eq!(
        text,
        "Save changes before continuing? Mixed and Mixed copy have script edits that aren't applied. \
         Saving doesn't keep them."
    );
}

#[test]
fn only_a_yes_loses_it() {
    for (label, kept) in [(CANCEL_LABEL, true), (GO_ON_LABEL, false)] {
        let mut tab = edited();
        file(&mut tab, FileMessage::New);
        assert!(tab.window.app.file_intent_pending, "it asks");
        assert!(tab.edited(tab.clip));
        let answer = Answer::Custom(label.into());
        file(&mut tab, FileMessage::DiscardChoice(Intent::New, answer));
        assert!(!tab.window.app.file_intent_pending);
        assert_eq!(tab.pages().page(tab.clip).is_some(), kept, "{label}");
    }
    let quit = crate::files::discard_action(Answer::Custom(QUIT_LABEL.into()));
    assert_eq!(quit, crate::files::DiscardAction::Discard);
}

#[test]
fn a_save_on_the_way_out_asks_again_of_the_edit() {
    let mut tab = edited();
    tab.edit(ProjectEdit::AddScene {
        at: 1,
        name: String::new(),
    });
    file(&mut tab, FileMessage::New);
    let answer = Answer::Custom(SAVE_LABEL.into());
    file(&mut tab, FileMessage::DiscardChoice(Intent::New, answer));
    saved(&mut tab, Some(Intent::New));
    assert!(!tab.window.app.is_dirty());
    assert!(tab.window.app.file_intent_pending, "it asks of the edit");
    assert!(tab.edited(tab.clip));
}
