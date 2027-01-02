//! Stops, launches and a clip's end.
use super::*;

#[test]
fn a_stop_ends_the_rows_at_its_beat_and_a_late_output_finishes() {
    let mut play = Play::launched(spread(project()), "x in 1/8 /a 1");
    play.play_to(700);
    play.stop(2);
    play.play_to(2000);
    for (output, last) in [(OUT, 937), (LATE, 967), (EARLY, 737)] {
        let last_sent = *play.times(output).last().unwrap();
        assert!(last_sent.abs_diff(last) <= 1, "{last_sent}, not {last}");
        assert_eq!(play.times(output).len(), 16);
    }
    assert!(play.planner.voices.is_empty());
    play.ask();
    assert_eq!(play.scripts.running(), 0);
}

#[test]
fn what_a_late_output_owes_when_the_transport_stops_goes_at_its_time_though_it_plays_again() {
    let mut p = spread(project());
    p.outputs[1].delay_ms = 300.0;
    let mut play = Play::launched(p, "x in 1/4 /a 1");
    play.play_to(1000);
    play.tempo(60.0);
    play.play_to(1100);
    let now = play.instant();
    play.planner.stop_transport(&play.clock, now);
    play.clock.stop(now);
    play.play_to(1150);
    let now = play.instant();
    play.clock.rewind();
    play.clock.play(now);
    play.play_to(2000);
    let on = play.times(OUT);
    assert_eq!(on, [0, 125, 250, 375, 500, 625, 750, 875, 1000]);
    let late: Vec<_> = on.iter().map(|at| at + 300).collect();
    assert_eq!(play.times(LATE), late);
    assert!(play.planner.voices.is_empty());
}

#[test]
fn a_second_launch_cuts_the_first_and_begins_afresh() {
    let text = "x . . in 3 /a {hit.length}";
    let mut play = Play::new(project(), &[(FIRST, text), (SECOND, "x in 3/2 /b 1")]);
    play.launch(0, 0);
    play.play_to(450);
    play.launch(0, 1);
    play.play_to(900);
    play.launch(1, 2);
    play.ask();
    assert_eq!(play.scripts.running(), 2);
    play.play_to(3000);
    assert_eq!(play.scripts.running(), 1);
    let sent = play.sent(OUT);
    let at = |ms, text| (ms, text);
    assert_eq!(
        sent,
        [
            at(0, "/a 1"),
            at(500, "/a 1"),
            at(1000, "/b 1"),
            at(1750, "/b 1"),
            at(2500, "/b 1"),
        ]
    );
}

fn legato(p: &mut Project) {
    p.tracks[0].slots[1].clip.as_mut().unwrap().legato = true;
}

#[test]
fn a_legato_clip_brings_its_rows_in_part_way() {
    let mut p = project();
    legato(&mut p);
    let text = "1 2 3 4 in 4 key c major /b {hit.note}";
    let mut play = Play::new(p, &[(SECOND, text)]);
    play.launch(0, 0);
    play.play_to(900);
    play.launch(1, 2);
    play.play_to(4 * MS + 400);
    // The third and fourth notes first, in step with the clip's own third and fourth hits.
    let sent = play.sent(OUT);
    let want = [(1000, "/b 64"), (1500, "/b 65"), (2000, "/b 60")];
    assert_eq!(sent, want);
}

/// The clip before it changed speed while a Legato clip waited: the rows that were asked for the place
/// it had are asked for again.
#[test]
fn a_waiting_legato_clip_that_moves_is_asked_again() {
    let mut p = project();
    legato(&mut p);
    let mut play = Play::new(p, &[(SECOND, "1 2 3 4 in 4 key c major /b {hit.note}")]);
    play.launch(0, 0);
    play.play_to(980);
    play.launch(1, 2);
    play.ask();
    let run = |play: &Play| {
        play.planner
            .voices
            .last()
            .unwrap()
            .script
            .as_ref()
            .unwrap()
            .run
    };
    let before = run(&play);
    assert!(before.is_some());
    // At half speed the clip has played a beat less by then than it would have: nearly four beats' time.
    play.speed(SpeedChange::Half);
    play.play_to(1900);
    assert_ne!(run(&play), before);
    let voice = play.planner.voices.last().unwrap();
    assert_eq!(voice.script.as_ref().unwrap().origin, voice.origin);
    assert!(voice.origin != BeatTime::ZERO, "it moved");
    assert_eq!(play.scripts.running(), 1);
}

#[test]
fn rows_keep_their_speed_when_the_clip_changes_its_own() {
    let mut play = Play::launched(project(), "x in 1/2 /a 1");
    play.play_to(700);
    play.speed(SpeedChange::Double);
    play.play_to(1600);
    assert_eq!(play.times(OUT), [0, 250, 500, 750, 1000, 1250, 1500]);
}

#[test]
fn with_loop_off_the_rows_end_with_the_clip_and_a_late_output_finishes() {
    let mut p = spread(project());
    p.outputs[1].delay_ms = 300.0;
    p.tracks[0].slots[0].clip.as_mut().unwrap().looping = false;
    let mut play = Play::launched(p, "x in 1/2 /a 1");
    play.play_to(2010);
    assert_eq!(play.planner.voices.len(), 1, "kept for its last message");
    play.play_to(4000);
    assert!(play.planner.voices.is_empty());
    for output in [OUT, LATE, EARLY] {
        assert_eq!(play.times(output).len(), 8, "{output:?}");
    }
}

#[test]
fn a_track_turned_off_sends_nothing_and_comes_back_without_a_burst() {
    let mut play = Play::launched(spread(project()), "x in 1/8 /a 1");
    play.play_to(1010);
    play.edit(|p| p.tracks[0].mixer.active = false);
    play.play_to(2010);
    for output in [OUT, LATE, EARLY] {
        assert!(play.times(output).iter().all(|at| *at <= 1010));
    }
    play.edit(|p| p.tracks[0].mixer.active = true);
    play.play_to(3000);
    let times = play.times(OUT);
    let back: Vec<_> = times.iter().filter(|at| **at > 1010).collect();
    assert!(back.iter().all(|at| **at >= 2010), "{back:?}");
    assert!(back[0].abs_diff(2062) <= 1, "{back:?}");
    // 62.5 ms apart from there on.
    assert_eq!(back.len(), 15);
}

/// The early output is 200 ms past what the next one has still to send.
#[test]
fn a_track_moved_off_an_early_output_goes_on_at_once() {
    let mut p = spread(project());
    p.tracks[0].route = Route::single(EARLY);
    let mut play = Play::launched(p, "x in 1/8 /a 1");
    play.play_to(1010);
    play.edit(|p| p.tracks[0].route = Route::single(OUT));
    play.play_to(2000);
    let times = play.times(OUT);
    assert!(times[0].abs_diff(1062) <= 1, "{times:?}");
    assert_eq!(times.len(), 15);
}

#[test]
fn an_answer_that_comes_late_goes_late_and_the_next_covers_the_gap() {
    let mut play = Play::launched(project(), "x in 1/8 /a 1");
    play.play_to(500);
    // Nothing is asked for 100 ms: what was in hand runs out.
    while play.now < 600 {
        play.send();
        play.now += 1;
    }
    play.play_to(1000);
    let times = play.times(OUT);
    let on: Vec<_> = (0..16).map(|n| 62.5 * f64::from(n)).collect();
    assert_eq!(times.len(), on.len());
    for (at, on) in times.iter().zip(on) {
        assert!((*at as f64 - on).abs() <= 1.0, "{at}, not {on}");
    }
}

/// The plan made ahead of a hit holds every message before it, in the order of their instants.
#[test]
fn a_script_s_message_ranks_after_a_hit_of_any_voice_at_its_instant() {
    let mut p = project();
    p.tracks.push(crate::scheduler::tests::copy_track(
        &p.tracks[0],
        TrackId(2),
    ));
    for (slot, id) in p.tracks[1].slots.iter_mut().zip(11..) {
        slot.clip.as_mut().unwrap().id = ClipId(id);
    }
    let mut play = Play::launched(p, "x in 1 /a 1");
    play.planner
        .launch_at(TrackId(2), 0, BeatTime::ZERO)
        .unwrap();
    play.ask();
    let plan = play.planner.plan(&play.clock, play.start);
    let kinds: Vec<_> = plan
        .iter()
        .map(|event| matches!(event.action, PlannedAction::Script { .. }))
        .collect();
    assert_eq!(kinds, [false, false, true]);
}
