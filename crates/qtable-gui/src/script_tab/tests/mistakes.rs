//! What Apply refuses, and what it says.
use super::*;
use crate::control::LIVE_DARK;
use crate::control::tall_text::Mark;
use crate::script_tab::{heard, mistakes};
use crate::status::Severity;

/// The lines with a bar, and those with a frame.
fn marked(tab: &Tab) -> (Vec<usize>, Vec<usize>) {
    let page = tab.pages().page(tab.clip).unwrap();
    let marks = mistakes::marks(&LIVE_DARK, page, &page.changed.of(page));
    let lines = |has: fn(&Mark) -> bool| marks.iter().filter(|m| has(m)).map(|m| m.line).collect();
    (lines(|m| m.bar.is_some()), lines(|m| m.outline.is_some()))
}

fn severity(tab: &Tab) -> Severity {
    tab.window.app.status.severity()
}

#[test]
fn a_mistake_is_said_on_apply_and_the_last_text_stays() {
    let mut tab = Tab::open("x... /kick 1");
    let end = |tab: &mut Tab| {
        tab.window
            .chord(Key::Named(Named::ArrowDown), Modifiers::COMMAND)
    };
    end(&mut tab);
    tab.window.key(Key::Named(Named::Enter));
    tab.window.type_text("x...");
    tab.window.key(Key::Named(Named::Space));
    tab.window.type_text("what");
    assert_eq!(tab.status(), None, "not while typing");
    assert_eq!(marked(&tab), (vec![1], vec![]));
    for _ in 0..2 {
        tab.apply();
        let said = tab.status().unwrap();
        assert!(said.starts_with("Script: Line 2: "), "{said}");
        assert_eq!(severity(&tab), Severity::Error);
        assert_eq!(marked(&tab), (vec![1], vec![1]));
        assert_eq!(tab.applied(tab.clip), "x... /kick 1");
    }
    // The word is selected, and typing takes its place.
    let page = tab.pages().page(tab.clip).unwrap();
    assert_eq!(page.text.copy().as_deref(), Some("what"));
    tab.window.type_text("/");
    assert_eq!(tab.typed(tab.clip), "x... /kick 1\nx... /");
    assert_eq!(marked(&tab), (vec![1], vec![]), "the line is another now");
    tab.window.type_text("tom");
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "x... /kick 1\nx... /tom");
    assert_eq!(marked(&tab), (vec![], vec![]));
    assert_eq!(tab.status(), None);
}

#[test]
fn the_frame_goes_with_its_line() {
    let mut tab = Tab::open("");
    tab.act(Action::Pasted(Some("x... what\nx... /a".into())));
    tab.apply();
    assert_eq!(marked(&tab).1, [0]);
    tab.window
        .chord(Key::Named(Named::ArrowUp), Modifiers::COMMAND);
    tab.window.key(Key::Named(Named::Enter));
    assert_eq!(marked(&tab).1, [1]);
}

fn applies(tab: &Tab) -> bool {
    tab.pages().page(tab.clip).unwrap().applies()
}

#[test]
fn a_refused_edit_that_is_reverted_leaves_nothing_to_apply_until_undo_brings_it_back() {
    let mut tab = Tab::open("x... /kick 1");
    tab.window.type_text("what ");
    tab.apply();
    assert_eq!(marked(&tab), (vec![0], vec![0]));
    assert_eq!(severity(&tab), Severity::Error);
    tab.act(Action::Revert);
    assert!(!applies(&tab));
    assert_eq!(marked(&tab), (vec![], vec![]));
    assert_eq!(tab.status(), None);
    tab.command("z");
    assert!(tab.edited(tab.clip) && applies(&tab));
    assert_eq!(marked(&tab), (vec![0], vec![0]));
    tab.apply();
    assert!(tab.status().unwrap().starts_with("Script: Line 1: "));
    // Taken back by undo, it is as gone as by a revert.
    while tab.edited(tab.clip) {
        tab.command("z");
    }
    assert!(!applies(&tab));
    assert_eq!((marked(&tab), tab.status()), ((vec![], vec![]), None));
}

/// A mistake can stand on a line the edit never touched, where what it took away was needed.
#[test]
fn a_reverted_edit_takes_its_mark_off_a_line_it_left_alone() {
    let mut tab = Tab::open("beat = x...\nbeat /kick 1");
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("beat /kick 1".into())));
    tab.apply();
    assert_eq!(marked(&tab).1, [0]);
    tab.act(Action::Revert);
    assert_eq!(marked(&tab).1, [0; 0]);
}

#[test]
fn a_clip_whose_applied_script_is_refused_can_always_be_applied_to_hear_why() {
    let mut tab = Tab::open("x... what");
    assert!(applies(&tab));
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("x... /a\nx... who".into())));
    tab.apply();
    assert!(tab.status().unwrap().starts_with("Script: Line 2: "));
    tab.act(Action::Revert);
    assert!(applies(&tab));
    assert_eq!(marked(&tab).1, [0]);
    assert_eq!(tab.status(), None, "it told of the edit");
    tab.apply();
    assert!(tab.status().unwrap().starts_with("Script: Line 1: "));
}

#[test]
fn the_button_refused_gives_the_text_the_keys() {
    let mut tab = Tab::open("");
    tab.window.type_text("what");
    tab.click(APPLY);
    assert!(tab.status().unwrap().starts_with("Script: Line 1: "));
    tab.window.type_text("-");
    assert_eq!(tab.typed(tab.clip), "-");
}

#[test]
fn a_set_that_brings_a_mistake_shows_it_and_apply_says_it() {
    let mut tab = Tab::open("x... what");
    assert_eq!(marked(&tab), (vec![], vec![0]));
    tab.apply();
    assert!(tab.status().unwrap().starts_with("Script: Line 1: "));
}

#[test]
fn lua_is_kept_with_a_notice() {
    let mut tab = Tab::open("");
    tab.window.type_text("lua");
    assert_eq!(marked(&tab), (vec![0], vec![0]));
    for _ in 0..2 {
        tab.apply();
        assert_eq!(tab.applied(tab.clip), "lua");
        assert_eq!(
            tab.status(),
            Some("Script: Lua doesn't play yet. The text is kept.")
        );
        assert_eq!(severity(&tab), Severity::Notice);
    }
}

#[test]
fn another_language_is_refused_and_the_text_stays() {
    let mut tab = Tab::open("");
    tab.window.type_text("python");
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "");
    assert_eq!(tab.typed(tab.clip), "python");
    assert!(tab.status().unwrap().contains("isn't a language"));
}

#[test]
fn a_text_that_plays_may_still_have_something_said_of_it() {
    let mut tab = Tab::open("");
    tab.act(Action::Pasted(Some("x... /kick 1 swing".into())));
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "x... /kick 1 swing");
    assert!(tab.status().unwrap().contains("swing after the message"));
    assert_eq!(severity(&tab), Severity::Notice);
}

/// Waits for `done`, a Tick at a time, as the window does.
fn until(tab: &mut Tab, done: impl Fn(&Tab) -> bool) {
    let begun = std::time::Instant::now();
    while !done(tab) {
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(10),
            "it never came"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        tab.send(Message::Tick);
    }
}

fn launch(tab: &mut Tab) {
    let (track, slot) = tab.place(tab.clip);
    tab.window
        .app
        .engine
        .execute(Command::LaunchClip { track, slot })
        .unwrap();
    until(tab, |tab| {
        let tracks = tab.window.app.engine.snapshot().tracks;
        tracks
            .iter()
            .any(|at| at.id == track && at.playing_slot == Some(slot))
    });
}

#[test]
fn a_text_that_waits_for_its_bar_keeps_its_bars_until_it_sounds() {
    let mut tab = Tab::open("x... /a");
    tab.window.type_text("x");
    tab.apply();
    assert_eq!(
        marked(&tab).0,
        [0; 0],
        "the clip isn't playing, so nothing waits"
    );
    launch(&mut tab);
    // Early in a bar, so that the next is well off.
    let beat = |tab: &Tab| {
        let beat = tab.window.app.engine.snapshot().current_beat;
        beat.0 as f64 / qtable_engine::model::TICKS_PER_BEAT as f64
    };
    until(&mut tab, |tab| beat(tab) % 4.0 < 2.0);
    let bar = (beat(&tab) / 4.0).floor() * 4.0 + 4.0;
    // A second edit before the first has come in waits as well, and the bars stay for the two.
    for _ in 0..2 {
        tab.window.type_text("x");
        tab.apply();
        assert_eq!(marked(&tab).0, [0]);
        assert!(!tab.edited(tab.clip));
    }
    until(&mut tab, |tab| marked(tab).0.is_empty());
    // The rows are asked for 60 ms ahead at the most.
    assert!(beat(&tab) > bar - 0.25, "{} of {bar}", beat(&tab));
    assert!(!tab.edited(tab.clip));
}

/// Waits for the middle of a bar: just before one there is next to nothing left to wait for.
fn mid_bar(tab: &mut Tab) {
    until(tab, |tab| {
        let beat = tab.window.app.engine.snapshot().current_beat.0
            / (qtable_engine::model::TICKS_PER_BEAT / 2);
        (1..4).contains(&(beat % 8))
    });
}

/// What is lit is what is heard: an undone text waits for its bar as an applied one does.
#[test]
fn an_undo_while_the_clip_plays_keeps_its_bars_until_it_sounds() {
    let mut tab = Tab::open("x... /a");
    launch(&mut tab);
    tab.window.type_text("x");
    tab.apply();
    until(&mut tab, |tab| marked(tab).0.is_empty());
    for step in [Tab::undo_app, Tab::redo_app] {
        mid_bar(&mut tab);
        step(&mut tab);
        assert_eq!(marked(&tab).0, [0]);
        assert!(!tab.edited(tab.clip));
        until(&mut tab, |tab| marked(tab).0.is_empty());
    }
    // Undone before it has come in, the text that sounds is the clip's again at once.
    mid_bar(&mut tab);
    tab.undo_app();
    assert_eq!(marked(&tab).0, [0]);
    tab.redo_app();
    assert_eq!(marked(&tab).0, [0; 0]);
}

#[test]
fn a_set_opened_names_the_clips_whose_scripts_dont_play() {
    let mut tab = Tab::open("lua");
    let project = tab.window.app.project().clone();
    let name = clip_of(&project, tab.clip).unwrap().2.name.clone();
    let said = heard::brought(&project).unwrap();
    assert!(said.starts_with(&format!("{name}: Script: Lua")), "{said}");
    let status = crate::status::StatusLine::for_project(&project);
    assert_eq!(status.severity(), Severity::Notice);
    assert!(status.message().unwrap().ends_with(&said));
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DuplicateClip { track, slot });
    let said = heard::brought(tab.window.app.project()).unwrap();
    assert!(said.ends_with("have scripts that don't play"), "{said}");
}

/// Said by the engine, and once.
#[test]
fn a_launch_that_plays_no_rows_names_the_clip() {
    for script in ["x... what", "lua"] {
        let mut tab = Tab::open(script);
        let (_, _, held) = clip_of(tab.window.app.project(), tab.clip).unwrap();
        let said = format!("Clip '{}': its script doesn't play, ", held.name);
        launch(&mut tab);
        until(&mut tab, |tab| {
            tab.status().is_some_and(|shown| shown.starts_with(&said))
        });
        let shown = tab.status().unwrap();
        assert_eq!(
            shown.matches("its script doesn't play").count(),
            1,
            "{shown}"
        );
    }
}
