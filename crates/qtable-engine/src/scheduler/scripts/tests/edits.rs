//! A script edited while its clip plays.
use super::*;

/// The set with `text` in its first clip, launched there, the set's launch quantisation a beat.
fn written(mut p: Project, text: &str) -> Play {
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
    p.clip_mut(TRACK, 0).unwrap().script = text.into();
    let programs = Programs::default().rebuild(&p);
    let mut play = Play::with(p, std::iter::empty());
    play.planner.programs = programs;
    play.launch(0, 0);
    play
}

/// At 620 ms, so that the edit comes in at 1000.
#[test]
fn an_edit_comes_in_at_the_next_boundary_with_its_beats_counting_on() {
    let mut play = written(project(), "1 2 3 4 in 2 key c major /a {hit.note}");
    play.play_to(620);
    play.write(0, "1 2 3 4 in 4 key c major /b {hit.note}");
    play.play_to(2100);
    let want = [
        (0, "/a 60"),
        (250, "/a 62"),
        (500, "/a 64"),
        (750, "/a 65"),
        (1000, "/b 64"),
        (1500, "/b 65"),
        (2000, "/b 60"),
    ];
    assert_eq!(play.sent(OUT), want);
    assert_eq!(play.scripts.running(), 1);
}

/// The boundary is 20 ms off and the answers reach past it; the early output has sent past it already, so
/// the edit takes the next.
#[test]
fn an_edit_takes_back_what_no_output_has_sent_and_nothing_that_one_has() {
    let mut play = written(project(), "x in 1/8 /a 1");
    play.play_to(980);
    play.write(0, "x in 1/8 /b 1");
    play.play_to(1400);
    let (a, b): (Vec<_>, Vec<_>) = play.sent(OUT).into_iter().partition(|w| w.1 == "/a 1");
    assert!(a.iter().all(|w| w.0 < 1000) && a.len() == 16, "{a:?}");
    assert!(b[0].0.abs_diff(1000) <= 1 && b.len() == 7, "{b:?}");

    let mut play = written(spread(project()), "x in 1/8 /a 1");
    play.play_to(980);
    play.write(0, "x in 1/8 /b 1");
    play.play_to(2000);
    let first = |output| {
        let sent = play.sent(output).into_iter();
        let (a, b): (Vec<_>, Vec<_>) = sent.partition(|w| w.1 == "/a 1");
        (a.len(), b[0].0)
    };
    // The early output's are 24 by the same beat, 200 ms sooner.
    assert_eq!(first(OUT), (24, 1500));
    assert_eq!(first(LATE), (24, 1530));
    assert_eq!(first(EARLY), (24, 1300));
}

#[test]
fn with_no_quantisation_an_edit_comes_in_where_the_answers_end() {
    let mut play = written(project(), "x in 1/8 /a 1");
    play.edit(|p| p.global_quantisation = GlobalQuantisation::None);
    play.play_to(980);
    play.write(0, "x in 1/8 /b 1");
    play.play_to(1400);
    let times = play.times(OUT);
    assert_eq!(times.len(), 23, "one each time: {times:?}");
    let first = play.sent(OUT).into_iter().find(|w| w.1 == "/b 1").unwrap();
    // The answers reach 40 to 60 ms past 980, and a mark falls on each 62.5.
    assert!(first.0.abs_diff(1062) <= 1, "{first:?}");
}

#[test]
fn a_mistake_leaves_the_last_good_text_playing_and_the_next_launch_says_it() {
    let mut play = written(project(), "x in 1 /a 1");
    play.play_to(700);
    play.write(0, "x in 1 /a 1\nx in qq /b 1");
    play.play_to(1900);
    assert_eq!(play.times(OUT), [0, 500, 1000, 1500]);
    assert_eq!(play.scripts.notes().count(), 0);
    play.launch(0, 4);
    play.play_to(2400);
    assert_eq!(play.times(OUT).len(), 4, "the clip plays on without rows");
    assert_eq!(play.went.last().unwrap().2, "/hit");
    let said: Vec<_> = play.scripts.notes().map(|note| note.text()).collect();
    let why = crate::clip_script::unplayable("x in 1 /a 1\nx in qq /b 1").unwrap();
    let want = format!(
        "Clip 'clip': its script doesn't play, for line 2: {}",
        why.said
    );
    assert_eq!(said, [want]);
    // Mended while it plays, it comes in.
    play.write(0, "x in 1 /b 1");
    play.play_to(3100);
    let last = play.sent(OUT).split_off(4);
    assert_eq!(last, [(2500, "/b 1"), (3000, "/b 1")]);
}

#[test]
fn a_text_taken_away_ends_and_one_given_to_a_playing_clip_begins() {
    let mut play = written(project(), "x in 1/2 /a 1");
    play.play_to(600);
    play.write(0, "");
    play.play_to(2100);
    assert_eq!(play.times(OUT), [0, 250, 500, 750]);
    assert_eq!(play.scripts.running(), 0);
    // On the even beats of the clip: the first after 2500, where it comes in, is at 3000.
    play.write(0, "x . in 2 /b 1");
    play.play_to(3900);
    assert_eq!(play.times(OUT)[4..], [3000]);

    let mut play = written(project(), "");
    play.play_to(600);
    assert!(play.planner.voices[0].script.is_none());
    play.write(0, "x in 1 /b 1");
    play.play_to(1600);
    assert_eq!(play.times(OUT), [1000, 1500]);
}

/// A clip that is over and sounds again has its script begun again there, in the same launch: what is wrong with
/// its controls was told of, and is told again only of a text that an edit brings.
#[test]
fn a_clip_that_sounds_again_tells_nothing_twice() {
    let over = || {
        let mut p = project();
        let clip = p.clip_mut(TRACK, 0).unwrap();
        clip.looping = false;
        let follow = &mut clip.follow_actions;
        follow.actions.enabled = true;
        (follow.linked, follow.time) = (false, BeatTime(64 * BEAT));
        let mut play = written(p, "x in 1 /a {surface.nope}");
        play.play_to(3100);
        assert_eq!(play.scripts.notes().count(), 1);
        play
    };
    for (text, told) in [(None, 0), (Some("x in 1 /b {surface.nope}"), 1)] {
        let mut play = over();
        if let Some(text) = text {
            play.write(0, text);
        }
        play.edit(|p| p.clip_mut(TRACK, 0).unwrap().looping = true);
        play.play_to(3600);
        assert_eq!(play.scripts.running(), 1);
        assert_eq!(play.scripts.notes().count(), told, "{text:?}");
    }
}

/// Each edit before the boundary takes the place of the one before it, and an undo back to what plays
/// leaves it as it is, its memory and all.
#[test]
fn edits_before_the_boundary_replace_each_other_and_an_undo_changes_nothing() {
    let mut play = written(project(), "x in 1 /a 1");
    play.play_to(600);
    let run = |play: &Play| play.planner.voices[0].script.as_ref().unwrap().run;
    let first = run(&play);
    play.write(0, "x in 1 /b 1");
    play.play_to(700);
    play.write(0, "x in 1 /c 1");
    play.play_to(1100);
    assert_ne!(run(&play), first);
    let second = run(&play);
    play.write(0, "x in 1 /b 1");
    play.play_to(1200);
    play.write(0, "x in 1 /c 1");
    play.play_to(2100);
    assert_eq!(run(&play), second);
    let sent: Vec<_> = play.sent(OUT).iter().map(|w| w.1).collect();
    assert_eq!(sent, ["/a 1", "/a 1", "/c 1", "/c 1", "/c 1"]);
}

#[test]
fn an_edit_to_another_clip_leaves_a_script_that_failed_alone() {
    let mut play = written(project(), "x in 1 /a 1");
    play.play_to(600);
    let script = play.planner.voices[0].script.as_mut().unwrap();
    Arc::make_mut(script).over = true;
    play.write(1, "x in 1 /b 1");
    play.play_to(1600);
    assert!(play.planner.voices[0].script.as_ref().unwrap().over);
    // Its own brings it back.
    play.write(0, "x in 1 /c 1");
    play.play_to(2100);
    assert_eq!(play.sent(OUT).last(), Some(&(2000, "/c 1")));
}

#[test]
fn only_a_text_that_changed_is_read_again() {
    let mut p = project();
    p.clip_mut(TRACK, 0).unwrap().script = "x in 1 /a 1".into();
    let programs = Programs::default().rebuild(&p);
    p.tempo = Tempo::new(90.0).unwrap();
    assert!(programs.same(&programs.rebuild(&p)));
    p.clip_mut(TRACK, 1).unwrap().script = "  \n".into();
    assert!(programs.same(&programs.rebuild(&p)), "no script at all");
    p.clip_mut(TRACK, 1).unwrap().script = "x in qq /b 1".into();
    let more = programs.rebuild(&p);
    assert!(!programs.same(&more) && programs.same_for(&more, FIRST));
    assert!(!programs.same_for(&more, SECOND));
    for slot in 0..2 {
        p.clip_mut(TRACK, slot).unwrap().script.clear();
    }
    assert!(more.rebuild(&p).is_empty());
}

/// The row's control is renamed away and back while it plays: the run goes on, memory and all, and the
/// reads follow. What is missing is told of when it goes.
#[test]
fn a_control_that_goes_while_the_clip_plays_is_told_of_and_the_run_goes_on() {
    let p = crate::scheduler::runs::tests::project(true, vec![]);
    let mut play = written(p, "x in 1 /a {surface.gain}");
    play.play_to(600);
    let run = |play: &Play| play.planner.voices[0].script.as_ref().unwrap().run;
    let first = run(&play);
    assert_eq!(play.scripts.notes().count(), 0);
    let without = project();
    let (with, text) = ((*play.planner.project).clone(), "x in 1 /a {surface.gain}");
    let put = |play: &mut Play, from: &Project| {
        play.edit(|p| {
            p.definitions = from.definitions.clone();
            p.tracks[0].devices = from.tracks[0].devices.clone();
            p.remove_unused_definitions();
        });
        play.write(0, text);
        play.play_to(play.now + 100);
    };
    let has = |play: &Play| {
        let script = play.planner.voices[0].script.as_ref().unwrap();
        script.playable.as_ref().unwrap().troubles(None).is_empty()
    };
    assert!(has(&play));
    let mut bare = without;
    bare.tracks[0].devices.clear();
    put(&mut play, &bare);
    assert!(!has(&play));
    let said: Vec<_> = play.scripts.notes().map(|note| note.text()).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Clip '") && said[0].contains("its script finds "));
    put(&mut play, &with);
    assert!(has(&play));
    assert_eq!(play.scripts.notes().count(), 0);
    assert_eq!(run(&play), first);
}

/// A client hears of an edit when it has come in, and only of the last where one replaced another that
/// waited. One to a clip that isn't playing, or that takes the text away, is told of too; a text that can't
/// be read isn't, since the last that could plays on.
#[test]
fn an_edit_is_told_of_once_it_has_come_in() {
    let mut p = project();
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    let mut play = Play::launched(p, "x in 1 /a 1");
    play.play_to(300);
    play.write(0, "x in 1 /b 1");
    assert_eq!(play.planner.scripts_begun(), []);
    play.write(0, "x in 1 /c 1");
    play.write(1, "x in 1 /d 1");
    assert_eq!(
        play.planner.scripts_begun(),
        [(SECOND, "x in 1 /d 1".into())]
    );
    play.play_to(1900);
    assert_eq!(play.planner.scripts_begun(), []);
    play.play_to(2000);
    assert_eq!(
        play.planner.scripts_begun(),
        [(FIRST, "x in 1 /c 1".into())]
    );
    play.write(0, "x what");
    play.play_to(4100);
    assert_eq!(play.planner.scripts_begun(), []);
    play.write(0, "");
    play.play_to(6000);
    assert_eq!(play.planner.scripts_begun(), [(FIRST, String::new())]);
}

/// A text given to a playing clip that had none, or whose text had a mistake, is told of when its rows begin.
#[test]
fn a_first_text_is_told_of_once_its_rows_begin() {
    for before in ["", "x what"] {
        let mut play = written(project(), before);
        play.play_to(600);
        play.write(0, "x in 1 /b 1");
        assert_eq!(play.planner.scripts_begun(), []);
        play.play_to(900);
        assert_eq!(play.planner.scripts_begun(), [], "{before:?}");
        play.play_to(1000);
        let told = play.planner.scripts_begun();
        assert_eq!(told, [(FIRST, "x in 1 /b 1".into())], "{before:?}");
        play.play_to(1100);
        assert_eq!(play.times(OUT), [1000]);
    }
}

/// The text told of is the clip's own where it holds nothing but space, and the one that plays where a text
/// that can't be read came after it.
#[test]
fn the_text_told_of_is_the_one_that_came_in() {
    let mut play = written(project(), "x in 1 /a 1");
    play.play_to(600);
    play.write(0, "x in 1 /b 1");
    play.write(0, "x what");
    play.play_to(1000);
    let told = play.planner.scripts_begun();
    assert_eq!(told, [(FIRST, "x in 1 /b 1".into())]);
    play.write(0, "  \n");
    play.play_to(1600);
    assert_eq!(play.planner.scripts_begun(), [(FIRST, "  \n".into())]);
}

#[test]
fn a_launch_that_moves_keeps_the_edit_that_waits() {
    let (a, b) = (rows("x in 1 /a 1"), rows("x in 1 /b 1"));
    let mut script = VoiceScript::new(Some(a), BeatTime::ZERO.into(), BeatTime(BEAT));
    script.coming = Some(super::voice::Coming {
        at: BeatTime(4 * BEAT),
        playable: Some(Arc::clone(&b)),
    });
    let moved = script.moved(BeatTime::ZERO.into(), BeatTime(2 * BEAT));
    assert!(Arc::ptr_eq(moved.playable.as_ref().unwrap(), &b));
    assert!(moved.coming.is_none());
}

/// The last to hold a replaced text may be a voice, which lets go of it on the beat. It is kept for the
/// reaper until then.
#[test]
fn a_replaced_text_is_handed_on_once_nothing_holds_it() {
    let mut play = written(project(), "x in 1 /a 1");
    play.play_to(600);
    play.write(0, "x in 1 /b 1");
    play.play_to(900);
    assert!(play.planner.scripts_unheld().is_empty());
    let begun = Instant::now();
    let unheld = loop {
        play.play_to(play.now + 50);
        let unheld = play.planner.scripts_unheld();
        if !unheld.is_empty() {
            break unheld;
        }
        assert!(begun.elapsed() < Duration::from_secs(5), "held for good");
    };
    assert!(play.now > 950);
    assert_eq!(unheld.len(), 1);
    assert_eq!(unheld[0].text, "x in 1 /a 1");
    assert!(play.planner.scripts_replaced.is_empty());
}
