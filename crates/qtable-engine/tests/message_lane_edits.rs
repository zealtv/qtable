//! Editing clip-owned message lanes through the one command layer: typing, retyping, the
//! mixed lane list, whole-clip and lane copies, hits pasted without their lane, the edits that
//! walk Target refs, and one undo step per edit.
use qtable_engine::{
    edit::{
        self, Carried, DefinitionEdit, EditReport, LaneContent, LaneEdit, LaneKey,
        PointReplacement, ProjectEdit, TargetEdit,
    },
    engine::{Command, Engine},
    model::*,
};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);

fn key(k: &str) -> MessageKey {
    MessageKey(k.into())
}
fn bang(at: u64, k: &str) -> Event {
    Event {
        position: BeatTime(at),
        definition: HitRef::Message(key(k)),
        arguments: vec![],
        variables: Default::default(),
    }
}
fn lane(k: &str, text: &str) -> MessageLane {
    MessageLane::parse(key(k), text).unwrap()
}
fn message(k: &str, text: &str) -> Lane {
    Lane::Message(lane(k, text))
}
fn messages(clip: &Clip) -> Vec<(String, String)> {
    clip.lanes
        .iter()
        .filter_map(Lane::message)
        .map(|l| (l.key.0.clone(), l.text()))
        .collect()
}
fn bangs(clip: &Clip) -> Vec<(u64, String)> {
    clip.events
        .iter()
        .filter_map(|e| match &e.definition {
            HitRef::Message(k) => Some((e.position.ticks(), k.0.clone())),
            HitRef::Event(_) => None,
        })
        .collect()
}
fn clip(p: &Project, track: TrackId, slot: usize) -> &Clip {
    p.clip(track, slot).unwrap()
}
fn run(p: &mut Project, edit: ProjectEdit) -> Result<EditReport, ModelError> {
    edit::apply(p, edit)
}
fn on_lane(
    p: &mut Project,
    track: TrackId,
    slot: usize,
    edit: LaneEdit,
) -> Result<EditReport, ModelError> {
    run(p, ProjectEdit::EditLane { track, slot, edit })
}
/// A refused edit says why and changes nothing.
fn refused(p: &mut Project, edit: ProjectEdit, expected: &str) {
    let before = p.clone();
    let error = run(p, edit).unwrap_err().to_string();
    assert!(error.contains(expected), "{error}");
    assert_eq!(*p, before);
}

/// Track 1 holds a Target with `/cue`; track 2 holds no device. Track 1's slot 0 mixes a Target
/// lane with two message lanes, m1 relative and m2 absolute; slot 1 holds only a message lane.
fn project() -> Project {
    let mut p = Project::default();
    for at in p.scenes.len()..3 {
        run(
            &mut p,
            ProjectEdit::AddScene {
                at,
                name: format!("S{at}"),
            },
        )
        .unwrap();
    }
    p.tracks.push(Track::new(ONE, "Mixed", p.scenes.len()));
    p.tracks.push(Track::new(TWO, "Bare", p.scenes.len()));
    let cue = p
        .hit(
            ONE,
            BeatTime(0),
            OscAddress::Relative("/cue".into()),
            vec![OscArgument::Int(1)],
        )
        .unwrap();
    let mut mixed = Clip::new(ClipId(1), "Mixed", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    mixed.lanes = vec![
        Lane::Events(EventLane {
            definition: cue.definition.event().unwrap().clone(),
        }),
        message("m1", "/trig/gain 0 1 2000"),
        message("m2", "abs /bop/master 0.8"),
    ];
    mixed.events = vec![cue, bang(0, "m1"), bang(480, "m2"), bang(960, "m1")];
    let mut typed = Clip::new(ClipId(2), "", BeatTime(3840), LIVE_CLIP_PALETTE[1]).unwrap();
    typed.lanes = vec![message("m1", "/strobe true")];
    typed.events = vec![bang(0, "m1")];
    p.tracks[0].slots[0].clip = Some(mixed);
    p.tracks[0].slots[1].clip = Some(typed);
    p.seed_values();
    p.validate().unwrap();
    p
}

fn devices(p: &Project) -> Vec<usize> {
    p.tracks.iter().map(|t| t.devices.len()).collect()
}

// Typing and retyping.

#[test]
fn add_message_appends_a_lane_under_a_fresh_key_and_refuses_a_second_copy() {
    let mut p = project();
    on_lane(
        &mut p,
        ONE,
        0,
        LaneEdit::AddMessage("/say \"two words\" 3".into()),
    )
    .unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(c.lanes.len(), 4);
    assert_eq!(
        c.lanes[3],
        message("m3", "/say \"two words\" 3"),
        "appended, under the next key"
    );
    assert_eq!(c.events.len(), 4, "a typed lane holds no hit yet");
    for (text, expected) in [
        (
            "/trig/gain 0 1 2000",
            "another lane already holds that message",
        ),
        (
            "/trig/gain   0 1 2000 ",
            "another lane already holds that message",
        ),
        ("trig/gain 1", "A message starts with its address: /path"),
        ("/gain \"lfo sine", "the quote before lfo is never closed"),
        ("/gain -3000000000", "too small for an Int"),
    ] {
        refused(
            &mut p,
            ProjectEdit::EditLane {
                track: ONE,
                slot: 0,
                edit: LaneEdit::AddMessage(text.into()),
            },
            expected,
        );
    }
    // The same address with other values is another message.
    on_lane(
        &mut p,
        ONE,
        0,
        LaneEdit::AddMessage("/trig/gain 0 1 2000.0".into()),
    )
    .unwrap();
    assert_eq!(messages(clip(&p, ONE, 0))[3].0, "m4");
}

#[test]
fn set_message_retypes_in_place_and_every_hit_follows() {
    let mut p = project();
    let hits = clip(&p, ONE, 0).events.clone();
    on_lane(
        &mut p,
        ONE,
        0,
        LaneEdit::SetMessage {
            lane: key("m1"),
            text: "abs /trig/fade 0.5 c:2".into(),
        },
    )
    .unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(c.lanes[1], message("m1", "abs /trig/fade 0.5 c:2"));
    assert_eq!(c.events, hits, "no hit changes: they name the lane by key");
    let set = |lane: &str, text: &str| ProjectEdit::EditLane {
        track: ONE,
        slot: 0,
        edit: LaneEdit::SetMessage {
            lane: key(lane),
            text: text.into(),
        },
    };
    refused(
        &mut p,
        set("m1", "abs /bop/master 0.8"),
        "another lane already holds that message",
    );
    refused(&mut p, set("m9", "/cue"), "message lane not found");
    refused(
        &mut p,
        set("m1", "/say\"hi\""),
        "put a space before a quoted argument",
    );
    // Retyping a lane to its own message is no change, not a clash with itself.
    run(&mut p, set("m2", "abs /bop/master 0.80")).unwrap();
    assert_eq!(
        clip(&p, ONE, 0).lanes[2],
        message("m2", "abs /bop/master 0.8")
    );
}

#[test]
fn create_message_clip_makes_one_bar_with_loop_off_one_lane_and_one_hit() {
    let mut p = project();
    p.time_signature = TimeSignature::new(3, 4).unwrap();
    p.tracks[1].colour = LIVE_CLIP_PALETTE[5];
    let create = |track, slot, text: &str| ProjectEdit::CreateMessageClip {
        track,
        slot,
        text: text.into(),
    };
    run(&mut p, create(TWO, 2, "/trig/gain 0 1 2000")).unwrap();
    let c = clip(&p, TWO, 2);
    assert_eq!(c.name, "");
    assert!(!c.looping);
    assert_eq!((c.start, c.end), (BeatTime(0), BeatTime(3 * 960)));
    assert_eq!(c.colour, LIVE_CLIP_PALETTE[5]);
    assert_eq!(c.lanes, vec![message("m1", "/trig/gain 0 1 2000")]);
    assert_eq!(bangs(c), vec![(0, "m1".into())]);
    assert_eq!(c.events.len(), 1);
    assert!(p.tracks[1].devices.is_empty(), "no device is made for it");
    refused(
        &mut p,
        create(TWO, 2, "/cue"),
        "slot already contains a clip",
    );
    refused(
        &mut p,
        create(TWO, 1, "cue"),
        "A message starts with its address",
    );
    refused(&mut p, create(TWO, 9, "/cue"), "slot index out of range");
    assert!(p.clip(TWO, 1).is_none());
}

// The mixed lane list.

#[test]
fn removing_a_message_lane_takes_its_hits_only() {
    let mut p = project();
    let report = on_lane(&mut p, ONE, 0, LaneEdit::RemoveMany { lanes: vec![1] }).unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(
        messages(c),
        vec![("m2".into(), "abs /bop/master 0.8".into())]
    );
    assert_eq!(bangs(c), vec![(480, "m2".into())]);
    assert_eq!(c.lane_refs().len(), 1);
    assert_eq!(c.events.len(), 2, "the Target hit stays");
    assert_eq!(
        (
            report.removed_lanes,
            report.removed_hits,
            report.removed_in_clips
        ),
        (1, 2, 1)
    );
    // Every lane at once, message lanes among them.
    on_lane(&mut p, ONE, 0, LaneEdit::RemoveMany { lanes: vec![0, 1] }).unwrap();
    assert!(clip(&p, ONE, 0).lanes.is_empty() && clip(&p, ONE, 0).events.is_empty());
}

#[test]
fn moving_lanes_reorders_message_lanes_in_the_mixed_list() {
    let mut p = project();
    on_lane(&mut p, ONE, 0, LaneEdit::Move { from: 1..3, to: 0 }).unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(
        messages(c),
        vec![
            ("m1".into(), "/trig/gain 0 1 2000".into()),
            ("m2".into(), "abs /bop/master 0.8".into())
        ]
    );
    assert!(matches!(c.lanes[0], Lane::Message(_)) && matches!(c.lanes[2], Lane::Events(_)));
    assert_eq!(c.events, clip(&project(), ONE, 0).events);
}

#[test]
fn message_lanes_cannot_unlink() {
    let mut p = project();
    refused(
        &mut p,
        ProjectEdit::EditLane {
            track: ONE,
            slot: 0,
            edit: LaneEdit::SetRegion {
                lane: LaneKey::Message(key("m1")),
                region: None,
            },
        },
        "message lanes cannot unlink",
    );
}

// Whole clips.

#[test]
fn a_clip_with_message_lanes_survives_duplicate_move_and_paste_to_another_track_adopting_nothing() {
    let mut p = project();
    let source = clip(&p, ONE, 0).clone();
    run(
        &mut p,
        ProjectEdit::DuplicateClip {
            track: ONE,
            slot: 1,
        },
    )
    .unwrap();
    let copy = clip(&p, ONE, 2);
    assert_eq!((copy.lanes.clone(), copy.events.clone()), {
        let typed = clip(&p, ONE, 1);
        (typed.lanes.clone(), typed.events.clone())
    });

    // The message-only clip to a track with no device: nothing is adopted or added.
    let typed = clip(&p, ONE, 1).clone();
    let carried = Carried::from_clip(&p.definitions, &p.tracks[0], &typed);
    let report = run(
        &mut p,
        ProjectEdit::PasteClip {
            track: TWO,
            slot: 0,
            clip: Box::new(typed.clone()),
            carried,
        },
    )
    .unwrap();
    assert!(report.is_empty(), "{report:?}");
    assert_eq!(devices(&p), vec![1, 0]);
    assert_eq!(clip(&p, TWO, 0).lanes, typed.lanes);
    assert_eq!(clip(&p, TWO, 0).events, typed.events);

    // The mixed clip: its Target lane is adopted there, its message lanes travel as they are.
    let carried = Carried::from_clip(&p.definitions, &p.tracks[0], &source);
    let report = run(
        &mut p,
        ProjectEdit::PasteClip {
            track: TWO,
            slot: 1,
            clip: Box::new(source.clone()),
            carried,
        },
    )
    .unwrap();
    assert_eq!(report.adopted_lanes, 1, "only the Target lane");
    let pasted = clip(&p, TWO, 1);
    assert_eq!(messages(pasted), messages(&source));
    assert_eq!(bangs(pasted), bangs(&source));
    assert_eq!(
        pasted.lanes.iter().position(|l| l.message().is_some()),
        Some(1)
    );

    // Moved, it leaves the source slot and keeps its lanes and keys.
    run(
        &mut p,
        ProjectEdit::MoveClip {
            from: (ONE, 1),
            to: (TWO, 2),
        },
    )
    .unwrap();
    assert!(p.clip(ONE, 1).is_none());
    assert_eq!(clip(&p, TWO, 2).lanes, typed.lanes);
    assert_eq!(clip(&p, TWO, 2).events, typed.events);
    p.validate().unwrap();
}

#[test]
fn a_clip_with_message_lanes_pastes_into_another_set_adopting_nothing() {
    let p = project();
    let source = clip(&p, ONE, 1).clone();
    let carried = Carried::from_clip(&p.definitions, &p.tracks[0], &source);
    let mut other = Project::default();
    run(
        &mut other,
        ProjectEdit::AddScene {
            at: 0,
            name: "S".into(),
        },
    )
    .unwrap();
    other
        .tracks
        .push(Track::new(TrackId(7), "Elsewhere", other.scenes.len()));
    let report = run(
        &mut other,
        ProjectEdit::PasteClip {
            track: TrackId(7),
            slot: 0,
            clip: Box::new(source.clone()),
            carried,
        },
    )
    .unwrap();
    assert!(report.is_empty(), "{report:?}");
    assert!(other.tracks[0].devices.is_empty());
    assert!(other.definitions.iter().next().is_none());
    assert_eq!(clip(&other, TrackId(7), 0).lanes, source.lanes);
    assert_eq!(clip(&other, TrackId(7), 0).events, source.events);
}

#[test]
fn a_track_with_message_lanes_survives_duplicate_and_paste() {
    let mut p = project();
    let tracks = vec![p.tracks[0].clone()];
    let definitions = p
        .definitions
        .used_by(tracks.iter().flat_map(|t| &t.devices));
    run(
        &mut p,
        ProjectEdit::PasteTracks {
            tracks,
            definitions,
            before: None,
            group: None,
        },
    )
    .unwrap();
    let pasted = p.tracks.last().unwrap();
    assert_ne!(pasted.id, ONE);
    for slot in 0..2 {
        let (old, new) = (clip(&p, ONE, slot), clip(&p, pasted.id, slot));
        assert_eq!(messages(new), messages(old));
        assert_eq!(bangs(new), bangs(old));
        assert_eq!(new.lane_refs().len(), old.lane_refs().len());
        assert_eq!(new.lane_refs().is_empty(), slot == 1);
        if slot == 0 {
            assert_ne!(
                new.lane_refs(),
                old.lane_refs(),
                "Target refs renew; message keys don't"
            );
        }
    }
    p.validate().unwrap();
}

// Edits that walk Target refs leave message lanes alone.

#[test]
fn removing_every_device_keeps_message_lanes_and_hits() {
    let mut p = project();
    let all = p.tracks[0].devices.iter().map(|d| d.id).collect();
    let report = run(&mut p, ProjectEdit::RemoveDevices { devices: all }).unwrap();
    assert_eq!((report.removed_lanes, report.removed_hits), (1, 1));
    let c = clip(&p, ONE, 0);
    assert_eq!(messages(c), messages(clip(&project(), ONE, 0)));
    assert_eq!(bangs(c), bangs(clip(&project(), ONE, 0)));
    assert_eq!(c.lanes.len(), 2);
    assert_eq!(clip(&p, ONE, 1), clip(&project(), ONE, 1));
}

#[test]
fn a_target_lanes_set_path_keeps_message_lanes_in_place() {
    let mut p = project();
    // Another clip's lane on `/other` makes SetPath re-point rather than rename in place, which
    // rebuilds the clip's lane list.
    on_lane(&mut p, ONE, 1, LaneEdit::AddPath("/other".into())).unwrap();
    on_lane(
        &mut p,
        ONE,
        0,
        LaneEdit::SetPath {
            lane: 0,
            path: "/other".into(),
        },
    )
    .unwrap();
    let (before, c) = (project(), clip(&p, ONE, 0).clone());
    let old = clip(&before, ONE, 0);
    assert_ne!(
        c.lane_refs(),
        old.lane_refs(),
        "the Target lane was re-pointed"
    );
    assert_eq!(c.lanes.len(), 3);
    assert_eq!(c.lanes[1..], old.lanes[1..]);
    assert_eq!(bangs(&c), bangs(old));
}

#[test]
fn definition_and_target_edits_leave_message_hits_alone() {
    let mut p = project();
    let device = p.tracks[0].devices[0].id;
    let cue = clip(&p, ONE, 0).lane_refs()[0].key.clone();
    let definition = |p: &Project, edit| ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    // A new argument conforms every hit of the event, and no other.
    let edit = definition(
        &p,
        DefinitionEdit::AddField {
            entry: cue.clone(),
            value_type: FieldType::Float,
        },
    );
    run(&mut p, edit).unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(c.events[0].arguments.len(), 2);
    assert_eq!(bangs(c), bangs(clip(&project(), ONE, 0)));
    assert!(c.events[1..].iter().all(|e| e.arguments.is_empty()));
    // Narrowing a path variable unpins the Target's hits only.
    let target = |edit| ProjectEdit::EditTarget { device, edit };
    run(
        &mut p,
        target(TargetEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::range(0, 3),
        }),
    )
    .unwrap();
    let variable = p.tracks[0].devices[0].target().unwrap().variables[0]
        .key
        .clone();
    run(
        &mut p,
        target(TargetEdit::SetVariableValues {
            variable,
            values: VariableValues::range(0, 1),
        }),
    )
    .unwrap();
    // Removing the entry takes its lane and hits; the messages stay.
    let edit = definition(&p, DefinitionEdit::RemoveEntries { keys: vec![cue] });
    run(&mut p, edit).unwrap();
    let c = clip(&p, ONE, 0);
    assert_eq!(c.lanes.len(), 2);
    assert_eq!(bangs(c), bangs(clip(&project(), ONE, 0)));
    assert_eq!(c.events.len(), 3);
    p.validate().unwrap();
}

// Lanes pasted on their own.

fn copy_lanes(p: &Project, indices: &[usize], at: usize) -> LaneEdit {
    let source = clip(p, ONE, 0);
    let lanes: Vec<Lane> = indices.iter().map(|i| source.lanes[*i].clone()).collect();
    let hits = source
        .events
        .iter()
        .filter(|e| {
            lanes.iter().any(|l| match (l, &e.definition) {
                (Lane::Events(l), HitRef::Event(r)) => l.definition == *r,
                (Lane::Message(l), HitRef::Message(k)) => l.key == *k,
                _ => false,
            })
        })
        .cloned()
        .collect();
    LaneEdit::Paste {
        at,
        lanes,
        hits,
        carried: Carried::from_clip(&p.definitions, &p.tracks[0], source),
    }
}

#[test]
fn a_pasted_message_lane_merges_with_its_message_or_takes_a_fresh_key() {
    let mut p = project();
    // Slot 1 holds `/strobe true` as m1. m1 here pastes as another message, so it takes a fresh
    // key; m2 keeps its own.
    let report = {
        let edit = copy_lanes(&p, &[1, 2], 0);
        on_lane(&mut p, ONE, 1, edit)
    }
    .unwrap();
    assert!(report.is_empty(), "{report:?}");
    let c = clip(&p, ONE, 1);
    assert_eq!(
        messages(c),
        vec![
            ("m3".into(), "/trig/gain 0 1 2000".into()),
            ("m2".into(), "abs /bop/master 0.8".into()),
            ("m1".into(), "/strobe true".into()),
        ]
    );
    assert_eq!(
        bangs(c),
        vec![
            (0, "m1".into()),
            (0, "m3".into()),
            (480, "m2".into()),
            (960, "m3".into())
        ]
    );
    // Pasted again, both merge with the lanes holding their messages, whatever their keys: the
    // hits already there stay and identical copies go.
    let first = clip(&p, ONE, 1).clone();
    let report = {
        let edit = copy_lanes(&p, &[1, 2], 3);
        on_lane(&mut p, ONE, 1, edit)
    }
    .unwrap();
    assert_eq!(
        (
            report.removed_lanes,
            report.removed_hits,
            report.removed_in_clips
        ),
        (2, 3, 1)
    );
    assert_eq!(*clip(&p, ONE, 1), first);
    // On a track with no device, nothing is adopted.
    let before = devices(&p);
    run(
        &mut p,
        ProjectEdit::CreateClip {
            track: TWO,
            slot: 0,
            length: BeatTime(3840),
        },
    )
    .unwrap();
    let report = {
        let edit = copy_lanes(&p, &[2], 0);
        on_lane(&mut p, TWO, 0, edit)
    }
    .unwrap();
    assert!(report.is_empty());
    assert_eq!(devices(&p), before);
    assert_eq!(
        messages(clip(&p, TWO, 0)),
        vec![("m2".into(), "abs /bop/master 0.8".into())]
    );
    assert_eq!(bangs(clip(&p, TWO, 0)), vec![(480, "m2".into())]);
}

#[test]
fn a_pasted_message_hit_needs_its_lane_in_the_paste() {
    let mut p = project();
    // Slot 1 holds its own m1: a hit naming m1 must not land there beside a pasted m2, nor
    // beside a pasted Target lane.
    for indices in [&[2][..], &[0][..]] {
        let LaneEdit::Paste {
            at, lanes, carried, ..
        } = copy_lanes(&p, indices, 0)
        else {
            unreachable!()
        };
        refused(
            &mut p,
            ProjectEdit::EditLane {
                track: ONE,
                slot: 1,
                edit: LaneEdit::Paste {
                    at,
                    lanes,
                    hits: vec![bang(0, "m1")],
                    carried,
                },
            },
            "pasted hit has no copied lane",
        );
    }
}

// Hits pasted without their lane.

#[test]
fn a_hit_added_with_its_carried_lane_reuses_a_lane_with_its_message_or_adds_one() {
    let mut p = project();
    let source = clip(&p, ONE, 0).clone();
    let carried = |k: &str| {
        Some(Box::new(Carried::Message(
            source
                .lanes
                .iter()
                .filter_map(Lane::message)
                .find(|l| l.key == key(k))
                .unwrap()
                .clone(),
        )))
    };
    let add = |slot, event, carried| ProjectEdit::AddEvent {
        track: ONE,
        slot,
        event,
        carried,
    };
    // Slot 1's m1 holds another message: the hit gets a new lane, not that one.
    let report = run(&mut p, add(1, bang(240, "m1"), carried("m1"))).unwrap();
    assert!(report.is_empty());
    let c = clip(&p, ONE, 1);
    assert_eq!(
        messages(c),
        vec![
            ("m1".into(), "/strobe true".into()),
            ("m2".into(), "/trig/gain 0 1 2000".into())
        ]
    );
    assert_eq!(bangs(c), vec![(0, "m1".into()), (240, "m2".into())]);
    // Again: it reuses the lane now holding that message.
    run(&mut p, add(1, bang(720, "m1"), carried("m1"))).unwrap();
    assert_eq!(messages(clip(&p, ONE, 1)).len(), 2);
    assert_eq!(bangs(clip(&p, ONE, 1))[2], (720, "m2".into()));
    // Into its own clip, it finds its own lane.
    run(&mut p, add(0, bang(1920, "m2"), carried("m2"))).unwrap();
    assert_eq!(messages(clip(&p, ONE, 0)), messages(&source));
    // A hit and a carried lane that disagree, or an unknown key with none carried, are refused.
    refused(
        &mut p,
        add(1, bang(0, "m2"), carried("m1")),
        "doesn't play the carried message lane",
    );
    refused(&mut p, add(1, bang(0, "m7"), None), "missing message lane");
    // On another track, nothing is adopted.
    run(
        &mut p,
        ProjectEdit::CreateClip {
            track: TWO,
            slot: 0,
            length: BeatTime(3840),
        },
    )
    .unwrap();
    let report = run(
        &mut p,
        ProjectEdit::AddEvent {
            track: TWO,
            slot: 0,
            event: bang(0, "m2"),
            carried: carried("m2"),
        },
    )
    .unwrap();
    assert!(report.is_empty());
    assert!(p.tracks[1].devices.is_empty());
    assert_eq!(
        messages(clip(&p, TWO, 0)),
        vec![("m1".into(), "abs /bop/master 0.8".into())]
    );
    assert_eq!(bangs(clip(&p, TWO, 0)), vec![(0, "m1".into())]);
}

fn replace(
    range: std::ops::Range<u64>,
    lanes: Vec<(LaneKey, LaneContent)>,
    carried: Vec<Carried>,
) -> LaneEdit {
    LaneEdit::ReplaceRange {
        range: BeatTime(range.start)..BeatTime(range.end),
        lanes,
        point_policy: PointReplacement::KeepEdges,
        carried,
    }
}
fn hits(k: &str, at: &[u64]) -> (LaneKey, LaneContent) {
    (
        LaneKey::Message(key(k)),
        LaneContent::Hits(at.iter().map(|t| bang(*t, k)).collect()),
    )
}

#[test]
fn replace_range_writes_message_hits_on_the_lane_holding_their_message() {
    let mut p = project();
    let carried = Carried::from_clip(&p.definitions, &p.tracks[0], clip(&p, ONE, 0));
    // Within the clip, with no lane carried, the key is the clip's own: m1's hits in [0, 960)
    // are replaced and the one at 960 stays.
    on_lane(
        &mut p,
        ONE,
        0,
        replace(0..960, vec![hits("m1", &[120, 240])], vec![]),
    )
    .unwrap();
    assert_eq!(
        bangs(clip(&p, ONE, 0)),
        vec![
            (120, "m1".into()),
            (240, "m1".into()),
            (480, "m2".into()),
            (960, "m1".into())
        ]
    );
    // An empty write clears the range and keeps the lane.
    on_lane(
        &mut p,
        ONE,
        0,
        replace(0..3840, vec![hits("m1", &[])], vec![]),
    )
    .unwrap();
    assert_eq!(messages(clip(&p, ONE, 0)).len(), 2);
    assert_eq!(bangs(clip(&p, ONE, 0)), vec![(480, "m2".into())]);
    // Pasted into slot 1, whose m1 is another message: m1's hits land on a new lane, m2's on a
    // lane under a fresh key, and slot 1's own hits stay.
    on_lane(
        &mut p,
        ONE,
        1,
        replace(
            0..960,
            vec![hits("m1", &[0, 480]), hits("m2", &[240])],
            carried.clone(),
        ),
    )
    .unwrap();
    let c = clip(&p, ONE, 1);
    assert_eq!(
        messages(c),
        vec![
            ("m1".into(), "/strobe true".into()),
            ("m2".into(), "/trig/gain 0 1 2000".into()),
            ("m3".into(), "abs /bop/master 0.8".into()),
        ]
    );
    assert_eq!(
        bangs(c),
        vec![
            (0, "m1".into()),
            (0, "m2".into()),
            (240, "m3".into()),
            (480, "m2".into())
        ]
    );
    // Pasted again over the same range, each reuses its lane and replaces its own hits only.
    on_lane(
        &mut p,
        ONE,
        1,
        replace(0..960, vec![hits("m1", &[360])], carried.clone()),
    )
    .unwrap();
    let c = clip(&p, ONE, 1);
    assert_eq!(messages(c).len(), 3);
    assert_eq!(
        bangs(c),
        vec![(0, "m1".into()), (240, "m3".into()), (360, "m2".into())]
    );
    for (edit, expected) in [
        (
            replace(0..960, vec![hits("m9", &[0])], vec![]),
            "the clip has no such message lane, and none was carried",
        ),
        (
            replace(0..960, vec![hits("m1", &[960])], vec![]),
            "must match their lane and lie inside the range",
        ),
        (
            replace(
                0..960,
                vec![(
                    LaneKey::Message(key("m1")),
                    LaneContent::Hits(vec![bang(0, "m2")]),
                )],
                vec![],
            ),
            "must match their lane",
        ),
        (
            replace(0..960, vec![hits("m1", &[480, 0])], vec![]),
            "must be sorted",
        ),
        (
            replace(
                0..960,
                vec![(LaneKey::Message(key("m1")), LaneContent::Points(vec![]))],
                vec![],
            ),
            "must match the lane kind",
        ),
    ] {
        refused(
            &mut p,
            ProjectEdit::EditLane {
                track: ONE,
                slot: 1,
                edit,
            },
            expected,
        );
    }
    p.validate().unwrap();
}

#[test]
fn two_carried_keys_with_one_message_cannot_both_write_one_lane() {
    let mut p = project();
    let mut carried = Carried::from_clip(&p.definitions, &p.tracks[0], clip(&p, ONE, 0));
    // A second copied lane holding m1's message under another key, as two clips' copies might.
    carried.push(Carried::Message(lane("m5", "/trig/gain 0 1 2000")));
    refused(
        &mut p,
        ProjectEdit::EditLane {
            track: ONE,
            slot: 1,
            edit: replace(0..960, vec![hits("m1", &[0]), hits("m5", &[240])], carried),
        },
        "replacement names a lane more than once",
    );
}

// Undo.

#[test]
fn each_message_edit_is_one_undo_step_with_its_name() {
    let mut engine = Engine::new(project()).unwrap();
    let lane_edit = |slot, edit| ProjectEdit::EditLane {
        track: ONE,
        slot,
        edit,
    };
    let source = clip(engine.project(), ONE, 0).clone();
    let carried = Carried::from_clip(
        &engine.project().definitions,
        &engine.project().tracks[0],
        &source,
    );
    let steps = vec![
        (
            lane_edit(0, LaneEdit::AddMessage("/new 1".into())),
            "Add Message",
        ),
        (
            lane_edit(
                0,
                LaneEdit::SetMessage {
                    lane: key("m1"),
                    text: "/gain 0.5".into(),
                },
            ),
            "Edit Message",
        ),
        (
            ProjectEdit::CreateMessageClip {
                track: TWO,
                slot: 0,
                text: "/trig/gain 0 1 2000".into(),
            },
            "Create Clip",
        ),
        (
            lane_edit(0, LaneEdit::RemoveMany { lanes: vec![2] }),
            "Edit Lane",
        ),
        (
            lane_edit(1, copy_lanes(engine.project(), &[1, 2], 0)),
            "Edit Lane",
        ),
        (
            ProjectEdit::AddEvent {
                track: ONE,
                slot: 1,
                event: bang(0, "m2"),
                carried: Some(Box::new(Carried::Message(lane(
                    "m2",
                    "abs /bop/master 0.8",
                )))),
            },
            "Add Hit",
        ),
        (
            lane_edit(1, replace(0..960, vec![hits("m1", &[100])], carried)),
            "Edit Lane",
        ),
    ];
    for (edit, label) in steps {
        let before = engine.project().clone();
        engine.execute(Command::Edit(edit)).unwrap();
        let after = engine.project().clone();
        assert_ne!(after, before, "{label}");
        let report = engine.execute(Command::Undo).unwrap();
        assert_eq!(report.history_step, Some(label));
        assert_eq!(
            *engine.project(),
            before,
            "one undo takes back all of {label}"
        );
        engine.execute(Command::Redo).unwrap();
        assert_eq!(*engine.project(), after);
    }
}

#[test]
fn a_range_paste_adds_no_lane_for_a_copied_message_lane_without_hits() {
    let mut p = project();
    let carried = Carried::from_clip(&p.definitions, &p.tracks[0], clip(&p, ONE, 0));
    // A range copy names every lane it spans; only m1 holds a hit in it. Slot 1 holds neither
    // message, so m1's lands on a new lane and m2's, empty, adds none.
    on_lane(
        &mut p,
        ONE,
        1,
        replace(
            0..240,
            vec![hits("m1", &[120]), hits("m2", &[])],
            carried.clone(),
        ),
    )
    .unwrap();
    let c = clip(&p, ONE, 1);
    assert_eq!(
        messages(c),
        vec![
            ("m1".into(), "/strobe true".into()),
            ("m2".into(), "/trig/gain 0 1 2000".into()),
        ]
    );
    assert_eq!(bangs(c), vec![(0, "m1".into()), (120, "m2".into())]);
    // A copied lane without hits whose message the clip holds still clears its range there.
    on_lane(
        &mut p,
        ONE,
        1,
        replace(0..240, vec![hits("m1", &[]), hits("m2", &[])], carried),
    )
    .unwrap();
    let c = clip(&p, ONE, 1);
    assert_eq!(messages(c).len(), 2);
    assert_eq!(bangs(c), vec![(0, "m1".into())]);
    p.validate().unwrap();
}
