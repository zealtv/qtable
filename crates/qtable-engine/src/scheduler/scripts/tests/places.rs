//! Where a client is told that a clip's rows stand, as it plays, is edited, stops and is heard late.
use super::*;
use crate::scheduler::PublishedState;
use crate::source::KeyId;

/// The set with `text` in its first clip, launched there, the set's launch quantisation a beat.
fn written(text: &str) -> Play {
    let mut p = project();
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
    p.clip_mut(TRACK, 0).unwrap().script = text.into();
    let programs = Programs::default().rebuild(&p);
    let mut play = Play::with(p, std::iter::empty());
    play.planner.programs = programs;
    play
}

impl Play {
    fn published(&self) -> PublishedState {
        let mut state = PublishedState::at_rest(&self.planner.project);
        state.publish(&self.planner, &self.clock, self.instant());
        state
    }
}

/// The text and the tick that `state` gives at `ms`, heard `delay` ms late.
fn at(play: &Play, state: &PublishedState, ms: u64, delay: f64) -> Option<(KeyId, u64)> {
    let now = play.start + Duration::from_millis(ms);
    let place = state.script_place(FIRST, |_| delay, now)?;
    assert_eq!(place.bar, BeatTime(4 * BEAT));
    Some((place.text, place.at.0))
}

#[test]
fn a_clip_s_rows_stand_where_the_first_output_hears_them_from_launch_to_stop() {
    let text = "x... /a 1";
    let mut play = written(text);
    play.play_to(100);
    play.launch(0, 1);
    let state = play.published();
    let near = |ms, delay, want: Option<u64>| {
        let found = at(&play, &state, ms, delay);
        let ok = match (found, want) {
            (Some((id, tick)), Some(want)) => id == KeyId::of(text) && tick.abs_diff(want) <= 1,
            (None, None) => true,
            _ => false,
        };
        assert!(ok, "{ms} ms, {delay}: {found:?}, not {want:?}");
    };
    near(499, 0.0, None);
    near(501, 0.0, Some(2));
    near(1500, 0.0, Some(2 * BEAT));
    near(1500, 250.0, Some(3 * BEAT / 2));
    near(700, 250.0, None);
    near(400, -250.0, Some(3 * BEAT / 10));
    play.stop(3);
    let state = play.published();
    assert!(at(&play, &state, 1499, 0.0).is_some());
    assert_eq!(at(&play, &state, 1501, 0.0), None);
    // One that hears it late hears it a while longer.
    assert!(at(&play, &state, 1600, 250.0).is_some());
    play.clock.stop(play.instant());
    assert_eq!(at(&play, &play.published(), 1200, 0.0), None);
}

/// The client is told of the new text on its beat, whether or not anything is published as it comes in; and
/// an answer that reaches past the beat brings it in early here, but not there.
#[test]
fn an_edit_s_text_is_told_from_the_beat_it_sounds_on() {
    let (old, new) = ("x in 1/8 /a 1", "x in 1/8 /b 1");
    for edited in [620, 980] {
        let mut play = written(old);
        play.launch(0, 0);
        play.play_to(edited);
        play.write(0, new);
        let before = play.published();
        play.play_to(edited + 10);
        for state in [&before, &play.published()] {
            let text = |ms| at(&play, state, ms, 0.0).map(|(id, _)| id);
            assert_eq!(text(990), Some(KeyId::of(old)), "{edited}");
            assert_eq!(text(1002), Some(KeyId::of(new)), "{edited}");
        }
        play.play_to(1200);
        let (id, tick) = at(&play, &play.published(), 1200, 0.0).unwrap();
        assert_eq!((id, tick / BEAT), (KeyId::of(new), 2));
    }
}

#[test]
fn a_text_given_to_a_clip_that_plays_without_one_is_silent_until_its_beat() {
    let mut play = written("");
    play.launch(0, 0);
    play.play_to(620);
    assert_eq!(at(&play, &play.published(), 620, 0.0), None);
    play.write(0, "x /a 1");
    let state = play.published();
    assert_eq!(at(&play, &state, 980, 0.0), None);
    assert!(at(&play, &state, 1002, 0.0).is_some());
    // Taken away again, it goes silent on a beat too.
    play.play_to(1200);
    play.write(0, "");
    let state = play.published();
    assert!(at(&play, &state, 1480, 0.0).is_some());
    assert_eq!(at(&play, &state, 1502, 0.0), None);
}
