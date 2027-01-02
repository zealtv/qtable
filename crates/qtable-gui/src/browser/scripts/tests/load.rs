//! What a drop, Return and a double-click do with a script.
use super::*;
use crate::undo::Step;

#[test]
fn on_a_clip_it_replaces_the_script_alone_in_one_step() {
    let shelf = Shelf::new("replace");
    shelf.put("Drums/Kick", BEAT);
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", "x /old");
    let before = app.project().clone();
    let drag = drag_over(&mut app, script("Drums/Kick"), slot(at));
    assert_eq!((drag.over, &drag.refused), (Some(slot(at)), &None));
    browser(&mut app, BrowserAction::Release);
    let mut wanted = before.clone();
    let held_slot = &mut wanted.track_mut(at.0).unwrap().slots[0];
    held_slot.clip.as_mut().unwrap().script = BEAT.into();
    assert_eq!(*app.project(), wanted, "the script and nothing else");
    assert_eq!(status(&app), "Loaded Kick in Beat");
    // Its Script tab shows it.
    assert_eq!(app.selection.clip.map(|at| (at.track, at.slot)), Some(at));
    assert!(app.chrome.detail_open);
    assert_eq!(typed(&app, id), BEAT);
    undo(&mut app, Step::Undo);
    assert_eq!(*app.project(), before, "one undo");
}

#[test]
fn in_an_empty_slot_it_makes_a_clip_named_after_the_file() {
    let shelf = Shelf::new("make");
    shelf.put("Drums/Kick", BEAT);
    let mut app = open(&shelf, &["A", "B"]);
    let at = (track(&app, "B"), 2);
    let before = app.project().clone();
    drop_on(&mut app, script("Drums/Kick"), slot(at));
    assert_eq!(held(&app, at), Some(("Kick", BEAT)));
    assert_eq!(status(&app), "Loaded Kick in a new clip on B");
    let views = &app.clip_view.editor.views;
    let made = app.project().clip(at.0, at.1).unwrap();
    assert!(made.looping);
    let id = made.id;
    assert_eq!(views.choice(app.project(), at.0, id).tab, EditorTab::Script);
    undo(&mut app, Step::Undo);
    assert_eq!(*app.project(), before, "one undo");
}

#[test]
fn return_and_a_double_click_use_the_selected_slot() {
    let shelf = Shelf::new("keys");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A"]);
    let a = track(&app, "A");
    clip(&mut app, (a, 0), "Beat", "");
    let clock = crate::gesture_clock::test::Clock::new();
    let select = |app: &mut App, slot| {
        send(app, Message::Grid(crate::grid::Action::Select(a, slot)));
        app.focus = crate::focus::Focus::Browser;
        app.browser.selected = Some(script("Kick"));
    };
    for slot in [0, 1] {
        select(&mut app, slot);
        key(&mut app, Named::Enter);
    }
    select(&mut app, 2);
    clock.advance(Duration::from_secs(1));
    for _ in 0..2 {
        browser(&mut app, BrowserAction::Press(script("Kick")));
        browser(&mut app, BrowserAction::Release);
    }
    let all: Vec<_> = (0..3).map(|slot| held(&app, (a, slot)).unwrap()).collect();
    assert_eq!(all, [("Beat", BEAT), ("Kick", BEAT), ("Kick", BEAT)]);

    // A track alone is no slot.
    let revision = app.project_revision();
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(a, false)),
    );
    app.focus = crate::focus::Focus::Browser;
    key(&mut app, Named::Enter);
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        status(&app),
        "Select a clip or an empty slot to load a script"
    );
}

#[test]
fn the_drag_says_what_letting_go_would_do() {
    let shelf = Shelf::new("words");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A", "B", "C"]);
    let (a, b) = (track(&app, "A"), track(&app, "B"));
    clip(&mut app, (a, 0), "Beat", BEAT);
    clip(&mut app, (a, 1), "", "");
    edit(&mut app, ProjectEdit::CreateGroup { tracks: vec![b] });
    let group = app.project().track(b).unwrap().group.unwrap();
    edit(
        &mut app,
        ProjectEdit::AddOutput {
            name: "Out".into(),
            host: "127.0.0.1".into(),
            port: 9100,
        },
    );
    let (output, main) = (app.project().outputs[0].id, app.project().main.id);
    for (target, words) in [
        (slot((a, 0)), Ok("Replace the script of Beat: Kick")),
        (slot((a, 1)), Ok("Script for a clip with no name: Kick")),
        (slot((a, 2)), Ok("New clip: Kick")),
        (slot((a, 3)), Err(NOWHERE)),
        (DropTarget::Column(a), Err(NOWHERE)),
        (DropTarget::Empty, Err(NOWHERE)),
        (
            DropTarget::Chain {
                track: a,
                before: None,
            },
            Err(NOWHERE),
        ),
        (DropTarget::Column(group), Err(IN_A_GROUP)),
        (DropTarget::Column(output), Err(NO_CLIPS)),
        (DropTarget::Column(main), Err(NO_CLIPS)),
        (DropTarget::Outputs, Err(NO_CLIPS)),
    ] {
        let revision = app.project_revision();
        let drag = drag_over(&mut app, script("Kick"), target);
        let (over, refused) = (drag.over, drag.refused.clone());
        let landing = drag.landing;
        match words {
            Ok(words) => {
                assert_eq!(over, Some(target), "it lights");
                let said = landing.unwrap().words(app.project(), "Kick");
                assert_eq!((said.as_str(), refused), (words, None));
                browser(&mut app, BrowserAction::Cancel);
            }
            Err(why) => {
                assert_eq!((over, refused.as_deref()), (None, Some(why)), "{target:?}");
                browser(&mut app, BrowserAction::Release);
                assert_eq!(status(&app), why, "{target:?}");
            }
        }
        assert_eq!(app.project_revision(), revision);
    }
}

#[test]
fn typing_that_is_not_applied_waits_for_the_undo_of_the_load() {
    let shelf = Shelf::new("typing");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", "x /old");
    type_over(&mut app, id, "x /typed");
    drop_on(&mut app, script("Kick"), slot(at));
    assert_eq!(
        status(&app),
        "Loaded Kick in Beat; Undo brings back its unapplied edit"
    );
    for _ in 0..2 {
        assert_eq!(held(&app, at), Some(("Beat", BEAT)));
        assert_eq!(typed(&app, id), BEAT);
        assert!(!script_tab::holds_edit(&app, id));
        undo(&mut app, Step::Undo);
        assert_eq!(held(&app, at), Some(("Beat", "x /old")));
        assert_eq!(typed(&app, id), "x /typed");
        assert!(script_tab::holds_edit(&app, id));
        undo(&mut app, Step::Redo);
    }
    // What is typed over the preset isn't lost to that undo either.
    type_over(&mut app, id, "x /more");
    undo(&mut app, Step::Undo);
    assert_eq!(typed(&app, id), "x /typed");
    undo(&mut app, Step::Redo);
    assert_eq!(typed(&app, id), "x /more");
}

#[test]
fn the_text_a_clip_has_already_leaves_its_typing_alone() {
    let shelf = Shelf::new("same");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", BEAT);
    type_over(&mut app, id, "x /typed");
    let revision = app.project_revision();
    drop_on(&mut app, script("Kick"), slot(at));
    assert_eq!(app.project_revision(), revision);
    assert_eq!(typed(&app, id), "x /typed");
    assert_eq!(status(&app), "Beat has that script already");
}

#[test]
fn it_names_the_controls_the_track_lacks_and_makes_none() {
    let shelf = Shelf::new("controls");
    shelf.put("Hats", WANTS);
    let mut app = open(&shelf, &["A"]);
    let a = track(&app, "A");
    clip(&mut app, (a, 0), "Beat", "");
    let lacks = "Add controls makes busy and tone, which the track lacks";
    for (slot_at, start) in [
        (0, "Loaded Hats in Beat"),
        (1, "Loaded Hats in a new clip on A"),
    ] {
        drop_on(&mut app, script("Hats"), slot((a, slot_at)));
        assert_eq!(status(&app), format!("{start}; {lacks}"));
        assert!(app.project().track(a).unwrap().devices.is_empty());
    }
    // One press of the button the words name makes them.
    let id = app.project().clip(a, 1).unwrap().id;
    let add = crate::inspector::Message::Script(id, crate::script_tab::Action::AddControls);
    send(&mut app, Message::Inspector(add));
    assert_eq!(app.project().track(a).unwrap().devices.len(), 1);
    drop_on(&mut app, script("Hats"), slot((a, 2)));
    assert_eq!(status(&app), "Loaded Hats in a new clip on A");
}

#[test]
fn a_text_that_cannot_play_lands_and_is_said() {
    let shelf = Shelf::new("silent");
    shelf.put("Torn", "x... /kick\nx..? (");
    shelf.put("Drift", "lua\nplay()");
    let mut app = open(&shelf, &["A"]);
    let a = track(&app, "A");
    drop_on(&mut app, script("Torn"), slot((a, 0)));
    assert_eq!(held(&app, (a, 0)), Some(("Torn", "x... /kick\nx..? (")));
    let start = "Loaded Torn in a new clip on A; it doesn't play. Line 2: ";
    assert!(status(&app).starts_with(start), "{}", status(&app));
    drop_on(&mut app, script("Drift"), slot((a, 0)));
    assert_eq!(held(&app, (a, 0)), Some(("Torn", "lua\nplay()")));
    assert_eq!(status(&app), "Loaded Drift in Torn; Lua doesn't play yet");
}

#[test]
fn a_file_that_is_no_script_is_refused_with_the_reason() {
    let shelf = Shelf::new("refused");
    shelf.put("Bytes", b"x... /kick \xff");
    shelf.put("Blank", " \n");
    shelf.put(
        "Long",
        "-".repeat(qtable_engine::library::scripts::LONGEST + 1),
    );
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let revision = app.project_revision();
    for (name, why) in [
        ("Bytes", "it isn't UTF-8 text"),
        ("Blank", "it holds no text"),
        (
            "Long",
            "it is longer than 1024 KB, the most a script preset may be",
        ),
    ] {
        let why = format!("Can't load {name}: {why}");
        // The press has read it, so the drag says so before anything is let go.
        let drag = drag_over(&mut app, script(name), slot(at));
        assert_eq!((drag.over, drag.refused.as_ref()), (None, Some(&why)));
        browser(&mut app, BrowserAction::Release);
        assert_eq!(status(&app), why);
        assert_eq!(app.status.severity(), Severity::Error);
    }
    assert_eq!(app.project_revision(), revision);
}

#[test]
fn it_lands_where_it_was_dropped_or_nowhere() {
    let shelf = Shelf::new("late");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A", "B"]);
    let (a, b) = (track(&app, "A"), track(&app, "B"));
    clip(&mut app, (a, 0), "Beat", "");
    // Its clip has moved by the time the file is read.
    let task = drop_held(&mut app, script("Kick"), slot((a, 0)));
    let (from, to) = ((a, 0), (b, 1));
    edit(&mut app, ProjectEdit::MoveClip { from, to });
    drive(&mut app, task, true);
    assert_eq!(held(&app, (b, 1)), Some(("Beat", BEAT)));
    assert_eq!(held(&app, (a, 0)), None);

    // Its clip has gone, or its empty slot has been filled.
    let gone = "Can't load Kick: the place it was dropped on has gone";
    let task = drop_held(&mut app, script("Kick"), slot((b, 1)));
    edit(&mut app, ProjectEdit::DeleteClip { track: b, slot: 1 });
    drive(&mut app, task, true);
    assert_eq!((held(&app, (b, 1)), status(&app)), (None, gone));
    let task = drop_held(&mut app, script("Kick"), slot((a, 2)));
    clip(&mut app, (a, 2), "Other", "");
    drive(&mut app, task, true);
    assert_eq!(held(&app, (a, 2)), Some(("Other", "")));
    assert_eq!(status(&app), gone);

    // Another set is open.
    let task = drop_held(&mut app, script("Kick"), slot((a, 1)));
    app.reset_for_project();
    drive(&mut app, task, true);
    assert_eq!(held(&app, (a, 1)), None);
}
