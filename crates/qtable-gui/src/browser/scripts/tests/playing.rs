//! A script dropped on a clip that plays, with the player running.
use super::*;
use crate::undo::Step;
use qtable_engine::model::TICKS_PER_BEAT;
use std::time::Instant;

/// The older text that the clip's tab says still sounds.
fn sounding(app: &App, clip: ClipId) -> Option<&str> {
    app.scripts.page(clip).expect("a page").sounding()
}

fn waits(app: &App, clip: ClipId) -> bool {
    sounding(app, clip).is_some()
}

/// How far the clip in the track's slot has played, in beats.
fn played(app: &App, (track, slot): (TrackId, usize)) -> Option<f64> {
    let tracks = app.engine.snapshot().tracks;
    let track = tracks.iter().find(|at| at.id == track)?;
    let plays = track.playing_slot == Some(slot);
    track.play_position_beats.filter(|_| plays)
}

/// Waits for `done`, a Tick at a time, as the window does.
fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let begun = Instant::now();
    while !done(app) {
        assert!(begun.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::sleep(Duration::from_millis(5));
        send(app, Message::Tick);
    }
}

fn launch(app: &mut App, at: (TrackId, usize)) {
    let (track, slot) = at;
    let launch = Command::LaunchClip { track, slot };
    app.engine.execute(launch).unwrap();
    until(app, |app| played(app, at).is_some());
}

#[test]
fn it_waits_for_its_bar_as_an_applied_text_does_and_the_tab_hears_it_begin() {
    let shelf = Shelf::new("playing");
    shelf.put("Kick", BEAT);
    // The clip's tab has been shown; it holds typing; it was never shown.
    for (shown, typing) in [(true, false), (true, true), (false, false)] {
        let what = format!("shown {shown}, typing {typing}");
        let mut app = open(&shelf, &["A"]);
        let at = (track(&app, "A"), 0);
        let id = clip(&mut app, at, "Beat", "x /old");
        if typing {
            type_over(&mut app, id, "x /typed");
        } else if shown {
            script_tab::show(&mut app, at.0, at.1);
            send(&mut app, Message::Tick);
        }
        assert_eq!(app.scripts.page(id).is_some(), shown, "{what}");
        launch(&mut app, at);
        drop_on(&mut app, script("Kick"), slot(at));
        assert_eq!(held(&app, at), Some(("Beat", BEAT)), "{what}");
        assert_eq!(typed(&app, id), BEAT, "{what}");
        // It waits through the bar. The place is read after the tab, so a slow machine can't make this fail.
        let mut looked = 0;
        loop {
            send(&mut app, Message::Tick);
            let old = sounding(&app, id).map(str::to_owned);
            if app.engine.snapshot().current_beat.0 >= 3 * TICKS_PER_BEAT {
                break;
            }
            assert_eq!(old.as_deref(), Some("x /old"), "{what}");
            looked += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(looked > 0, "{what}: it was never seen to wait");
        until(&mut app, |app| !waits(app, id));
        // The player asks for a script's answers 40 ms before they are due, and says then that the text is in.
        let beat = app.engine.snapshot().current_beat.0;
        assert!(beat >= 4 * TICKS_PER_BEAT - 100, "{what}: {beat}");
    }
}

#[test]
fn undone_before_its_bar_the_old_script_has_never_stopped() {
    let shelf = Shelf::new("playing-undo");
    shelf.put("Kick", BEAT);
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", "x /old");
    launch(&mut app, at);
    drop_on(&mut app, script("Kick"), slot(at));
    assert!(waits(&app, id));
    undo(&mut app, Step::Undo);
    assert_eq!(held(&app, at), Some(("Beat", "x /old")));
    assert!(!waits(&app, id));
}

/// Waits for the middle of a bar: just before one there is next to nothing left to wait for.
fn mid_bar(app: &mut App) {
    until(app, |app| {
        let beat = app.engine.snapshot().current_beat.0 / (TICKS_PER_BEAT / 2);
        (1..4).contains(&(beat % 8))
    });
}

/// With and without typing that the load put by, whose page comes back with the undo.
#[test]
fn undone_once_it_sounds_the_old_script_waits_for_its_bar() {
    let shelf = Shelf::new("playing-back");
    shelf.put("Kick", BEAT);
    for typing in [false, true] {
        let mut app = open(&shelf, &["A"]);
        let at = (track(&app, "A"), 0);
        let id = clip(&mut app, at, "Beat", "x /old");
        if typing {
            type_over(&mut app, id, "x /typed");
        }
        launch(&mut app, at);
        drop_on(&mut app, script("Kick"), slot(at));
        until(&mut app, |app| !waits(app, id));
        for (step, sounds) in [(Step::Undo, BEAT), (Step::Redo, "x /old")] {
            mid_bar(&mut app);
            undo(&mut app, step);
            assert_eq!(sounding(&app, id), Some(sounds), "typing {typing}");
            until(&mut app, |app| !waits(app, id));
        }
        mid_bar(&mut app);
        undo(&mut app, Step::Undo);
        assert_eq!(script_tab::holds_edit(&app, id), typing);
        undo(&mut app, Step::Redo);
        assert!(!waits(&app, id), "the preset has never stopped");
    }
}

#[test]
fn a_text_that_cannot_play_waits_for_nothing() {
    let shelf = Shelf::new("playing-torn");
    shelf.put("Torn", "x..? (");
    let mut app = open(&shelf, &["A"]);
    let at = (track(&app, "A"), 0);
    let id = clip(&mut app, at, "Beat", "x /old");
    launch(&mut app, at);
    drop_on(&mut app, script("Torn"), slot(at));
    assert!(!waits(&app, id));
}
