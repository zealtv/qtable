//! The thread: a run begun, asked and ended, and what becomes of one that fails, hangs or waits.
use super::*;

#[test]
fn a_run_is_begun_at_the_launch_asked_as_it_plays_and_ended_with_its_voice() {
    let mut play = Play::launched(project(), "x in 1 /a 1");
    assert_eq!(play.scripts.running(), 0);
    play.ask();
    assert_eq!(play.scripts.running(), 1);
    play.play_to(3 * MS);
    assert_eq!(play.times(OUT), [0, 500, 1000]);
    assert!(play.planner.stop_now(TRACK));
    play.ask();
    assert_eq!(play.scripts.running(), 0);
    play.play_to(5 * MS);
    assert_eq!(play.times(OUT).len(), 3);
}

#[test]
fn a_script_that_panics_ends_its_own_run_and_nothing_else() {
    let mut p = project();
    let mut other = crate::scheduler::tests::copy_track(&p.tracks[0], TrackId(2));
    for (slot, id) in other.slots.iter_mut().zip(11..) {
        slot.clip.as_mut().unwrap().id = ClipId(id);
    }
    p.tracks.push(other);
    let fails = Made::playable(|turn| {
        let from = turn.stretch().from;
        assert!(from.0 < BEAT, "a script that fails");
        if from.0 == 0 {
            turn.emit(emit(from));
        }
    });
    let programs = [(FIRST, fails), (ClipId(11), rows("x in 1 /b 1"))];
    let mut play = Play::with(p, programs.into_iter());
    play.launch(0, 0);
    play.planner
        .launch_at(TrackId(2), 0, BeatTime::ZERO)
        .unwrap();
    play.play_to(4 * MS);
    let all: Vec<_> = play.sent(OUT).iter().map(|(_, text)| *text).collect();
    assert_eq!(all.iter().filter(|text| **text == "/made 1").count(), 1);
    assert_eq!(all.iter().filter(|text| **text == "/b 1").count(), 4);
    let notes: Vec<_> = play.scripts.notes().collect();
    assert_eq!(notes.len(), 1, "said once: {notes:?}");
    assert_eq!(notes[0].trouble, ScriptTrouble::Failed);
    assert_eq!(
        notes[0].text(),
        "Clip 'clip': its script failed and stopped; launch the clip again to restart it"
    );
    // The clip's own hits go on, and the next launch starts it again.
    assert_eq!(play.went.iter().filter(|w| w.2 == "/hit").count(), 8);
    play.launch(0, 4);
    play.play_to(4 * MS + 100);
    let made = play.sent(OUT).iter().filter(|w| w.1 == "/made 1").count();
    assert_eq!(made, 2);
}

#[test]
fn a_run_with_no_answer_for_a_second_is_ended_and_said_once() {
    let (go, wait) = mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let hangs = Made::playable(move |turn| {
        let _ = wait.lock().unwrap().recv();
        let from = turn.stretch().from;
        turn.emit(emit(from));
    });
    let mut play = Play::with(project(), [(FIRST, hangs)].into_iter());
    play.launch(0, 0);
    for ms in [0, 500, 1000, 1001, 1500, 3000] {
        play.now = ms;
        let now = play.instant();
        play.scripts
            .ask(&mut play.planner, &play.clock, &play.values, now);
        let said = play.scripts.notes().map(|note| note.trouble);
        let wanted = (ms == 1001).then_some(ScriptTrouble::NoAnswer);
        assert!(said.eq(wanted), "at {ms}");
    }
    // What it says after that is refused.
    drop(go);
    while play.scripts.out > 0 {
        let now = play.instant();
        play.scripts
            .receive(&mut play.planner, &play.clock, now, None);
        thread::yield_now();
    }
    play.send();
    assert_eq!(play.times(OUT), []);
}

/// `count` tracks, each with its first clip launched and playing `text`.
pub(super) fn many(count: u64, text: &str) -> Play {
    let mut p = project();
    for n in 2..=count {
        let mut track = crate::scheduler::tests::copy_track(&p.tracks[0], TrackId(1000 + n));
        for (slot, id) in track.slots.iter_mut().zip(10 * n..) {
            slot.clip.as_mut().unwrap().id = ClipId(id);
        }
        p.tracks.push(track);
    }
    let first = |track: &Track| (track.id, track.slots[0].clip.as_ref().unwrap().id);
    let firsts: Vec<_> = p.tracks.iter().map(first).collect();
    let clips = firsts.iter().map(|(_, clip)| (*clip, rows(text)));
    let mut play = Play::with(p, clips);
    for (track, _) in firsts {
        play.planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
    }
    play
}

/// Every answer has a place in the queue, so a scene of more clips than that loses no clip's rows.
#[test]
fn no_more_is_asked_at_once_than_the_answers_queue_holds() {
    let count = 3 * QUEUE as u64;
    let mut play = many(count, "x in 1 /a 1");
    let clips = play.planner.voices.len();
    let played = |play: &Play| {
        let voices = play.planner.voices.iter().filter_map(|v| v.script.as_ref());
        voices.filter(|script| script.answered().0 > 0).count()
    };
    let begun = Instant::now();
    while played(&play) < clips {
        // The thread is given the time to fill the queue before any answer is taken.
        play.scripts
            .ask(&mut play.planner, &play.clock, &play.values, play.start);
        assert!(play.scripts.out <= QUEUE, "{}", play.scripts.out);
        thread::sleep(Duration::from_millis(1));
        play.scripts
            .receive(&mut play.planner, &play.clock, play.start, None);
        assert!(begun.elapsed() < Duration::from_secs(20), "one was lost");
    }
    assert_eq!(play.scripts.notes().count(), 0);
}

/// The scheduler stands still for more than a second with the answers of ten runs waiting, of which a
/// pass takes four.
#[test]
fn a_scheduler_that_stalled_ends_no_run_whose_answer_waits() {
    let mut play = many(10, "x in 1 /a 1");
    play.scripts
        .ask(&mut play.planner, &play.clock, &play.values, play.start);
    thread::sleep(Duration::from_millis(100));
    // By small steps, so that only the answers still in the queue keep their runs.
    for ms in [900, 1100, 1101] {
        play.now = ms;
        let now = play.instant();
        if ms > 1000 {
            play.scripts
                .receive(&mut play.planner, &play.clock, now, None);
        }
        play.scripts
            .ask(&mut play.planner, &play.clock, &play.values, now);
        assert_eq!(play.scripts.notes().count(), 0, "at {ms}");
    }
    assert_eq!(play.scripts.running(), 10);
}

/// The machine stands still, the scripts' thread with it: the first look finds no answer.
#[test]
fn a_machine_that_stalled_gives_a_script_its_second_again() {
    let (go, wait) = mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let slow = Made::playable(move |_| {
        let _ = wait.lock().unwrap().recv();
    });
    let mut play = Play::with(project(), [(FIRST, slow)].into_iter());
    play.launch(0, 0);
    for (ms, ended) in [(0, 0), (5000, 0), (5900, 0), (6100, 1)] {
        play.now = ms;
        let now = play.instant();
        play.scripts
            .receive(&mut play.planner, &play.clock, now, None);
        play.scripts
            .ask(&mut play.planner, &play.clock, &play.values, now);
        assert_eq!(play.scripts.notes().count(), ended, "at {ms}");
    }
    drop(go);
}

// ---- limits ----

/// 2,000 a second from one clip: half goes, the upper line whole, and it is said once, a second later.
#[test]
fn a_clip_that_asks_for_too_much_keeps_its_upper_lines_and_is_told_once() {
    let text = "x in 1/16  /a 1\nx*30 in 1  /b 1\nx*960 in 1  /c 1";
    let mut play = Play::launched(project(), text);
    let mut said = Vec::new();
    while play.now < 4000 {
        play.play_to(play.now + 100);
        let now = play.now;
        said.extend(play.scripts.notes().map(|note| (now, note.text())));
    }
    let count = |text: &str| play.sent(OUT).iter().filter(|w| w.1 == text).count();
    assert_eq!((count("/a 1"), count("/b 1")), (128, 240));
    let all = play.sent(OUT).len();
    assert!((3900..=4300).contains(&all), "{all}");
    let [(at, text)] = &said[..] else {
        panic!("{said:?}");
    };
    assert!((1000..1700).contains(at), "{said:?}");
    let asks = "Clip 'clip': its script asks for more than 1,000 messages a second; ";
    assert!(text.starts_with(asks) && text.ends_with(" were dropped, the lower lines first"));
}

/// Three clips each ask for 960 a second and a fourth for 16: between them they send the set's 1,000, and
/// the small one is whole.
#[test]
fn the_set_s_scripts_share_its_limit() {
    let mut play = many(4, "x*480 in 1 /a 1");
    let small = play.planner.voices[3].clip;
    let programs: Vec<_> = (play.planner.voices.iter())
        .map(|voice| {
            let text = if voice.clip == small {
                "x in 1/8 /small 1"
            } else {
                "x*480 in 1 /a 1"
            };
            (voice.clip, rows(text))
        })
        .collect();
    let tracks: Vec<_> = play
        .planner
        .voices
        .iter()
        .map(|voice| voice.track)
        .collect();
    play.planner.programs = programs.into_iter().collect();
    play.planner.voices.clear();
    for track in tracks {
        play.planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
    }
    play.play_to(3000);
    let small = play.sent(OUT).iter().filter(|w| w.1 == "/small 1").count();
    assert_eq!(small, 48);
    let all = play.sent(OUT).len();
    assert!((2900..=3330).contains(&all), "{all}");
    let said: Vec<_> = play.scripts.notes().collect();
    assert_eq!(said.len(), 3, "{said:?}");
    let by_set =
        |note: &ScriptNote| matches!(note.trouble, ScriptTrouble::TooMany { by_set: true, .. });
    assert!(said.iter().all(by_set), "{said:?}");
    assert!(
        said[0]
            .text()
            .contains("the set's scripts between them ask for more than 1,000")
    );
}

/// A row whose setters never run, since its chance is nothing, has no answer kept for them.
#[test]
fn the_answers_of_a_row_that_never_sets_are_let_go_of() {
    let p = crate::scheduler::runs::tests::project(true, vec![]);
    let text = "x in 1/16   /hat 1\nx in 1/4  chance {surface.gain * 0}   surface.gain = 1";
    let mut play = Play::new(p, &[]);
    let p = &play.planner.project;
    let program = crate::script::read(text).unwrap();
    let playable = Playable::new(text, program, &p.definitions, &p.tracks[0]);
    assert!(playable.writes);
    play.planner.programs = [(FIRST, Arc::new(playable))].into_iter().collect();
    play.launch(0, 0);
    for until in 1..=8 {
        play.play_to(until * 1000);
        let script = play.planner.voices[0].script.as_ref().unwrap();
        assert!(script.held() <= 8, "{} after {until} s", script.held());
    }
    assert!(play.times(OUT).len() > 200);
}

/// Nothing is asked once the clock has stopped, so what was never answered holds no ended voice back.
#[test]
fn an_ended_voice_waits_for_no_answer_once_the_clock_has_stopped() {
    let mut p = project();
    p.clip_mut(TRACK, 0).unwrap().looping = false;
    let mut play = Play::launched(p, "x in 1 /a 1");
    play.ask();
    play.planner.voices[0].silent = true;
    assert!(!play.planner.script_finished(&play.planner.voices[0]));
    play.now = 300;
    let now = play.instant();
    for voice in &mut play.planner.voices {
        let script = Arc::make_mut(voice.script.as_mut().unwrap());
        script.advance(OUT, 1);
    }
    assert!(!play.planner.script_finished(&play.planner.voices[0]));
    play.planner.leave_tempo(&play.clock, now, true);
    assert!(play.planner.script_finished(&play.planner.voices[0]));
}

/// The plan in hand is kept until it runs out, as the worker keeps it: an answer that brings a message
/// inside it has it made again, and one that brings a message past it doesn't.
#[test]
fn an_answer_inside_the_plan_in_hand_has_it_made_again() {
    let mut play = Play::launched(project(), "x in 1 /a 1");
    let now = play.instant();
    for (reach, again) in [(0, true), (400, true), (700, false)] {
        let mut play = Play::launched(project(), ". x in 2 /a 1");
        play.now = 470;
        let mut asked = false;
        while !asked {
            let now = play.instant();
            (play.scripts).ask(&mut play.planner, &play.clock, &play.values, now);
            let reach = play.start + Duration::from_millis(1100 - reach);
            let waits = Instant::now();
            while play.scripts.out > 0 {
                let now = play.instant();
                play.scripts
                    .receive(&mut play.planner, &play.clock, now, Some(reach));
                assert!(waits.elapsed() < Duration::from_secs(5), "no answer");
                thread::yield_now();
            }
            asked = play.planner.voices[0].script.as_ref().unwrap().held() > 0;
            play.now += 1;
        }
        assert_eq!(play.scripts.wants_plan(), again, "{reach}");
    }
    // Played so to the end, nothing goes late or twice.
    let (mut pending, mut horizon) = (std::collections::VecDeque::new(), now);
    let mut went = Vec::new();
    while play.now < 2400 {
        let now = play.instant();
        (play.scripts).ask(&mut play.planner, &play.clock, &play.values, now);
        let waits = Instant::now();
        while play.scripts.out > 0 {
            let reach = (!pending.is_empty()).then_some(horizon);
            (play.scripts).receive(&mut play.planner, &play.clock, now, reach);
            assert!(waits.elapsed() < Duration::from_secs(5), "no answer");
        }
        loop {
            if pending.is_empty() || play.scripts.wants_plan() {
                let (plan, end) = play.planner.plan_until(&play.clock, now);
                (pending, horizon) = (plan.into(), end);
                play.scripts.planned();
            }
            let Some(event) = pending.pop_front_if(|event: &mut DueEvent| event.at <= now) else {
                break;
            };
            if matches!(event.action, PlannedAction::Script { .. }) {
                went.push(play.now);
            }
            play.planner.consume(&event);
        }
        play.now += 1;
    }
    assert_eq!(went, [0, 500, 1000, 1500, 2000]);
}
