//! Hits on one beat of a voice go in the order the clip editor draws their lanes: the track's
//! device events in chain order, then the clip's message lanes, top first (decided 2026-12-21).
//! What each hit draws rests on its own lane's hits, so the order leaves the draws alone.
use super::*;
use crate::edit::{self, LaneEdit, ProjectEdit};
use crate::model::*;
use rosc::{OscPacket, OscType};

const MS: fn(u64) -> Duration = Duration::from_millis;
const TRACK: TrackId = TrackId(1);
const OUTS: [TrackId; 2] = [TrackId(201), TrackId(202)];
const LISTS: [DeviceId; 2] = [DeviceId(91), DeviceId(90)];

fn row(list: usize) -> HitRef {
    HitRef::Event(EventRef {
        device: LISTS[list],
        key: EntryKey("t1".into()),
    })
}

fn message(index: usize) -> HitRef {
    HitRef::Message(MessageKey(format!("m{}", index + 1)))
}

/// A hit on `lane` at sixteenth `step`.
fn hit(lane: HitRef, step: u64, chance: u8) -> Event {
    Event {
        position: BeatTime(step * BeatTime::from_beats(1).unwrap().ticks() / 4),
        definition: lane,
        arguments: vec![],
        variables: Default::default(),
        chance: Chance::new(chance).unwrap(),
    }
}

/// One track on two outputs, the second 30 ms late, with two Triggers lists of one row each
/// (`/row0`, `/row1`) and a looping one-beat clip whose message lanes are `messages`.
fn project(messages: &[&str], events: Vec<Event>) -> Project {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    for (id, port) in OUTS.into_iter().zip(9000..) {
        p.outputs
            .push(Track::new_output(id, "Out", "127.0.0.1", port));
    }
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::Outputs(OUTS.to_vec());
    for (index, id) in LISTS.into_iter().enumerate() {
        let mut list = TriggersDevice::default();
        list.entries
            .push(TriggerRow::parse(list.fresh_key(), "", &format!("/row{index} 1")).unwrap());
        track
            .devices
            .push(Device::new(id, DeviceKind::Triggers(list)));
    }
    let beat = BeatTime::from_beats(1).unwrap();
    let mut clip = Clip::new(ClipId(1), "Clip", beat, LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = messages
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let key = MessageKey(format!("m{}", index + 1));
            Lane::Message(MessageLane::parse(key, text).unwrap())
        })
        .collect();
    clip.events = events;
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.validate().unwrap();
    p
}

struct Rig {
    start: Instant,
    clock: InternalClock,
    p: Planner,
}

impl Rig {
    fn new(project: Project) -> Self {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut p = Planner::new(project, MS(20)).unwrap();
        p.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
        Self { start, clock, p }
    }

    /// Dispatches everything due up to `ms`, and gives each output's sends in order.
    fn run(&mut self, ms: std::ops::RangeInclusive<u64>) -> [Vec<(String, Vec<OscType>)>; 2] {
        let mut sent = [vec![], vec![]];
        for ms in ms {
            let at = self.start + MS(ms);
            for event in self.p.plan(&self.clock, at) {
                if event.at > at {
                    continue;
                }
                self.p.consume(&event);
                if let PlannedAction::Send {
                    output,
                    packet: Some(OscPacket::Message(m)),
                    ..
                } = event.action
                {
                    let output = OUTS.iter().position(|id| *id == output).unwrap();
                    sent[output].push((m.addr, m.args));
                }
            }
        }
        sent
    }

    fn update(&mut self, ms: u64, project: Project) {
        self.p
            .update_project(project, &self.clock, self.start + MS(ms))
            .unwrap();
    }
}

fn addresses(sent: &[(String, Vec<OscType>)]) -> Vec<&str> {
    sent.iter().map(|(address, _)| address.as_str()).collect()
}

/// Four lanes hit on the clip's first beat, added bottom lane first.
fn stacked() -> Project {
    project(
        &["/a 1", "/b 1"],
        vec![
            hit(message(1), 0, 100),
            hit(message(0), 0, 100),
            hit(row(1), 0, 100),
            hit(row(0), 0, 100),
        ],
    )
}

fn late(project: &mut Project, output: usize, ms: f64) {
    project.outputs[output].delay_ms = ms;
}

#[test]
fn hits_on_one_beat_go_top_lane_first_on_every_output() {
    let mut set = stacked();
    late(&mut set, 1, 30.0);
    let mut rig = Rig::new(set);
    for output in rig.run(0..=100) {
        assert_eq!(addresses(&output), ["/row0", "/row1", "/a", "/b"]);
    }
}

#[test]
fn a_hit_whose_lane_has_gone_goes_last() {
    let mut set = stacked();
    let clip = set.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.insert(0, hit(message(7), 0, 100));
    let order = rebase::event_order(&set, TRACK, set.tracks[0].slots[0].clip.as_ref().unwrap());
    assert_eq!(order, [4, 3, 2, 1, 0]);
}

#[test]
fn a_lane_moved_while_the_clip_plays_moves_its_hits() {
    let mut set = stacked();
    late(&mut set, 1, 30.0);
    let mut rig = Rig::new(set.clone());
    rig.run(0..=100);
    let edit = ProjectEdit::EditLane {
        track: TRACK,
        slot: 0,
        edit: LaneEdit::Move { from: 1..2, to: 0 },
    };
    edit::apply(&mut set, edit).unwrap();
    rig.update(100, set.clone());
    for output in rig.run(101..=600) {
        assert_eq!(addresses(&output), ["/row0", "/row1", "/b", "/a"]);
    }
    // A device moved along the chain too.
    set.tracks[0].devices.reverse();
    rig.update(600, set);
    for output in rig.run(601..=1100) {
        assert_eq!(addresses(&output), ["/row1", "/row0", "/b", "/a"]);
    }
}

#[test]
fn a_lane_moved_between_one_outputs_sends_and_the_others_repeats_and_skips_nothing() {
    let mut set = stacked();
    late(&mut set, 1, 30.0);
    let mut rig = Rig::new(set.clone());
    let [first, second] = rig.run(0..=10);
    assert_eq!((first.len(), second.len()), (4, 0));
    let clip = set.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.reverse();
    rig.update(10, set);
    let [first, second] = rig.run(11..=100);
    assert_eq!(addresses(&first), [""; 0]);
    assert_eq!(addresses(&second), ["/row0", "/row1", "/b", "/a"]);
}

#[test]
fn a_beat_half_sent_when_its_lanes_move_never_repeats_a_hit() {
    let mut set = stacked();
    let mut rig = Rig::new(set.clone());
    // Two hits of the beat go on the first output, none on the second.
    for event in rig.p.plan(&rig.clock, rig.start).iter().take(2) {
        assert!(matches!(event.action, PlannedAction::Send { output, .. } if output == OUTS[0]));
        rig.p.consume(event);
    }
    set.tracks[0].devices.reverse();
    set.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .reverse();
    rig.update(1, set);
    // The rest of the first output's beat is over, as after any edit to the clip's hits. The
    // second's is whole, and so is each one's next.
    let moved = ["/row1", "/row0", "/b", "/a"];
    let [first, second] = rig.run(1..=600);
    assert_eq!(addresses(&first), moved);
    assert_eq!(addresses(&second), [moved, moved].concat());
}

#[test]
fn a_lane_moved_where_no_beat_is_shared_rebuilds_nothing() {
    let mut set = project(
        &["/a 1", "/b 1"],
        vec![hit(message(1), 0, 100), hit(message(0), 2, 100)],
    );
    let mut rig = Rig::new(set.clone());
    rig.run(0..=100);
    let before = (rig.p.voices[0].order.clone(), rig.p.deadlines.clone());
    set.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .reverse();
    rig.update(100, set);
    assert_eq!(
        before,
        (rig.p.voices[0].order.clone(), rig.p.deadlines.clone())
    );
}

/// Every lane's values in the order it sends them, with the lanes on one beat added in stored
/// order and in reverse. Stacked hits of one lane stay in the order they were added.
#[test]
fn draws_counts_and_chance_are_the_same_whatever_order_the_lanes_play_in() {
    let texts = [
        "/pick {pick(0..999)}",
        "/shuffle {shuffle(0..7)}",
        "/step {step(0..4)}",
        "/count {hit.n}",
        "/chance {pick(0..999)}",
    ];
    let lane_of = |lane: usize| {
        let chance = if lane == 4 { 50 } else { 100 };
        // Two hits stacked on the beat, then one more a half-beat on.
        [0, 0, 2].map(|step| hit(message(lane), step, chance))
    };
    let forwards: Vec<_> = (0..texts.len()).flat_map(lane_of).collect();
    let backwards: Vec<_> = (0..texts.len()).rev().flat_map(lane_of).collect();
    let run = |events: Vec<Event>, lane_order: bool| {
        let set = project(&texts, events);
        let mut rig = Rig::new(set);
        if !lane_order {
            // The order before the rule: by position, ties as added.
            let clip = rig.p.project.tracks[0].slots[0].clip.clone().unwrap();
            rig.p.voices[0]
                .order
                .sort_by_key(|&i| (clip.events[i].position, i));
        }
        rig.run(0..=3900)
    };
    let (sorted, added) = (run(backwards.clone(), true), run(backwards, false));
    assert_ne!(sorted, added, "the two orders differ on the wire");
    let in_order = run(forwards, true);
    for text in texts {
        let address = text.split(' ').next().unwrap();
        let of = |sent: &[Vec<(String, Vec<OscType>)>; 2]| {
            sent.clone()
                .map(|output| -> Vec<_> { output.into_iter().filter(|s| s.0 == address).collect() })
        };
        let values = of(&sorted);
        assert_eq!(values[0], values[1], "{address}: both outputs");
        assert_eq!(values, of(&added), "{address}: as before the rule");
        assert_eq!(values, of(&in_order), "{address}: however it was added");
        match address {
            "/chance" => assert!((1..24).contains(&values[0].len()), "{address}"),
            _ => assert_eq!(values[0].len(), 24, "{address}"),
        }
    }
}
