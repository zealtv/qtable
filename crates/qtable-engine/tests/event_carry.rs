//! A clip moved or pasted to another track brings what it plays. A Surface's events travel with
//! their definition and are adopted there; an event a device answers for itself has none to
//! adopt, so its kind says what its lane becomes on a track without the device, and by default
//! the lane and its hits go, counted in the edit's report (decided 2026-12-15). The test-only
//! Probe, with `ping` on, answers one such event, Ping, and keeps the default.
use qtable_engine::{
    edit::{self, Carried, EditReport, ProjectEdit},
    model::*,
};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const TARGET: DeviceId = DeviceId(1);

fn beats(n: u64) -> BeatTime {
    BeatTime::from_beats(n).unwrap()
}

fn ping() -> EventRef {
    EventRef::probe_ping(ONE)
}

fn probe(track: TrackId) -> Device {
    Device::new(
        probe_id(track),
        DeviceKind::Probe(ProbeDevice {
            ping: true,
            ..ProbeDevice::default()
        }),
    )
}

fn hit(position: u64, reference: &EventRef, arguments: Vec<OscArgument>) -> Event {
    Event {
        position: beats(position),
        definition: reference.clone().into(),
        arguments,
        variables: Default::default(),
        chance: Default::default(),
    }
}

fn scene(id: u64) -> Scene {
    Scene {
        id: SceneId(id),
        name: format!("S{id}"),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    }
}

/// Track 1 holds a Surface with one event, `/cue` (i), then a Probe answering Ping, and a clip in
/// slot 0 with one Surface hit and three Ping hits. Track 2 has an empty chain. Two scenes.
fn project() -> (Project, EventRef) {
    let mut definitions = Definitions::default();
    let mut one = Track::new(ONE, "One", 2);
    let cue = one.add_event(
        &mut definitions,
        EventDef {
            key: EntryKey(String::new()),
            name: String::new(),
            path: OscAddress::Relative("/cue".into()),
            description: String::new(),
            fields: vec![FieldDef::new(FieldKey("f1".into()), FieldType::Int, false)],
            trigger_encoding: TriggerEncoding::Bare,
            source: None,
        },
        || TARGET,
    );
    one.devices.push(probe(ONE));
    let mut clip = Clip::new(ClipId(1), "Clip", beats(4), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = vec![
        hit(0, &cue, vec![OscArgument::Int(7)]),
        hit(1, &ping(), vec![]),
        hit(2, &ping(), vec![]),
        hit(3, &ping(), vec![]),
    ];
    one.slots[0].clip = Some(clip);
    let project = Project {
        tracks: vec![one, Track::new(TWO, "Two", 2)],
        scenes: vec![scene(1), scene(2)],
        definitions,
        ..Project::default()
    };
    project.validate().unwrap();
    (project, cue)
}

fn apply(project: &mut Project, edit: ProjectEdit) -> EditReport {
    edit::apply(project, edit).unwrap()
}

fn plays(clip: &Clip, reference: &EventRef) -> (bool, usize) {
    (
        clip.lane_refs().contains(reference),
        clip.events
            .iter()
            .filter(|e| e.definition.event() == Some(reference))
            .count(),
    )
}

#[test]
fn a_probe_clip_moved_to_a_track_without_the_probe_drops_its_lane_and_hits_and_counts_them() {
    let (mut p, _) = project();
    let report = apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (ONE, 0),
            to: (TWO, 1),
        },
    );
    assert_eq!(
        (
            report.removed_lanes,
            report.removed_hits,
            report.removed_in_clips
        ),
        (1, 3, 1)
    );
    let moved = p.clip(TWO, 1).unwrap();
    assert_eq!(plays(moved, &ping()), (false, 0));
    // The Surface's event came along, adopted into a Surface on the new track, with its hit.
    assert_eq!(report.adopted_lanes, 1);
    assert_eq!(moved.events.len(), 1);
    assert_eq!(moved.events[0].arguments, [OscArgument::Int(7)]);
    let adopted = moved.events[0].definition.event().unwrap();
    let (device, _) = p
        .track(TWO)
        .unwrap()
        .event_def(&p.definitions, adopted)
        .unwrap();
    assert!(device.is_surface());
    assert!(p.clip(ONE, 0).is_none());
    p.validate().unwrap();
}

#[test]
fn a_pasted_copy_drops_the_lane_too_and_the_source_keeps_it() {
    let (mut p, _) = project();
    let track = p.track(ONE).unwrap();
    let clip = track.clip(0).unwrap().clone();
    let carried = Carried::from_clip(&p.definitions, track, &clip);
    assert!(carried.iter().any(|c| matches!(
        c,
        Carried::Own { from, carry: EventCarry::Drop, .. } if *from == ping()
    )));
    let report = apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: TWO,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    );
    assert_eq!((report.removed_lanes, report.removed_hits), (1, 3));
    assert_eq!(plays(p.clip(TWO, 0).unwrap(), &ping()), (false, 0));
    assert_eq!(plays(p.clip(ONE, 0).unwrap(), &ping()), (true, 3));
    p.validate().unwrap();
}

#[test]
fn on_a_track_whose_probe_answers_it_the_lane_and_its_hits_stay() {
    let (mut p, _) = project();
    // Another slot of the same track: the Probe is there, so nothing goes.
    let report = apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (ONE, 0),
            to: (ONE, 1),
        },
    );
    assert_eq!(report, EditReport::default());
    assert_eq!(plays(p.clip(ONE, 1).unwrap(), &ping()), (true, 3));
    // A hit added by an edit lands on its own track's Probe event.
    let report = apply(
        &mut p,
        ProjectEdit::AddEvent {
            track: ONE,
            slot: 1,
            event: hit(0, &ping(), vec![]),
            carried: None,
        },
    );
    assert_eq!(report, EditReport::default());
    assert_eq!(plays(p.clip(ONE, 1).unwrap(), &ping()), (true, 4));
    p.validate().unwrap();
}

#[test]
fn a_carried_probe_event_is_not_taken_for_a_surface_entry_under_the_same_ids() {
    let (source, _) = project();
    let track = source.track(ONE).unwrap();
    let clip = track.clip(0).unwrap().clone();
    let carried = Carried::from_clip(&source.definitions, track, &clip);
    // Another set, where the Probe's device id names a Surface holding an entry under Ping's key
    // and path: ids repeat across sets, so the ref resolves there to another kind's event.
    let mut definitions = Definitions::default();
    let mut other = Track::new(ONE, "Other", 1);
    let reference = other.add_event(
        &mut definitions,
        EventDef {
            key: EntryKey(String::new()),
            name: String::new(),
            path: OscAddress::Relative("/ping".into()),
            description: String::new(),
            fields: vec![FieldDef::new(FieldKey("f1".into()), FieldType::Int, false)],
            trigger_encoding: TriggerEncoding::Bare,
            source: None,
        },
        || probe_id(ONE),
    );
    assert_eq!(reference, ping(), "the Target entry answers Ping's ref");
    let mut target = Project {
        tracks: vec![other],
        scenes: vec![scene(1)],
        definitions,
        ..Project::default()
    };
    target.validate().unwrap();
    let report = apply(
        &mut target,
        ProjectEdit::PasteClip {
            track: ONE,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    );
    assert_eq!((report.removed_lanes, report.removed_hits), (1, 3));
    let pasted = target.clip(ONE, 0).unwrap();
    assert_eq!(plays(pasted, &ping()), (false, 0));
    target.validate().unwrap();
    source.validate().unwrap();
}

/// A Probe on `track` that holds one event of its own, `cue`, sending `/cue` with `argument` and
/// `trigger`.
fn holding_cue(track: TrackId, argument: Option<i32>, trigger: TriggerEncoding) -> Device {
    let mut device = probe(track);
    let DeviceKind::Probe(probe) = &mut device.kind else {
        unreachable!()
    };
    probe.ping = false;
    probe.events = vec![ProbeEvent {
        trigger,
        ..ProbeEvent::new(
            "cue",
            OscAddress::Relative("/cue".into()),
            argument.into_iter().map(OscArgument::Int).collect(),
        )
    }];
    device
}

#[test]
fn a_carried_own_event_stays_only_where_its_ref_answers_with_the_same_message() {
    // An owner that holds the whole message can answer one ref and path with other values: ids
    // and keys repeat across sets, so a pasted clip whose Probe there answers `cue` with `/cue 2`
    // must not keep hits that, on its own track, sent `/cue 1`.
    let cue = EventRef {
        device: probe_id(ONE),
        key: EntryKey("cue".into()),
    };
    let set = |device: Device| {
        let mut track = Track::new(ONE, "One", 1);
        track.devices.push(device);
        Project {
            tracks: vec![track],
            scenes: vec![scene(1)],
            ..Project::default()
        }
    };
    let mut source = set(holding_cue(ONE, Some(1), TriggerEncoding::Bare));
    let mut clip = Clip::new(ClipId(1), "Clip", beats(4), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = vec![hit(0, &cue, vec![]), hit(1, &cue, vec![])];
    source.tracks[0].slots[0].clip = Some(clip.clone());
    source.validate().unwrap();
    let carried = Carried::from_clip(&source.definitions, &source.tracks[0], &clip);

    for (argument, trigger, stays) in [
        (Some(1), TriggerEncoding::Bare, true),
        (Some(2), TriggerEncoding::Bare, false),
        (None, TriggerEncoding::Bare, false),
        (None, TriggerEncoding::Impulse, false),
    ] {
        let mut other = set(holding_cue(ONE, argument, trigger));
        other.validate().unwrap();
        let report = apply(
            &mut other,
            ProjectEdit::PasteClip {
                track: ONE,
                slot: 0,
                clip: Box::new(clip.clone()),
                carried: carried.clone(),
            },
        );
        let case = format!("{argument:?} {trigger:?}");
        if stays {
            assert_eq!(report, EditReport::default(), "{case}");
            assert_eq!(
                plays(other.clip(ONE, 0).unwrap(), &cue),
                (true, 2),
                "{case}"
            );
        } else {
            assert_eq!(
                (report.removed_lanes, report.removed_hits),
                (1, 2),
                "{case}"
            );
            assert_eq!(
                plays(other.clip(ONE, 0).unwrap(), &cue),
                (false, 0),
                "{case}"
            );
        }
        other.validate().unwrap();
    }
}
