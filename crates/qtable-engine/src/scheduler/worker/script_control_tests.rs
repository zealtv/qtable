//! A script's rows read and set the track's controls, on a real worker heard on a socket. The track's
//! Surface has a Gain, 0 to 1, stored at 0.
use super::script_tests::{heard_messages, sets};
use super::*;
use crate::model::*;
use crate::scheduler::runs::tests::{TRACK, level, project};
use crate::scheduler::scripts::{ScriptNote, ScriptTrouble};
use std::net::UdpSocket;

/// What a set whose clip plays `text` and nothing else sent, over a time, and what it said.
pub(super) struct Played {
    went: Vec<(f64, rosc::OscMessage)>,
    pub said: Vec<ScriptNote>,
}

/// A change to the set as it plays, and the command that brings it.
pub(super) type Change = fn(&mut Project) -> SchedulerCommand;

/// `turn` is a hand's move of Gain to 1, made at so many ms.
fn played(p: Project, text: &str, turn: Option<u64>, time: u64) -> Played {
    let turned: Change = |p| {
        p.set_parameter_values(&level().parameter, vec![(level().field, 1.0)])
            .unwrap();
        let edit = crate::ingress::ValueEdit::for_test(p.clone(), vec![level()]);
        SchedulerCommand::UpdateParameters(edit)
    };
    played_through(p, text, turn.map(|at| (at, turned)).as_slice(), time)
}

/// The same over `time` ms, through `changes`, each made at so many ms.
pub(super) fn played_through(
    mut p: Project,
    text: &str,
    changes: &[(u64, Change)],
    time: u64,
) -> Played {
    let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = receiver.local_addr().unwrap().port();
    for output in &mut p.outputs {
        output.destination_mut().unwrap().port = port;
    }
    p.clip_mut(TRACK, 0).unwrap().script = text.into();
    p.global_quantisation = GlobalQuantisation::None;
    p.validate().unwrap();
    let handle = spawn_configured(
        p.clone(),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
    )
    .unwrap();
    handle.send(SchedulerCommand::Launch(TRACK, 0)).unwrap();
    let mut went = Vec::new();
    let begun = Instant::now();
    let mut hear_until = |at: u64| {
        let heard_from = begun.elapsed();
        let left = Duration::from_millis(at).saturating_sub(heard_from);
        went.extend(heard_messages(&receiver, left));
    };
    for (at, change) in changes {
        hear_until(*at);
        handle.send(change(&mut p)).unwrap();
    }
    hear_until(time);
    let said = handle.events.try_iter().filter_map(|event| match event {
        SchedulerEvent::Script(note) => Some(note),
        _ => None,
    });
    let said = said.collect();
    drop(handle);
    Played { went, said }
}

impl Played {
    /// The first argument of each message to `address`, as it was sent.
    pub fn args(&self, address: &str) -> Vec<&rosc::OscType> {
        let went = self.went.iter().filter(|(_, m)| m.addr == address);
        went.map(|(_, m)| &m.args[0]).collect()
    }

    pub fn floats(&self, address: &str) -> Vec<f32> {
        let args = self.args(address).into_iter();
        args.map(|arg| match arg {
            rosc::OscType::Float(value) => *value,
            other => panic!("{other:?}"),
        })
        .collect()
    }

    /// What the user was told, in words.
    pub fn told(&self) -> Vec<String> {
        self.said.iter().map(ScriptNote::text).collect()
    }
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
}

/// A hand turns Gain up part-way: the next message reads it, and the marks within what is asked ahead.
#[test]
fn a_message_and_a_mark_read_what_a_hand_gives() {
    let text = "x in 1/4 /a {surface.gain}\nx in 1/4 chance {surface.gain * 100} /b 1";
    let played = played(project(true, vec![]), text, Some(400), 1000);
    let a = played.floats("/a");
    assert!(a.len() >= 7, "{a:?}");
    // At 0, 125, 250, 375 and then from 500 ms.
    let turned = a.iter().position(|value| *value == 1.0).unwrap();
    assert!((3..=5).contains(&turned), "{a:?}");
    assert!(a[..turned].iter().all(|value| *value == 0.0), "{a:?}");
    assert!(a[turned..].iter().all(|value| *value == 1.0), "{a:?}");
    // A chance of 0 never plays and one of 1 always does.
    let b = played.args("/b").len();
    let after = a.len() - turned;
    assert!(b == after || b + 1 == after, "{b} of {a:?}");
    assert_eq!(played.said, []);
}

#[test]
fn a_control_the_track_has_not_got_gives_its_default_and_one_without_is_told_of_once() {
    let text = "control busy 0.5\nx in 1/4 /a {surface.busy}\nx in 1/4 chance {surface.none} /b 1\n\
                x in 1/4 /c {surface.none}\n  /d 1";
    let played = played(project(true, vec![]), text, None, 700);
    let a = played.floats("/a");
    assert!(a.len() >= 4 && a.iter().all(|value| *value == 0.5), "{a:?}");
    assert!(played.args("/b").is_empty() && played.args("/c").is_empty());
    assert_eq!(played.args("/d").len(), a.len(), "the row's others play");
    assert_eq!(
        played.told(),
        ["Clip 'clip': its script finds no surface.none on this track"]
    );
}

/// Each row's hit nudges Gain once, whatever the outputs, and each line sees what the lines above it wrote.
#[test]
fn a_row_sets_a_control_once_and_its_lines_see_it_in_order() {
    let mut p = project(true, vec![]);
    let second = TrackId(202);
    p.outputs
        .push(Track::new_output(second, "Out 2", "127.0.0.1", 9001));
    p.outputs[1].delay_ms = 40.0;
    p.tracks[0].route = Route::Outputs(vec![TrackId(201), second]);
    let text = "x in 1/2\n  /a {surface.gain}\n  surface.gain += 0.25\n  /b {surface.gain}";
    let played = played(p, text, None, 700);
    // Two outputs, at 0, 250 and 500 ms.
    let steps = |from: f32| [0, 0, 1, 1, 2, 2].map(|n| from + 0.25 * n as f32);
    let (mut a, mut b) = (played.floats("/a"), played.floats("/b"));
    a.sort_by(f32::total_cmp);
    b.sort_by(f32::total_cmp);
    assert!(near(&a, &steps(0.0)), "{a:?}");
    assert!(near(&b, &steps(0.25)), "{b:?}");
    // The control itself is sent too.
    assert!(
        played
            .floats("/gain")
            .iter()
            .any(|value| (value - 0.75).abs() < 1e-5)
    );
    assert_eq!(played.said, []);
}

/// A track turned off still sets its controls, and sends nothing.
#[test]
fn a_track_turned_off_still_sets() {
    let values = sets(
        |p| p.tracks[0].mixer.active = false,
        "x in 1/2 surface.gain += 0.25",
        Duration::from_millis(700),
    );
    assert_eq!(values, Some(0.75));
}

#[test]
fn a_line_that_gives_nothing_is_told_of_once_a_launch() {
    let text = "x in 1/4 /a {1 / surface.gain}\nx in 1/4 surface.gain /= 0";
    let played = played(project(true, vec![]), text, None, 500);
    assert!(played.args("/a").is_empty());
    let lines = played.said.iter().map(|note| match &note.trouble {
        ScriptTrouble::Skipped { line, .. } => *line,
        other => panic!("{other:?}"),
    });
    let mut lines: Vec<_> = lines.collect();
    lines.sort_unstable();
    assert_eq!(lines, [1, 2]);
}

/// A ramp moves a control on the frames, and a track turned off still does.
#[test]
fn a_ramp_moves_a_control_as_it_goes() {
    for active in [true, false] {
        let value = sets(
            |p| p.tracks[0].mixer.active = active,
            "0>1 in 4 surface.gain = hit.value",
            Duration::from_millis(1000),
        );
        // Half way, a frame and a late pass aside.
        assert!(
            value.is_some_and(|value| (0.44..=0.51).contains(&value)),
            "{value:?}"
        );
    }
}

/// The right side of a set reads the script's own defaults, as its messages do, and a control of another
/// kind than the text gives isn't set.
#[test]
fn a_set_reads_the_defaults_and_leaves_a_control_of_another_kind_alone() {
    let text =
        "control depth 0.5\nx in 1/4   surface.gain = surface.depth / 2\n  /a {surface.gain}";
    let played = played(project(true, vec![]), text, None, 400);
    let a = played.floats("/a");
    assert!(
        a.len() >= 2 && a.iter().all(|value| *value == 0.25),
        "{a:?}"
    );
    assert_eq!(played.said, []);

    let text = "control gain on\nx in 1/4\n  surface.gain = true\n  /a {surface.gain}";
    let played = self::played(project(true, vec![]), text, None, 400);
    assert!(
        played
            .args("/a")
            .iter()
            .all(|a| **a == rosc::OscType::Bool(true)),
        "the default"
    );
    assert!(played.floats("/gain").iter().all(|value| *value == 0.0));
    assert_eq!(
        played.told(),
        [
            "Clip 'clip': gain on Control Surface is a number; this script expects a switch, and plays on with on"
        ]
    );
}

/// Two rows set what a lane has: told of once.
#[test]
fn a_control_that_a_lane_has_is_told_of_once_a_launch() {
    let mut p = project(true, vec![]);
    let clip = p.clip_mut(TRACK, 0).unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: crate::scheduler::runs::tests::gain(),
        points: vec![Breakpoint::new(BeatTime(0), 0.5)],
        region: None,
    }));
    let text = "x in 1/4   surface.gain = 1\nx in 1/8   surface.gain = 0";
    let played = played(p, text, None, 600);
    assert!(played.floats("/gain").iter().all(|value| *value == 0.5));
    assert_eq!(
        played.told(),
        ["Clip 'clip': its envelope drives surface.gain; what its script sets there does nothing"]
    );
}
