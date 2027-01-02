//! Save as Preset, in the menu of a script's text.
use super::*;
use crate::context_menu::{MenuTarget, current_entries};

const LABEL: &str = "Save as Preset";

/// What the menu of the clip's text has for it, its Script tab shown: what the Info View says, and the message where it
/// is on.
fn entry(app: &mut App, clip: ClipId) -> (Id, Option<Message>) {
    let (track, slot, _) = script_tab::clip_of(app.project(), clip).unwrap();
    script_tab::show(app, track, slot);
    send(app, Message::Tick);
    let entries = current_entries(app, MenuTarget::Script(clip, None));
    let found = entries.into_iter().find_map(|entry| match entry {
        Entry::Command {
            label: LABEL,
            message,
            info,
            enabled,
            ..
        } => Some((info, enabled.then_some(message))),
        _ => None,
    });
    found.expect("the menu has it")
}

fn tab(app: &mut App, clip: ClipId, action: script_tab::Action) {
    send(
        app,
        Message::Inspector(crate::inspector::Message::Script(clip, action)),
    );
}

fn files(shelf: &Shelf) -> Vec<(String, String)> {
    let folder = qtable_engine::library::scripts::folder(&shelf.0);
    let entries = fs::read_dir(folder).into_iter().flatten();
    let mut files: Vec<_> = entries
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(&path).unwrap())
        })
        .collect();
    files.sort();
    files
}

#[test]
fn it_writes_the_text_under_the_clips_name_and_shows_it() {
    let shelf = Shelf::new("save");
    let mut app = open(&shelf, &["A"]);
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    );
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", "x /a\r\n\n-- é");
    let save = entry(&mut app, id).1.unwrap();
    let revision = app.project_revision();
    app.focus = crate::focus::Focus::Grid;
    send(&mut app, save.clone());
    assert_eq!(status(&app), "Saved Beat as a script preset");
    assert!(app.chrome.browser_open);
    assert_eq!(app.browser.selected, Some(script("Beat")));
    assert_eq!(app.focus, crate::focus::Focus::Grid, "the keys stay put");

    send(&mut app, save);
    assert_eq!(status(&app), "Saved Beat 2 as a script preset");
    assert_eq!(app.browser.selected, Some(script("Beat 2")));
    let text = "x /a\r\n\n-- é".to_owned();
    assert_eq!(
        files(&shelf),
        [
            ("Beat 2.qscript".to_owned(), text.clone()),
            ("Beat.qscript".to_owned(), text)
        ]
    );
    assert_eq!(app.project_revision(), revision, "the set is as it was");
}

#[test]
fn it_is_off_with_no_script() {
    let shelf = Shelf::new("save-off");
    let mut app = open(&shelf, &["A"]);
    let a = track(&app, "A");
    let empty = clip(&mut app, (a, 0), "Beat", " \n");
    assert!(matches!(entry(&mut app, empty), (Id::SaveScriptNone, None)));
    // One with no name still gets a file.
    let nameless = clip(&mut app, (a, 1), "", BEAT);
    let save = entry(&mut app, nameless).1.unwrap();
    send(&mut app, save);
    assert_eq!(status(&app), "Saved Script as a script preset");
}

#[test]
fn it_is_off_until_an_edit_is_applied_or_reverted() {
    use script_tab::Action;
    let shelf = Shelf::new("save-edited");
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    // A clip's first script, typed and not applied, is an edit as any other is.
    for (slot, script) in [(0, BEAT), (1, "")] {
        let id = clip(&mut app, (at.0, slot), "Beat", script);
        type_over(&mut app, id, "x /typed");
        assert!(matches!(entry(&mut app, id), (Id::SaveScriptEdited, None)));
        tab(&mut app, id, Action::Apply);
        assert_eq!(entry(&mut app, id).0, Id::SaveScript);
        type_over(&mut app, id, "x /more");
        tab(&mut app, id, Action::Revert);
        let save = entry(&mut app, id).1.unwrap();
        send(&mut app, save);
    }
    let saved: Vec<_> = files(&shelf).into_iter().map(|(_, text)| text).collect();
    assert_eq!(saved, ["x /typed"; 2]);
}

#[test]
fn the_clips_own_menu_has_no_save() {
    let shelf = Shelf::new("save-home");
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    clip(&mut app, at, "Beat", BEAT);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::Select(at.0, at.1)),
    );
    let labels: Vec<_> = current_entries(&app, MenuTarget::Slot)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Command { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Rename"), "{labels:?}");
    assert!(
        !labels.iter().any(|label| label.contains("Preset")),
        "{labels:?}"
    );
}

#[test]
fn a_save_that_fails_says_why() {
    let shelf = Shelf::new("save-fails");
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", BEAT);
    let save = entry(&mut app, id).1.unwrap();
    // A file where the library should be.
    fs::write(&shelf.0, "in the way").unwrap();
    send(&mut app, save.clone());
    let start = "Can't save the script of Beat: ";
    assert!(status(&app).starts_with(start), "{}", status(&app));
    assert_eq!(app.status.severity(), Severity::Error);
    fs::remove_file(&shelf.0).unwrap();
    // No test's app knows a library until it is given one.
    app.presets.use_folder(None);
    send(&mut app, save);
    assert_eq!(status(&app), presets::NO_LIBRARY);
}
