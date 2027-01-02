//! What an output that sends early hears of a script that sets controls, and of the clip's hits beside it, on
//! the simulated worker: the same as the output on time, though it sends before the beat has run.
use super::cluster_sim::*;
use super::script_sets_tests::{Play, lane, set_of};
use super::*;
use crate::model::*;

const TRACK: TrackId = TrackId(1);

/// A plays on time and B 60 ms early.
fn early(script: &str, other: &str) -> Project {
    let mut p = set_of(script, other);
    p.outputs[1].delay_ms = -60.0;
    p
}

/// The clip's message on the beat, as `text` has it.
fn with_message(mut p: Project, text: &str) -> Project {
    let clip = p.clip_mut(TRACK, 0).unwrap();
    let line = clip.lanes.iter_mut().find(|lane| lane.message().is_some());
    let line = line.unwrap();
    let key = line.message().unwrap().key.clone();
    *line = Lane::Message(MessageLane::parse(key, text).unwrap());
    p
}

/// What both heard at `address`, which has to be the same as far as the one on time has come.
fn both(play: &Play, address: &str, what: &str) -> Vec<f32> {
    let (on_time, early) = (play.sent(A, address), play.sent(B, address));
    assert!(on_time.len() >= 4, "{what}: {on_time:?}");
    assert!(early.len() >= on_time.len(), "{what}: {early:?}");
    assert_eq!(early[..on_time.len()], on_time[..], "{what}");
    on_time
}

const COUNT: &str = "x in 1/4\n  surface.cue += 1\n  /a {surface.cue}";

/// Whatever a row reads, above or below the rows that set it: early, late and on time the same. On one beat
/// the rows go from the top.
#[test]
fn a_row_reads_the_same_on_every_output() {
    for (what, text, first) in [
        ("a count", COUNT, [1.0, 2.0]),
        (
            "sent before it is set",
            "x in 1/4\n  /a {surface.cue}\n  surface.cue += 1",
            [0.0, 1.0],
        ),
        (
            "set by a row above",
            "x in 1/4   surface.cue += 1\nx in 1/4   /a {surface.cue}",
            [1.0, 2.0],
        ),
        (
            "set by a row below",
            "x in 1/4   /a {surface.cue}\nx in 1/4   surface.cue += 1",
            [0.0, 1.0],
        ),
        (
            "many in the 60 ms",
            "x in 1/32   surface.cue += 1\nx in 1/4   /a {surface.cue}",
            [1.0, 9.0],
        ),
        (
            "between two that set",
            "x in 1/4   surface.cue = 5\nx in 1/4   /a {surface.cue}\nx in 1/4   surface.cue = 6",
            [5.0, 5.0],
        ),
        (
            "of two controls",
            "x in 1/4\n  surface.cue += 1\n  surface.level = surface.cue / 4\n  /a {surface.level}",
            [0.25, 0.5],
        ),
    ] {
        for delay in [-60.0, 60.0] {
            let mut p = early(text, "");
            p.outputs[1].delay_ms = delay;
            let mut play = Play::of(p);
            play.to(1400);
            let (on_time, other) = (play.sent(A, "/a"), play.sent(B, "/a"));
            let count = on_time.len().min(other.len());
            assert!(count >= 8, "{what}");
            assert_eq!(other[..count], on_time[..count], "{what}, {delay} ms");
            assert_eq!(on_time[..2], first, "{what}");
        }
    }
}

/// A hit's message and a script's row on one beat, whichever writes: early, late and on time the same, and the
/// hit first.
#[test]
fn a_hit_and_a_row_read_each_other_s_writes_the_same_on_every_output() {
    for (what, script, message, first) in [
        (
            "the hit reads",
            "x in 1/4   surface.cue += 1",
            "/a {surface.cue}",
            [0.0, 4.0, 8.0, 12.0],
        ),
        (
            "the hit writes",
            "x in 1/4\n  surface.level += 0.1\n  /a {surface.level}",
            "surface.level = 0",
            // As a hand does, over what the row sets after it.
            [0.0, 0.0, 0.0, 0.0],
        ),
        (
            "the row reads",
            "x in 1/4   /a {surface.cue}",
            "surface.cue += 1",
            [1.0, 1.0, 1.0, 1.0],
        ),
        (
            "the hit does both",
            "x in 1/4   surface.cue += 1",
            "surface.cue += 1\n/a {surface.cue}",
            [1.0, 2.0, 3.0, 4.0],
        ),
    ] {
        for delay in [-60.0, 60.0] {
            let mut p = with_message(early(script, ""), message);
            p.outputs[1].delay_ms = delay;
            let mut play = Play::of(p);
            play.to(2400);
            let (on_time, other) = (play.sent(A, "/a"), play.sent(B, "/a"));
            let count = on_time.len().min(other.len());
            assert!(count >= 4, "{what}");
            assert_eq!(other[..count], on_time[..count], "{what}, {delay} ms");
            let near = on_time.iter().zip(first).all(|(a, b)| (a - b).abs() < 1e-5);
            assert!(near, "{what}: {on_time:?}");
        }
    }
}

/// What a hand does between the early send and the beat counts for the beat, and for the early output from
/// its next row on.
#[test]
fn a_hand_between_an_early_send_and_its_row_is_heard_by_the_row() {
    let text = "x in 1/2\n  /a {surface.level}\n  surface.cue += 1\n  /b {surface.cue}";
    let mut play = Play::of(early(text, ""));
    play.to(460).hand("level", 0.9);
    play.to(1400);
    let (on_time, early) = (play.sent(A, "/a"), play.sent(B, "/a"));
    let at = on_time.iter().position(|value| *value == 0.9).unwrap();
    assert_eq!(early[at], 0.2, "sent before the hand");
    assert_eq!(early[at + 1..on_time.len()], on_time[at + 1..]);
    // The count is the script's own, and nothing of the rehearsal is left in it.
    both(&play, "/b", "the count");
}

#[test]
fn a_lane_an_edit_and_a_second_clip_are_heard_the_same_early() {
    let text = "x in 1/4\n  surface.level = 0.9\n  /a {surface.level}";
    let mut p = early(text, "");
    p.clip_mut(TRACK, 0)
        .unwrap()
        .lanes
        .push(lane("level", 0.5, 0.5));
    let mut play = Play::of(p);
    play.to(1400);
    let heard = both(&play, "/a", "a lane");
    assert!(heard.iter().all(|value| *value == 0.5), "{heard:?}");

    let mut p = early(COUNT, COUNT);
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
    let mut play = Play::of(p.clone());
    play.to(300)
        .script("x in 1/4\n  surface.cue += 2\n  /a {surface.cue}");
    play.to(2000);
    both(&play, "/a", "an edit on its boundary");
    let mut play = Play::of(p);
    play.to(300).launch(1);
    play.to(2000);
    both(&play, "/a", "a second clip");
}

/// The rehearsal goes as far into a ramp as its last frame before the beat, to within one.
#[test]
fn a_ramp_under_way_is_rehearsed_as_far_as_it_comes() {
    let text = "0>1 in 1   surface.level = hit.value\nx in 1/4   /a {surface.level}";
    let mut play = Play::of(early(text, ""));
    play.to(1900);
    let (on_time, early) = (play.sent(A, "/a"), play.sent(B, "/a"));
    assert!(on_time.len() >= 6);
    for (on_time, early) in on_time.iter().zip(&early) {
        assert!((on_time - early).abs() < 0.03, "{on_time} and {early}");
    }
}

/// A set where no output sends early, or nothing is set, rehearses nothing and marks nothing.
#[test]
fn nothing_is_rehearsed_where_nothing_needs_it() {
    let late = |script: &str| set_of(script, "");
    for (what, p, needed) in [
        ("late", late(COUNT), false),
        (
            "sets nothing",
            early("x in 1/4   /a {surface.cue}", ""),
            false,
        ),
        (
            "reads nothing",
            early("x in 1/4\n  surface.cue += 1\n  /a 1", ""),
            false,
        ),
        ("both", early(COUNT, ""), true),
    ] {
        let before = carry::REHEARSALS.get();
        let mut play = Play::of(p);
        play.to(1400);
        assert_eq!(carry::REHEARSALS.get() > before, needed, "{what}");
    }
    let marked = |p: Project| {
        let play = Play::of(p);
        let mut voices = play.sim.planner.voices.iter();
        voices.any(|voice| voice.runs.early)
    };
    assert!(!marked(late(COUNT)) && !marked(early("x in 1/4   /a 1", "")));
    assert!(marked(early(COUNT, "")));
    // An edit that brings in the first set marks its track.
    let mut play = Play::of(early("x in 1/4   /a {surface.cue}", ""));
    play.to(300).script(COUNT);
    play.to(1900);
    assert!(play.sim.planner.voices.iter().any(|voice| voice.runs.early));
}
