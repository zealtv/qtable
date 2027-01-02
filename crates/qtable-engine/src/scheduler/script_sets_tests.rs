//! What a script's rows set, beside all that may want the same control, on the simulated worker: a lane, a
//! hand, a line of a message, an LFO, a second clip, an edit, an undo and a stop. Cue runs from 0 to 100 and
//! stands at 0, Level from 0 to 1 and stands at 0.2. A beat lasts 500 ms.
use super::automation::AutomationState::{self, Following, Held, Overridden, Written};
use super::cluster_sim::*;
use super::values::sway::Sway;
use super::*;
use crate::model::*;

const TRACK: TrackId = TrackId(1);

/// The flood: fifteen rows of 64 sets a second, 960 in all.
fn flood() -> String {
    "x in 1/32   surface.cue += 0.01\n".repeat(15)
}

/// A track of two clips, one looping beat each, the first with `script` in it and the second `other`. It
/// sends to A on time and to B 60 ms late.
pub(super) fn set_of(script: &str, other: &str) -> Project {
    let mut p = super::carry_sim_tests::set(&["/hit 1"], 60.0);
    p.global_quantisation = GlobalQuantisation::None;
    let mut first = p.tracks[0].slots[0].clip.take().unwrap();
    let mut second = first.clone();
    second.id = ClipId(first.id.0 + 1);
    first.script = script.into();
    second.script = other.into();
    p.tracks[0].slots[0].clip = Some(first);
    while p.tracks[0].slots.len() < 2 {
        p.tracks[0].slots.push(Default::default());
    }
    while p.scenes.len() < p.tracks[0].slots.len() {
        let id = SceneId(p.scenes.len() as u64 + 1);
        p.scenes.push(Scene::new(id, ""));
    }
    p.tracks[0].slots[1].clip = Some(second);
    p.validate().unwrap();
    p
}

fn field(key: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TRACK,
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey(key.into()),
        },
        field: FieldKey("v".into()),
    }
}

pub(super) struct Play {
    pub sim: Sim,
    pub project: Project,
}

impl Play {
    pub fn of(project: Project) -> Self {
        let sim = Sim::new(project, MS(20), MS(3)).on_the_wire().launched();
        let project = (*sim.planner.project).clone();
        Self { sim, project }
    }

    fn new(script: &str) -> Self {
        Self::of(set_of(script, ""))
    }

    pub fn to(&mut self, ms: u64) -> &mut Self {
        self.sim.run_until(self.sim.start + MS(ms));
        self
    }

    fn stands(&self, key: &str) -> Option<(f64, AutomationState)> {
        let values = self.sim.stages.automation_values(self.sim.now);
        let of = values.iter().find(|value| value.field == field(key));
        of.map(|value| ((value.value * 1000.0).round() / 1000.0, value.state))
    }

    pub fn hand(&mut self, key: &str, value: f64) {
        let field = field(key);
        let p = &mut self.project;
        p.set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
            .unwrap();
        let edit = crate::ingress::ValueEdit::for_test(p.clone(), vec![field]);
        self.sim.command(SchedulerCommand::UpdateParameters(edit));
    }

    pub fn edit(&mut self, change: impl FnOnce(&mut Project)) {
        change(&mut self.project);
        self.project.validate().unwrap();
        let project = self.project.clone();
        self.sim.command(SchedulerCommand::UpdateProject(project));
    }

    pub fn script(&mut self, text: &str) {
        self.edit(|p| p.clip_mut(TRACK, 0).unwrap().script = text.into());
    }

    pub fn launch(&mut self, slot: usize) {
        self.sim.command(SchedulerCommand::Launch(TRACK, slot));
    }

    fn reenable(&mut self) {
        self.sim.command(SchedulerCommand::ReEnableAutomation(None));
    }

    /// The numbers sent to `address` on `output`, as they were sent.
    pub fn sent(&self, output: TrackId, address: &str) -> Vec<f32> {
        let to = self.sim.datagrams.iter().filter(|d| d.output == output);
        let messages = to.filter_map(|d| match rosc::decoder::decode_udp(&d.bytes).ok()?.1 {
            OscPacket::Message(message) if message.addr.ends_with(address) => Some(message),
            _ => None,
        });
        messages
            .filter_map(|message| message.args.first()?.clone().float())
            .collect()
    }
}

/// A lane on `key` of the first clip, from `from` to `to` over its beat.
pub(super) fn lane(key: &str, from: f64, to: f64) -> Lane {
    let FieldRef { parameter, field } = field(key);
    Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: parameter.device,
            parameter: parameter.key,
            field,
        },
        points: vec![
            Breakpoint::new(BeatTime(0), from),
            Breakpoint::new(BeatTime(960), to),
        ],
        region: None,
    })
}

const COUNT: &str = "x in 1/2   surface.cue += 1";

#[test]
fn a_set_is_automation_and_its_last_stays_when_the_clip_stops() {
    let mut play = Play::new("x in 1   surface.level = 0.7");
    assert_eq!(play.to(100).stands("level"), Some((0.7, Following)));
    // Nothing is stored.
    let stored = play.sim.planner.project.field(&field("level")).unwrap();
    assert_eq!(stored.value, 0.2);
    play.sim.command(SchedulerCommand::StopTrack(TRACK));
    assert_eq!(play.to(1500).stands("level"), Some((0.7, Held)));
    play.sim.command(SchedulerCommand::Stop);
    assert_eq!(play.to(1600).stands("level"), Some((0.7, Held)));
    for output in [A, B] {
        assert_eq!(play.sent(output, "/level").last(), Some(&0.7));
    }
}

#[test]
fn a_lane_wins_and_once_it_goes_the_script_counts_from_what_stands() {
    let mut p = set_of("x in 1/2\n  surface.level += 0.1", "");
    let clip = p.clip_mut(TRACK, 0).unwrap();
    clip.lanes.push(lane("level", 0.5, 0.5));
    let mut play = Play::of(p);
    assert_eq!(play.to(900).stands("level"), Some((0.5, Following)));
    // The sets did nothing: nothing overrides the lane, and nothing was counted.
    assert_eq!(play.to(1100).stands("level"), Some((0.5, Following)));
    play.edit(|p| drop(p.clip_mut(TRACK, 0).unwrap().lanes.pop()));
    assert_eq!(play.to(1200).stands("level"), Some((0.5, Following)));
    assert_eq!(play.to(1300).stands("level"), Some((0.6, Following)));
    // A lane that comes again has it again, and the script's 0.6 is forgotten with it.
    let lane = lane("level", 0.1, 0.1);
    play.edit(|p| p.clip_mut(TRACK, 0).unwrap().lanes.push(lane));
    assert_eq!(play.to(1450).stands("level"), Some((0.1, Following)));
    play.edit(|p| drop(p.clip_mut(TRACK, 0).unwrap().lanes.pop()));
    assert_eq!(play.to(1550).stands("level"), Some((0.2, Following)));
}

/// The script counts on unheard, and is where it would have been once the hand lets go.
#[test]
fn a_hand_holds_until_re_enable_and_the_script_counts_on() {
    // B sends the stored 0 at Play, as the first count comes to it 60 ms later.
    let counted = |play: &Play, output| -> Vec<f32> {
        let sent = play.sent(output, "/cue").into_iter();
        sent.skip_while(|value| *value == 0.0).collect()
    };
    let mut play = Play::new(COUNT);
    // At 0, 250, 500 and so on.
    assert_eq!(play.to(300).stands("cue"), Some((2.0, Following)));
    play.hand("cue", 50.0);
    assert_eq!(play.to(900).stands("cue"), Some((50.0, Overridden)));
    for output in [A, B] {
        assert_eq!(counted(&play, output), [1.0, 2.0, 50.0]);
    }
    // An edit that has nothing to do with it changes nothing of that.
    play.edit(|p| p.tracks[0].name.push('x'));
    assert_eq!(play.to(1100).stands("cue"), Some((50.0, Overridden)));
    play.reenable();
    assert_eq!(play.stands("cue"), Some((5.0, Following)));
    assert_eq!(play.to(1350).stands("cue"), Some((6.0, Following)));
    for output in [A, B] {
        assert_eq!(counted(&play, output)[3..], [5.0, 6.0]);
    }
}

#[test]
fn a_hand_before_the_first_set_holds_too_until_the_next_launch() {
    let mut play = Play::new(". x in 2   surface.level = 0.7");
    play.to(100).hand("level", 0.9);
    assert_eq!(play.to(900).stands("level"), Some((0.9, Overridden)));
    // The launch lets go; the control stays where it is until the first set.
    play.launch(0);
    assert_eq!(play.to(1000).stands("level"), Some((0.9, Following)));
    assert_eq!(play.to(1500).stands("level"), Some((0.7, Following)));
}

/// With nothing set yet, Re-Enable Automation has no value to go back to.
#[test]
fn re_enable_before_the_first_set_leaves_the_control_where_it_is() {
    let mut play = Play::new(". x in 2   surface.level += 0.05");
    play.to(100).hand("level", 0.9);
    play.to(200).reenable();
    assert_eq!(play.to(300).stands("level"), Some((0.9, Following)));
    assert_eq!(play.to(600).stands("level"), Some((0.95, Following)));
}

#[test]
fn a_line_of_a_message_takes_it_as_a_hand_does() {
    let mut p = set_of(COUNT, "");
    let clip = p.clip_mut(TRACK, 0).unwrap();
    let line = clip.lanes.iter_mut().find(|lane| lane.message().is_some());
    let key = line.as_ref().unwrap().message().unwrap().key.clone();
    *line.unwrap() = Lane::Message(MessageLane::parse(key, "surface.cue = 40").unwrap());
    let mut play = Play::of(p);
    assert_eq!(play.to(900).stands("cue"), Some((40.0, Written)));
    // On the beat it goes before the row, whose first count goes on from what stands.
    play.reenable();
    assert_eq!(play.stands("cue"), Some((44.0, Following)));
    // The message's next hit takes it again.
    assert_eq!(play.to(1100).stands("cue"), Some((40.0, Written)));
}

/// An LFO adds to what the script set, and `+=` counts without it.
#[test]
fn an_lfo_adds_to_it_and_a_count_leaves_it_out() {
    let mut play = Play::new(COUNT);
    let sway = Sway::new(vec![field("cue")], 0.3).alone();
    play.sim.stages.set_offsets(sway);
    play.edit(|_| ());
    assert_eq!(play.to(1100).stands("cue"), Some((5.0, Following)));
    let (mut apart, mut last) = (false, 0.0f32);
    for value in play.sent(A, "/cue") {
        apart |= (value - value.round()).abs() > 0.05;
        last = last.max(value);
    }
    assert!(apart, "the LFO is heard");
    assert!(last < 40.0, "{last}");
}

#[test]
fn a_second_clip_has_it_from_its_launch_and_one_that_sets_nothing_leaves_it() {
    let launched = |other: &str| {
        let mut play = Play::of(set_of("x in 1/4   surface.level = 0.7", other));
        play.to(310).launch(1);
        play
    };
    let mut play = launched("x in 1/4   surface.level = 0.4");
    assert_eq!(play.to(600).stands("level"), Some((0.4, Following)));
    let mut play = launched("");
    assert_eq!(play.to(600).stands("level"), Some((0.7, Held)));
    // A hand's move lets go at a launch that automates the control, and at no other.
    for (other, stands) in [
        ("x in 1/4   surface.level = 0.4", (0.4, Following)),
        ("x in 1/4   surface.cue = 4", (0.9, Overridden)),
    ] {
        let mut play = Play::of(set_of("x in 1/4   surface.level = 0.7", other));
        play.to(200).hand("level", 0.9);
        play.to(310).launch(1);
        assert_eq!(play.to(600).stands("level"), Some(stands), "{other}");
    }
}

#[test]
fn of_two_rows_the_later_set_wins_and_on_one_beat_the_lower_row() {
    let text = "x in 1   surface.level = 0.7\nx in 1/2   surface.level = 0.4";
    let mut play = Play::new(text);
    assert_eq!(play.to(100).stands("level"), Some((0.4, Following)));
    let text = "x in 1/2   surface.level = 0.4\nx in 1   surface.level = 0.7";
    let mut play = Play::new(text);
    assert_eq!(play.to(100).stands("level"), Some((0.7, Following)));
    assert_eq!(play.to(300).stands("level"), Some((0.4, Following)));
}

/// An edit comes in on its boundary in the same launch: a hand's hold outlasts it, what the new text no
/// longer sets stays, and what it newly sets is its own from there. An undo of it is an edit.
#[test]
fn an_edit_keeps_a_hand_s_hold_and_what_it_no_longer_sets_stays() {
    let quantised = || {
        let mut p = set_of("x in 1/4   surface.level = 0.7", "");
        p.global_quantisation =
            GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
        Play::of(p)
    };
    let mut play = quantised();
    play.to(200).script("x in 1/4   surface.cue += 1");
    // The old text has until the boundary, at 500.
    assert_eq!(play.to(480).stands("level"), Some((0.7, Following)));
    assert_eq!(play.to(600).stands("level"), Some((0.7, Held)));
    assert_eq!(play.stands("cue"), Some((1.0, Following)));
    play.hand("cue", 50.0);
    play.script("x in 1/4   surface.cue += 1\nx in 1/4   surface.level = 0.3");
    assert_eq!(play.to(1100).stands("cue"), Some((50.0, Overridden)));
    assert_eq!(play.stands("level"), Some((0.3, Following)));
    play.reenable();
    let counted = play.stands("cue").unwrap().0;
    assert_eq!(counted, 5.0, "it counted on through the edit");

    // Taken back before its boundary, it changes nothing.
    let mut play = quantised();
    play.to(200).hand("level", 0.9);
    play.script("x in 1/4   surface.cue += 1");
    play.to(300).script("x in 1/4   surface.level = 0.7");
    assert_eq!(play.to(800).stands("level"), Some((0.9, Overridden)));
    assert_eq!(play.stands("cue").map(|(value, _)| value), None);
}

/// A hand's move that is undone is another: the stored value goes back, and the hold stays.
#[test]
fn an_undone_hand_s_move_still_holds_and_a_set_is_never_undone() {
    let mut play = Play::new("x in 1/4   surface.level = 0.7");
    play.to(200).hand("level", 0.9);
    play.to(300).hand("level", 0.2);
    assert_eq!(play.to(600).stands("level"), Some((0.2, Overridden)));
    play.reenable();
    assert_eq!(play.stands("level"), Some((0.7, Following)));
}

#[test]
fn a_ramp_is_heard_on_the_frames_and_goes_on_unheard_under_a_hand_or_a_lane() {
    let text = "0>1 in 2   surface.level = hit.value";
    let mut play = Play::new(text);
    let (value, state) = play.to(500).stands("level").unwrap();
    assert!((0.46..=0.51).contains(&value), "{value}");
    assert_eq!(state, Following);
    let steps = play.sent(A, "/level");
    assert!(steps.len() > 12 && steps.is_sorted_by(|a, b| a <= b || *a == 0.2));
    play.hand("level", 0.05);
    assert_eq!(play.to(750).stands("level"), Some((0.05, Overridden)));
    play.reenable();
    let (value, _) = play.stands("level").unwrap();
    assert!((0.7..=0.76).contains(&value), "{value}");

    let mut p = set_of(text, "");
    p.clip_mut(TRACK, 0)
        .unwrap()
        .lanes
        .push(lane("level", 0.5, 0.5));
    let mut play = Play::of(p);
    assert_eq!(play.to(600).stands("level"), Some((0.5, Following)));
}

/// Each write copies the values, the log of writes among them: what it copies doesn't grow with how many a
/// second there are, though a late output could still read any of the last second's.
#[test]
fn a_write_in_a_flood_copies_few_of_those_before_it() {
    let mut sim = Sim::new(set_of(&flood(), ""), MS(20), MS(3)).launched();
    let mut most = 0;
    for _ in 0..250 {
        sim.run_until(sim.now + MS(10));
        most = most.max(sim.stages.values().write_log_copied());
    }
    assert!(sim.stages.values().write_log_len() > 900);
    let marks = sim.stages.values().write_mark();
    assert!(marks > 1800, "{marks} writes");
    assert!(most <= 32, "{most} writes copied");
}
