//! What is lit as a script plays.
use super::*;
use crate::control::LIVE_DARK;
use crate::script_tab::lights::pretend;
use crate::script_tab::view::HIGHLIGHT;
use qtable_engine::model::{
    BeatTime, GlobalQuantisation, NoteValue, QuantisationValue, Route, Track,
};
use qtable_engine::scheduler::ScriptPlace;
use qtable_engine::source::KeyId;
use std::time::{Duration, Instant};

const BEAT: &str = "k = x.\nk x. /kick 1\n  /light {hit.level}\n\n..x. in 1/2 /hat 1 -- soft";

/// Each lit part as `line: what it says`, those of each kind apart: the washes, the messages, the hits.
fn lit(tab: &Tab) -> [Vec<String>; 3] {
    let page = tab.pages().page(tab.clip).unwrap();
    let text = page.text.text();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut found = [vec![], vec![], vec![]];
    let lights = &tab.pages().lights;
    for lit in lights.lit(&LIVE_DARK, &page.changed.of(page)) {
        let kind = match (lit.wash, lit.ink) {
            (Some(wash), None) if wash == LIVE_DARK.step_wash => 0,
            (None, Some(ink)) if ink == LIVE_DARK.activity_ink => 1,
            (Some(wash), Some(ink)) => {
                assert_eq!((wash, ink), (LIVE_DARK.pad_hit, LIVE_DARK.pad_hit_ink));
                2
            }
            other => panic!("{other:?}"),
        };
        let said = lines[lit.line].get(lit.bytes.clone()).unwrap();
        found[kind].push(format!("{}: {said}", lit.line + 1));
    }
    found.iter_mut().for_each(|found| found.sort());
    found
}

fn none() -> [Vec<String>; 3] {
    Default::default()
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn play(tab: &mut Tab, beats: u32, hits: &[(u16, u16, Duration)]) {
    let at = BeatTime(u64::from(beats) * BeatTime::from_beats(1).unwrap().0);
    pretend(&mut tab.window.app, tab.clip, at, hits);
}

#[test]
fn steps_hits_and_messages_are_lit_where_they_stand() {
    let mut tab = Tab::open(BEAT);
    play(&mut tab, 0, &[(2, 0, ms(20)), (5, 0, ms(200))]);
    let [steps, messages, hits] = lit(&tab);
    assert_eq!(steps, ["1: x", "2: k", "5: ."]);
    assert_eq!(
        messages,
        ["2: /kick 1", "3: /light {hit.level}", "5: /hat 1"]
    );
    // The step in the name and the name are hit; the hat's hit is over, and its message still fades.
    assert_eq!(hits, ["1: x", "2: k"]);
    play(&mut tab, 1, &[(5, 0, ms(400))]);
    let [_, messages, hits] = lit(&tab);
    assert!(messages.is_empty() && hits.is_empty());
}

#[test]
fn a_changed_line_stays_dark_and_the_others_keep_their_lights() {
    let mut tab = Tab::open(BEAT);
    // A line above the rest, and a letter in the last.
    tab.act(Action::SelectAll);
    let text = format!("-- new\n{}", BEAT.replace("/hat 1", "/hat 12"));
    tab.act(Action::Pasted(Some(text)));
    play(&mut tab, 0, &[(2, 0, ms(20)), (5, 0, ms(20))]);
    let want = [
        vec!["2: x", "3: k"],
        vec!["3: /kick 1", "4: /light {hit.level}"],
        vec!["2: x", "3: k"],
    ];
    assert_eq!(lit(&tab), want);
    // Undone, it lights again.
    tab.command("z");
    play(&mut tab, 0, &[]);
    assert_eq!(lit(&tab)[0], ["1: x", "2: k", "5: ."]);
}

/// The player stands at the first beat of `text`, whatever the page holds.
fn begins(tab: &mut Tab, text: &str) {
    let lights = &mut tab.window.app.scripts.lights;
    lights.know(text);
    let bar = BeatTime::from_beats(4).unwrap();
    let text = KeyId::of(text);
    let at = BeatTime(0);
    lights.hear(Some(ScriptPlace { text, at, bar }), &[], Instant::now());
}

/// Ticks until `done`. What the player does comes late on a busy machine, so only one that never does it fails.
fn until(tab: &mut Tab, what: &str, mut done: impl FnMut(&Tab) -> bool) {
    let begun = Instant::now();
    loop {
        tab.send(Message::Tick);
        if done(tab) {
            return;
        }
        assert!(begun.elapsed() < ms(20_000), "{what}: {:?}", lit(tab));
        std::thread::sleep(ms(5));
    }
}

/// A tab whose clip holds `script` and has been launched, in a set that launches at each `quantisation`.
fn playing(script: &str, quantisation: QuantisationValue) -> Tab {
    let mut tab = Tab::open(script);
    let (track, slot) = tab.place(tab.clip);
    let mut project = tab.window.app.project().clone();
    // The discard port: nothing listens, and the messages go all the same.
    let output = Track::new_output(TrackId(201), "Lights", "127.0.0.1", 9);
    project.outputs.push(output);
    project.global_quantisation = GlobalQuantisation::Value(quantisation);
    let of = project.tracks.iter_mut().find(|held| held.id == track);
    of.unwrap().route = Route::single(TrackId(201));
    let engine = &mut tab.window.app.engine;
    engine.execute(Command::LoadProject(project)).unwrap();
    let launch = Command::LaunchClip { track, slot };
    engine.execute(launch).unwrap();
    tab
}

/// The engine plays it: what is heard is lit, an edit waits in the dark for its beat, and nothing stays lit.
#[test]
fn a_clip_that_plays_lights_its_text_until_it_stops() {
    let beat = QuantisationValue::Note(NoteValue::Quarter);
    let mut tab = playing("x in 1/8 /kick 1", beat);
    until(&mut tab, "a hit and its message", |tab| {
        lit(tab) == [["1: x"], ["1: /kick 1"], ["1: x"]].map(|one| one.map(String::from).to_vec())
    });
    // Changed and not applied, it is dark; applied, it is lit from its beat.
    tab.act(Action::SelectAll);
    tab.act(Action::Pasted(Some("x in 1/8 /tom 1".into())));
    tab.send(Message::Tick);
    assert_eq!(lit(&tab), none());
    tab.apply();
    let waits = |tab: &Tab| tab.pages().page(tab.clip).unwrap().sounding.is_some();
    if waits(&tab) {
        assert_eq!(lit(&tab), none());
    }
    until(&mut tab, "the new message", |tab| {
        lit(tab)[1] == ["1: /tom 1"]
    });
    // Highlight off: dark at once, and it stays so.
    tab.click(HIGHLIGHT);
    for _ in 0..10 {
        tab.send(Message::Tick);
        assert_eq!(lit(&tab), none());
        std::thread::sleep(ms(10));
    }
    assert!(tab.window.app.engine.script_hits().is_empty());
    // Off and on again at once, no hit from before comes late.
    for _ in 0..2 {
        tab.click(HIGHLIGHT);
    }
    until(&mut tab, "on and off", |tab| lit(tab) == none());
    std::thread::sleep(ms(80));
    let on = Instant::now();
    tab.click(HIGHLIGHT);
    tab.window.app.engine.light_script(Some(tab.clip));
    std::thread::sleep(ms(150));
    let hits = tab.window.app.engine.script_hits();
    assert!(
        hits.iter().all(|hit| hit.at + ms(2) >= on),
        "{hits:?} {on:?}"
    );
    until(&mut tab, "on again", |tab| !lit(tab)[2].is_empty());
    tab.window.app.engine.execute(Command::Stop).unwrap();
    until(&mut tab, "the stop", |tab| !tab.window.app.snapshot.playing);
    assert_eq!(lit(&tab), none());
}

#[test]
fn highlight_is_one_switch_for_every_clip_kept_on_this_computer() {
    let file = std::env::temp_dir().join(format!("qtable-highlight-{}.ron", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut tab = Tab::open(BEAT);
    tab.window
        .app
        .remote
        .use_settings_file(file.clone())
        .unwrap();
    tab.window.app.mark_saved();
    assert!(tab.window.app.remote.highlight_script(), "on at first");
    play(&mut tab, 0, &[]);
    tab.click(HIGHLIGHT);
    assert!(!tab.window.app.remote.highlight_script());
    assert_eq!(lit(&tab), none());
    assert!(!tab.window.app.is_dirty());
    let mut second = Tab::open(BEAT);
    second
        .window
        .app
        .remote
        .use_settings_file(file.clone())
        .unwrap();
    assert!(!second.window.app.remote.highlight_script());
    std::fs::remove_file(&file).unwrap();
    // A file that can't be written: it holds for the session, and the status bar says so.
    second
        .window
        .app
        .remote
        .use_settings_file("/nowhere/at/all.ron".into())
        .unwrap();
    second.click(HIGHLIGHT);
    assert!(!second.window.app.remote.highlight_script());
    assert_eq!(second.window.app.status.errors_reported(), 1);
}

/// A file from Windows: the player knows the text by its own line ends, the page by plain ones.
#[test]
fn a_text_with_other_line_ends_stays_lit_while_an_edit_waits() {
    let mut tab = playing("x in 1/8 /kick 1\r\n-- end", QuantisationValue::Bars(8));
    // Eight bars at this tempo are over a minute and a half, so the edit waits however slow the machine is.
    let slow = Command::SetTempo(20.0);
    tab.window.app.engine.execute(slow).unwrap();
    // The step is lit for as long as the text plays, which a hit isn't.
    let steps = |tab: &Tab| lit(tab)[0] == ["1: x"];
    until(&mut tab, "the step", steps);
    tab.window
        .chord(Key::Named(Named::ArrowDown), Modifiers::COMMAND);
    tab.window.type_text("!");
    tab.apply();
    let waits = |tab: &Tab| tab.pages().page(tab.clip).unwrap().sounding().is_some();
    assert!(waits(&tab), "it waits for its bar");
    // Another tab and back, which starts the lights afresh.
    let (track, slot) = tab.place(tab.clip);
    for view in [EditorTab::Events, EditorTab::Script] {
        let choose = Inspector::ChooseTab(track, slot, view);
        tab.send(Message::Inspector(choose));
        tab.send(Message::Tick);
    }
    until(&mut tab, "the older text's step", steps);
    assert!(waits(&tab), "it is the older text's");
}

/// Two pages count their changes each from the same number, and undo puts one in the other's place.
#[test]
fn a_page_that_takes_anothers_place_is_lit_where_its_own_lines_stand() {
    let mut tab = Tab::open(BEAT);
    tab.window.key(Key::Named(Named::Enter));
    let revision = |tab: &Tab| tab.pages().page(tab.clip).unwrap().text.revision();
    let typed = revision(&tab);
    let clip = tab.clip;
    let preset = format!("-- new\n-- preset\n{BEAT}");
    crate::script_tab::replace(&mut tab.window.app, clip, &preset).unwrap();
    tab.window.key(Key::Named(Named::Enter));
    assert_eq!(revision(&tab), typed, "the two count alike");
    // The old text sounds on while the new one waits.
    begins(&mut tab, BEAT);
    assert_eq!(lit(&tab)[0], ["4: x", "5: k", "8: ."]);
    tab.undo_app();
    assert_eq!(revision(&tab), typed);
    begins(&mut tab, BEAT);
    assert_eq!(lit(&tab)[0], ["2: x", "3: k", "6: ."]);
}
