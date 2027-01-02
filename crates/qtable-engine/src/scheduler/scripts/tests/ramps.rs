//! A row's ramp: its sends on the frames of each output, and what ends it.
use super::*;

/// The numbers a ramp sent to `output`, each with when.
fn ramp(play: &Play, output: TrackId) -> Vec<(u64, f64)> {
    let sent = play.sent(output).into_iter();
    sent.filter_map(|(at, text)| Some((at, text.strip_prefix("/r ")?.parse().unwrap())))
        .collect()
}

/// One beat up and one of rest: its start, the fourteen frames between, and its end.
#[test]
fn a_ramp_goes_on_each_frame_and_ends_on_its_last_number() {
    let mut play = Play::launched(project(), "0>1 .  in 2   /r {hit.value}");
    play.play_to(990);
    let sent = ramp(&play, OUT);
    assert_eq!(sent.len(), 16, "{sent:?}");
    assert_eq!((sent[0], sent[15]), ((0, 0.0), (MS, 1.0)));
    for (frame, (at, value)) in sent.iter().enumerate().skip(1).take(14) {
        let due = frame as f64 * 1000.0 / 30.0;
        assert!((*at as f64 - due).abs() <= 1.0, "{sent:?}");
        assert!((value - due / 500.0).abs() < 0.003, "{sent:?}");
    }
}

#[test]
fn a_ramp_ends_before_the_next_mark_begins() {
    let mut play = Play::launched(project(), "0>1 5>6  in 2   /r {hit.value}");
    play.play_to(990);
    let at: Vec<_> = ramp(&play, OUT)
        .into_iter()
        .filter(|(at, _)| *at == MS)
        .collect();
    assert_eq!(at, [(MS, 1.0), (MS, 5.0)]);
}

/// Each output hears the whole ramp its own delay later, on the frames all outputs share.
#[test]
fn each_output_hears_the_ramp_by_its_own_delay() {
    let mut play = Play::launched(spread(project()), ". 0>1  in 2   /r {hit.value}");
    play.play_to(1100);
    for (output, from) in [(OUT, 500), (LATE, 530), (EARLY, 300)] {
        let sent = ramp(&play, output);
        let (first, last) = (sent[0], sent[sent.len() - 1]);
        assert_eq!((first, last), ((from, 0.0), (from + MS, 1.0)), "{output:?}");
        for (at, value) in &sent[1..sent.len() - 1] {
            let frame = *at as f64 * 30.0 / 1000.0;
            assert!((frame - frame.round()).abs() <= 0.03, "{output:?} {sent:?}");
            let through = (*at - from) as f64 / 500.0;
            assert!((value - through).abs() < 0.005, "{output:?} {sent:?}");
        }
    }
}

/// Four beats at 120, turned to 240 half way: it goes on from where it was, and ends with its beats.
#[test]
fn a_tempo_change_bends_a_ramp_and_never_jumps_it() {
    for output in [OUT, LATE] {
        let mut play = Play::launched(spread(project()), "0>1  in 4   /r {hit.value}\nx in 1 /x 1");
        play.play_to(1000);
        play.tempo(240.0);
        let end = if output == LATE { 1530 } else { 1500 };
        play.play_to(end + 1);
        let sent = ramp(&play, output);
        let last = sent
            .iter()
            .position(|(at, value)| (*at, *value) == (end, 1.0));
        let last = last.unwrap_or_else(|| panic!("{output:?} {sent:?}"));
        let steps = sent[..=last].windows(2).map(|pair| pair[1].1 - pair[0].1);
        assert!(
            steps.clone().all(|step| (-1e-6..0.036).contains(&step)),
            "{output:?} {sent:?}"
        );
        // Nor does it stall: three frames together always take it on.
        let mut rises = sent[..=last].windows(4).map(|four| four[3].1 - four[0].1);
        assert!(rises.all(|rise| rise > 0.03), "{output:?} {sent:?}");
    }
}

/// Stopping the track, an edit and another launch each end it there, without its last number.
#[test]
fn what_stops_a_ramp_sends_nothing_more_of_it() {
    let text = "0>1  in 4   /r {hit.value}";
    let begun = || {
        let mut play = Play::launched(project(), text);
        play.play_to(600);
        play
    };
    let ended = |mut play: Play, by: u64| {
        play.play_to(1990);
        let sent = ramp(&play, OUT);
        let (at, value) = sent[sent.len() - 1];
        assert!((by - 100..by).contains(&at), "{sent:?}");
        assert!((value - at as f64 / 2000.0).abs() < 0.005, "{sent:?}");
        play
    };
    let mut play = begun();
    play.stop(2);
    ended(play, 1000);
    let mut play = begun();
    play.launch(1, 2);
    ended(play, 1000);
    let mut play = begun();
    play.write(0, "x in 1/2   /x 1");
    let play = ended(play, 680);
    assert!(play.sent(OUT).iter().any(|(_, text)| *text == "/x 1"));
    let voice = play.planner.voices[0].script.as_ref().unwrap();
    assert!(voice.ramps.is_empty());
}

/// A clip that plays once: a ramp that ends with it sends its last number, and its voice then goes.
#[test]
fn a_ramp_that_ends_with_its_clip_sends_its_last_number() {
    for (text, last) in [
        ("0>1  in 4   /r {hit.value}", 1.0),
        ("0>1  in 8   /r {hit.value}", 0.5),
    ] {
        let mut p = spread(project());
        p.clip_mut(TRACK, 0).unwrap().looping = false;
        let mut play = Play::launched(p, text);
        play.play_to(2300);
        for (output, end) in [(OUT, 2000), (LATE, 2030)] {
            let sent = ramp(&play, output);
            let (at, value) = sent[sent.len() - 1];
            assert!(
                at <= end && at + 34 > end && value <= last,
                "{output:?} {sent:?}"
            );
            assert_eq!(value == 1.0, last == 1.0, "{output:?} {sent:?}");
        }
        assert!(play.planner.voices.is_empty());
    }
}

/// A track turned off and on again goes on with the ramp from there, and sends no frame it missed.
#[test]
fn a_ramp_goes_on_when_its_track_is_turned_on_again() {
    let mut play = Play::launched(project(), "0>1  in 4   /r {hit.value}");
    play.play_to(500);
    play.edit(|p| p.tracks[0].mixer.active = false);
    play.play_to(1000);
    play.edit(|p| p.tracks[0].mixer.active = true);
    play.play_to(1990);
    let times: Vec<_> = ramp(&play, OUT).into_iter().map(|(at, _)| at).collect();
    assert!(
        !times.iter().any(|at| (501..1000).contains(at)),
        "{times:?}"
    );
    assert!(
        times
            .iter()
            .filter(|at| (1000..=1034).contains(*at))
            .count()
            <= 2,
        "{times:?}"
    );
    assert!(
        times.iter().filter(|at| **at > 1000).count() >= 28,
        "{times:?}"
    );
}

/// Sixteen lines on thirty frames come to 480 a second. Three such ramps would pass the set's limit, so one
/// is dropped whole, and the two that play are never cut.
#[test]
fn a_ramp_that_would_pass_the_set_s_limit_is_dropped_whole() {
    let text = "0>1  in 4\n".to_owned() + &"  /r {hit.value}\n".repeat(16);
    let mut play = runs::many(3, &text);
    play.play_to(1900);
    assert_eq!(ramp(&play, OUT).len(), 2 * 16 * 57);
    let notes: Vec<_> = play.scripts.notes().map(|note| note.trouble).collect();
    let dropped = ScriptTrouble::TooMany {
        dropped: 1,
        by_set: true,
    };
    assert_eq!(notes, [dropped]);
}

/// What falls on the very beat a ramp ends leaves it its last number, on every output: a stop, another
/// launch, a follow action's stop and an edit. What falls a beat sooner doesn't.
#[test]
fn a_ramp_that_ends_as_something_stops_it_sends_its_last_number() {
    let text = "1>0  in 4   /r {hit.value}";
    let bar = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    type Stop = (&'static str, fn(&mut Play, u64));
    let stops: [Stop; 4] = [
        ("stop", |play, beat| play.stop(beat)),
        ("launch", |play, beat| play.launch(1, beat)),
        ("follow", |play, beat| {
            play.edit(|p| {
                p.follow_actions_enabled = true;
                let follow = &mut p.clip_mut(TRACK, 0).unwrap().follow_actions;
                follow.actions.enabled = true;
                follow.actions.action_a = FollowAction::Stop;
                follow.linked = false;
                follow.time = BeatTime(beat * BEAT);
            });
        }),
        ("edit", |play, beat| {
            play.edit(|p| {
                let beat = GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
                p.global_quantisation = beat;
            });
            play.play_to((beat - 1) * MS + 100);
            play.write(0, "x in 1/2   /x 1");
        }),
    ];
    for (name, stop) in stops {
        for alone in [true, false] {
            for beat in [3, 4] {
                let mut p = if alone { project() } else { spread(project()) };
                p.global_quantisation = bar;
                let mut play = Play::new(p, &[(FIRST, text)]);
                // A follow action is armed at the launch.
                if name == "follow" {
                    stop(&mut play, beat);
                }
                play.launch(0, 0);
                play.play_to(600);
                if name != "follow" {
                    stop(&mut play, beat);
                }
                play.play_to(2100);
                let outputs = if alone {
                    &[OUT][..]
                } else {
                    &[OUT, LATE, EARLY]
                };
                for &output in outputs {
                    let sent = ramp(&play, output);
                    let end = match output {
                        LATE => 2030,
                        EARLY => 1800,
                        _ => 2000,
                    };
                    let first = sent.iter().take_while(|(at, _)| *at <= end);
                    let last = *first.last().unwrap();
                    let whole = last == (end, 0.0);
                    assert_eq!(whole, beat == 4, "{name} {output:?} {beat} {sent:?}");
                    assert!(whole || last.0 <= end - MS, "{name} {output:?} {sent:?}");
                }
            }
        }
    }
}

/// The scheduler was held up for 600 ms: the frames that are too late to send aren't planned at all.
#[test]
fn a_ramp_passes_over_the_frames_a_stall_made_too_late() {
    let mut play = Play::launched(project(), "0>1  in 4   /r {hit.value}");
    play.play_to(300);
    play.now = 900;
    play.send();
    let missed = ramp(&play, OUT).into_iter().filter(|(at, _)| *at > 300);
    let missed: Vec<_> = missed.map(|(at, _)| at).collect();
    assert!(missed.iter().all(|at| *at >= 850), "{missed:?}");
    assert!((1..=2).contains(&missed.len()), "{missed:?}");
    play.play_to(2010);
    assert!(ramp(&play, OUT).contains(&(2000, 1.0)));
}

/// A ramp draws once, as it starts, and another ramp beside it draws its own.
#[test]
fn a_ramps_draws_stay_put_to_its_end() {
    let text = "0>1 0>1  in 2   /r {hit.value} {pick(0..999)}";
    let mut play = Play::launched(project(), &format!("{text}\n{text}"));
    play.play_to(990);
    let mut drawn: Vec<(u64, Vec<&str>)> = Vec::new();
    for (at, text) in play.sent(OUT) {
        let (_, draw) = text.rsplit_once(' ').unwrap();
        // The last number of the first two falls on the beat the next two begin.
        let ramp = u64::from(at > MS || (at == MS && text.starts_with("/r 0 ")));
        match drawn.iter_mut().find(|(of, _)| *of == ramp) {
            Some((_, draws)) => draws.push(draw),
            None => drawn.push((ramp, vec![draw])),
        }
    }
    assert_eq!(drawn.len(), 2);
    for (_, draws) in &mut drawn {
        assert!(draws.len() > 28, "{draws:?}");
        draws.sort_unstable();
        draws.dedup();
        assert_eq!(draws.len(), 2, "one for each row: {draws:?}");
    }
    assert_ne!(drawn[0].1, drawn[1].1);
}
