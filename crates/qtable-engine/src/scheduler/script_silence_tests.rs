//! A clip that has played out and sounds again while it is still launched, on the simulated worker: its script
//! goes on from there, and nothing of the time it was silent is sent or set. A beat lasts 500 ms, the clip
//! one bar with Loop off, and its follow action comes after eight.
use super::cluster_sim::*;
use super::script_sets_tests::{Play, set_of};
use super::*;
use crate::edit::ProjectEdit;
use crate::model::*;

const TRACK: TrackId = TrackId(1);
const BAR: u64 = 4 * 960;
/// Four a beat, sixteen in the clip's bar.
const COUNT: &str = "x in 1/4\n  surface.cue += 1\n  /a {surface.cue}";
/// The same count, in words that tell the two texts apart.
const EDITED: &str = "x in 1/2\n  surface.cue += 1\n  /b {surface.cue}";

type Edit = fn(&mut Play);

fn one_bar(text: &str) -> Project {
    let mut p = set_of(text, "");
    let clip = p.clip_mut(TRACK, 0).unwrap();
    (clip.end, clip.loop_end) = (BeatTime(BAR), BeatTime(BAR));
    clip.looping = false;
    let follow = &mut clip.follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = FollowAction::PlayAgain;
    (follow.linked, follow.time) = (false, BeatTime(8 * BAR));
    p
}

fn clip(p: &mut Project) -> &mut Clip {
    p.clip_mut(TRACK, 0).unwrap()
}

fn loop_on(play: &mut Play) {
    play.edit(|p| clip(p).looping = true);
}

/// What `output` was sent at `address`: the ms since the launch, to the nearest ten, and the number.
fn heard(play: &Play, output: TrackId, address: &str) -> Vec<(i128, f32)> {
    let to = play.sim.datagrams.iter().filter(|d| d.output == output);
    let messages = to.filter_map(|d| match rosc::decoder::decode_udp(&d.bytes).ok()?.1 {
        OscPacket::Message(message) if message.addr.ends_with(address) => {
            Some((d.at, message.args.first()?.clone().float()?))
        }
        _ => None,
    });
    messages
        .map(|(at, value)| ((at + 5_000_000) / 10_000_000 * 10, value))
        .collect()
}

/// The case the review found: edited while silent, then Loop on.
#[test]
fn an_edit_made_in_the_silence_is_heard_once_loop_goes_on_and_the_count_goes_on() {
    let mut play = Play::of(one_bar(COUNT));
    play.to(4100).script(EDITED);
    play.to(4300);
    assert_eq!(heard(&play, A, "/a").len(), 16);
    loop_on(&mut play);
    play.to(5300);
    assert_eq!(heard(&play, A, "/a").len(), 16, "the old text is done");
    let on = [(4500, 17.0), (4750, 18.0), (5000, 19.0), (5250, 20.0)];
    assert_eq!(heard(&play, A, "/b"), on);
    // B hears all of it 60 ms later.
    let late = [(4560, 17.0), (4810, 18.0), (5060, 19.0)];
    assert_eq!(heard(&play, B, "/b")[..3], late);
}

/// `heard` as its numbers, which a count gives one after another.
fn counts(play: &Play, output: TrackId, address: &str) -> Vec<f32> {
    heard(play, output, address).iter().map(|h| h.1).collect()
}

/// The ms of each of the clip's hits, which its script never moves.
fn hits(play: &Play) -> [Vec<i128>; 2] {
    [A, B].map(|output| {
        let hits = heard(play, output, "/hit");
        hits.iter().map(|hit| hit.0).collect()
    })
}

fn half_speed(play: &mut Play) {
    let (track, slot, change) = (TRACK, 0, SpeedChange::Half);
    let press = ProjectEdit::ChangeClipSpeed {
        track,
        slot,
        change,
    };
    crate::edit::apply(&mut play.project, press).unwrap();
    let speed = crate::ingress::ClipSpeed {
        track,
        clip: clip(&mut play.project).id,
        doublings: change.doublings(),
    };
    let update = crate::ingress::ValidatedProject::from_edit(play.project.clone());
    let update = update.with_speeds(vec![speed]);
    let controls = play.sim.stages.controls();
    let update = parameter_controls::PreparedProject::on_scheduler(update, controls);
    let update = SchedulerCommand::UpdateValidatedProject(update);
    play.sim.command(update);
}

fn bars(p: &mut Project, start: u64, end: u64) {
    let clip = clip(p);
    (clip.start, clip.loop_start) = (BeatTime(start * BAR), BeatTime(start * BAR));
    (clip.end, clip.loop_end) = (BeatTime(end * BAR), BeatTime(end * BAR));
}

/// Whatever has the clip sound again, with no edit to the text: from the next beat of its rows, at 4375, and
/// the hits as they are without a script.
#[test]
fn whatever_ends_the_silence_the_count_goes_on_from_where_it_stood() {
    let ways: [(&str, Edit); 4] = [
        ("Loop on", loop_on),
        ("a longer clip", |play| play.edit(|p| bars(p, 0, 4))),
        ("a Region moved", |play| play.edit(|p| bars(p, 2, 6))),
        ("longer, and still over, then Loop on", |play| {
            play.edit(|p| bars(p, 0, 2));
            loop_on(play);
        }),
    ];
    for (what, way) in ways {
        let played = |text: &str| {
            let mut play = Play::of(one_bar(text));
            way(play.to(4300));
            play.to(4700);
            play
        };
        let play = played(COUNT);
        let sent = heard(&play, A, "/a");
        assert_eq!(sent.len(), 19, "{what}: {sent:?}");
        // To the nearest ten.
        assert!(
            sent[15].0 < 1900 && sent[16].0.abs_diff(4375) <= 5,
            "{what}: {sent:?}"
        );
        for output in [A, B] {
            let count = counts(&play, output, "/a");
            let want: Vec<_> = (1..=count.len()).map(|n| n as f32).collect();
            assert_eq!(count, want, "{what}");
        }
        assert_eq!(hits(&play), hits(&played("")), "{what}");
    }
}

/// An edit that leaves the clip over sends and sets nothing: to its text, its length or its speed. What comes
/// after it counts on.
#[test]
fn what_leaves_the_clip_over_sends_and_sets_nothing() {
    let edits: [(&str, Edit); 4] = [
        ("the text", |play| play.script(EDITED)),
        ("a longer clip", |play| play.edit(|p| bars(p, 0, 2))),
        ("Half Speed", half_speed),
        ("Half Speed twice", |play| {
            half_speed(play);
            play.to(5000);
            half_speed(play);
        }),
    ];
    for (what, edit) in edits {
        let mut play = Play::of(one_bar(COUNT));
        edit(play.to(4300));
        play.to(6100);
        let all = |play: &Play| [counts(play, A, "/a"), counts(play, A, "/b")].concat();
        assert_eq!(all(&play).len(), 16, "{what}");
        loop_on(&mut play);
        play.to(7100);
        let count = all(&play);
        assert!(count.len() >= 18, "{what}: {count:?}");
        let want: Vec<_> = (1..=count.len()).map(|n| n as f32).collect();
        assert_eq!(count, want, "{what}");
    }
}

/// The text and Loop in one edit, as an undo may bring them: nothing plays for the new text to wait for.
#[test]
fn a_text_that_comes_with_loop_is_heard_at_once() {
    let mut p = one_bar(COUNT);
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    let mut play = Play::of(p);
    play.to(4300).edit(|p| {
        clip(p).looping = true;
        clip(p).script = EDITED.into();
    });
    play.to(4900);
    assert_eq!(heard(&play, A, "/a").len(), 16);
    assert_eq!(heard(&play, A, "/b"), [(4500, 17.0), (4750, 18.0)]);
}

/// A first text, and an edit that still waited for its beat as the clip ended. Both are in, and told of, while
/// the clip is silent.
#[test]
fn a_first_text_and_one_that_waited_come_in_with_the_silence() {
    let mut play = Play::of(one_bar(""));
    play.to(4100).script(EDITED);
    let begun = |play: &mut Play| {
        let told = play.sim.planner.scripts_begun();
        told.into_iter().map(|(_, text)| text).collect::<Vec<_>>()
    };
    assert_eq!(begun(&mut play), [EDITED]);
    loop_on(play.to(4300));
    play.to(4900);
    assert_eq!(heard(&play, A, "/b"), [(4500, 1.0), (4750, 2.0)]);

    let mut p = one_bar(COUNT);
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(4));
    let mut play = Play::of(p);
    play.to(1100).script(EDITED);
    play.to(1500);
    assert!(begun(&mut play).is_empty());
    play.to(2500);
    assert_eq!(begun(&mut play), [EDITED]);
    loop_on(play.to(4300));
    play.to(4900);
    assert_eq!(heard(&play, A, "/a").len(), 16);
    assert_eq!(heard(&play, A, "/b"), [(4500, 17.0), (4750, 18.0)]);
}

/// Loop on just after the end, while the late output has still to send the last of the bar: it does, and the
/// two outputs hear the same. So too where one sends early, and after the silence of a clip cut short of what its
/// script had answered.
#[test]
fn every_output_hears_the_same_on_both_sides_of_the_silence() {
    let text = "x in 1/16\n  surface.cue += 1\n  /a {surface.cue}";
    for (what, delay, cut, on) in [
        ("late, at once", 60.0, None, 2020),
        ("late", 60.0, None, 4300),
        ("early", -60.0, None, 4300),
        ("cut short, late", 60.0, Some(1900), 4300),
        ("cut short, early", -60.0, Some(1900), 4300),
    ] {
        let mut p = one_bar(text);
        p.outputs[1].delay_ms = delay;
        let mut play = Play::of(p);
        if let Some(cut) = cut {
            play.to(cut).edit(|p| {
                let clip = clip(p);
                (clip.end, clip.loop_end) = (BeatTime(BAR / 2), BeatTime(BAR / 2));
            });
        }
        loop_on(play.to(on));
        play.to(on + 400);
        let on_time = counts(&play, A, "/a");
        let want: Vec<_> = (1..=on_time.len()).map(|n| n as f32).collect();
        assert_eq!(on_time, want, "{what}");
        // The late output of a clip cut short doesn't finish, and the early one was ahead of the cut.
        let since = if cut.is_some() { i128::from(on) } else { 0 };
        let heard = |output| {
            let all = heard(&play, output, "/a").into_iter();
            all.filter(|(at, _)| *at >= since).map(|(_, value)| value)
        };
        let both: Vec<_> = heard(A).zip(heard(B)).collect();
        assert!(both.len() >= if cut.is_some() { 8 } else { 70 }, "{what}");
        assert!(both.iter().all(|(a, b)| a == b), "{what}: {both:?}");
    }
}

/// A tempo changed in the silence places the rows by the beat.
#[test]
fn a_tempo_changed_in_the_silence_is_kept_to() {
    let mut play = Play::of(one_bar(COUNT));
    play.to(3000);
    let tempo = Tempo::new(60.0).unwrap();
    play.project.tempo = tempo;
    play.sim.command(SchedulerCommand::SetTempo(tempo));
    loop_on(play.to(4300));
    play.to(4900);
    // Beat 6 at 3000, and a second each from there.
    assert_eq!(heard(&play, A, "/a")[16..], [(4500, 17.0), (4750, 18.0)]);
}
