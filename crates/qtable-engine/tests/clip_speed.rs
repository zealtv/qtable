//! Half Speed and Double Speed as one edit of a clip: its report, its refusals in words, and its
//! step in the undo history. `model/clip_speed` tests what moves and how it rounds.
use qtable_engine::{
    edit::{self, EditReport, ProjectEdit},
    engine::{Command, Engine},
    model::{region::Region, *},
};

const TRACK: TrackId = TrackId(1);
const SURFACE: DeviceId = DeviceId(1);
const SHARED: DefinitionId = DefinitionId(1);

fn argument(parameter: &str, field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(SURFACE),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    }
}

fn parameter(key: &str, name: &str, fields: &[&str]) -> ParameterDef {
    let field = |key: &&str| FieldDef {
        range: Some([0.0, 1.0]),
        ..FieldDef::new(FieldKey((*key).into()), FieldType::Float, true)
    };
    ParameterDef {
        key: EntryKey(key.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields: fields.iter().map(field).collect(),
        send_mode: SendMode::Continuous,
        source: None,
    }
}

fn lane(target: ArgumentRef, points: Vec<Breakpoint>, region: Option<Region>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target,
        points,
        region,
    })
}

fn markers(end: u64) -> Region {
    Region {
        start: BeatTime(0),
        end: BeatTime(end),
        loop_start: BeatTime(0),
        loop_end: BeatTime(end),
        looping: true,
    }
}

/// A one-bar clip with two hits on a message lane, a pad's lane of whole places (`Place`) and an
/// Unlinked `Fade` of three beats.
fn set() -> Project {
    let mut p = Project {
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    let mut place = parameter("place", "Place", &["x", "y"]);
    place.fields[0].joint = Some(JointControl {
        lane: JointLane::One,
        ..JointControl::new(JointKind::Xy, 2)
    });
    p.definitions.add(DefinitionData {
        parameters: vec![place, parameter("fade", "Fade", &["value"])],
        ..DefinitionData::new(SHARED, "Room")
    });
    let mut instance = SurfaceDevice::new(SHARED);
    instance.values.seed_all(p.definitions.get(SHARED).unwrap());
    let mut track = Track::new(TRACK, "Track", 1);
    track
        .devices
        .push(Device::new_surface(SURFACE, "Room", instance));
    let mut clip = Clip::new(ClipId(1), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    let key = MessageKey("m1".into());
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]);
    clip.lanes = vec![
        Lane::Message(MessageLane {
            key: key.clone(),
            block: MessageBlock::parse("/go 1").unwrap(),
        }),
        lane(
            argument("place", "x"),
            vec![place(0, 0.0, 1.0), place(961, 1.0, 0.5).smooth()],
            None,
        ),
        lane(
            argument("fade", "value"),
            vec![
                Breakpoint::new(BeatTime(0), 0.0),
                Breakpoint::new(BeatTime(2880), 1.0),
            ],
            Some(markers(2880)),
        ),
    ];
    clip.events = [0, 1921]
        .map(|time| Event {
            position: BeatTime(time),
            definition: HitRef::Message(key.clone()),
            arguments: vec![],
            variables: Default::default(),
            chance: Chance::ALWAYS,
        })
        .into();
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.validate().unwrap();
    p
}

fn clip(p: &Project) -> &Clip {
    p.clip(TRACK, 0).unwrap()
}

fn clip_mut(p: &mut Project) -> &mut Clip {
    p.clip_mut(TRACK, 0).unwrap()
}

fn envelope(clip: &mut Clip, lane: usize) -> &mut AutomationEnvelope {
    match &mut clip.lanes[lane] {
        Lane::Envelope(envelope) => envelope,
        lane => panic!("{lane:?}"),
    }
}

fn change(change: SpeedChange) -> ProjectEdit {
    ProjectEdit::ChangeClipSpeed {
        track: TRACK,
        slot: 0,
        change,
    }
}

#[test]
fn each_press_is_one_named_step_that_undo_takes_back_exactly() {
    let before = set();
    let mut engine = Engine::new(before.clone()).unwrap();
    let press = |engine: &mut Engine, speed, name| {
        let report = engine.execute(Command::Edit(change(speed))).unwrap();
        assert_eq!(engine.undo_label(), Some(name));
        report
    };
    let report = press(&mut engine, SpeedChange::Double, "Double Speed");
    let rounded = EditReport {
        rounded_hits: 1,
        rounded_points: 1,
        ..EditReport::default()
    };
    assert_eq!(report, rounded);
    let double = engine.project().clone();
    assert_eq!(clip(&double).end, BeatTime(1920));
    assert_eq!(clip(&double).events[1].position, BeatTime(960));
    let fade = clip(&double).lanes[2].envelope().unwrap();
    assert_eq!(fade.region, Some(markers(1440)));
    assert_eq!(fade.points[1].time, BeatTime(1440));

    // Half Speed isn't the way back from a rounding; undo is.
    let report = press(&mut engine, SpeedChange::Half, "Half Speed");
    assert_eq!(report, EditReport::default());
    assert_ne!(clip(engine.project()), clip(&before));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &double);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    engine.execute(Command::Redo).unwrap();
    assert_eq!(engine.project(), &double);
}

#[test]
fn a_refusal_names_the_marker_or_the_lane_and_changes_nothing() {
    let refused = |spoil: &dyn Fn(&mut Clip), speed| {
        let mut p = set();
        spoil(clip_mut(&mut p));
        p.validate().unwrap();
        let before = p.clone();
        let said = edit::apply(&mut p, change(speed)).unwrap_err().0;
        assert_eq!(p, before);
        said
    };
    let double = |spoil: &dyn Fn(&mut Clip)| refused(spoil, SpeedChange::Double);
    assert_eq!(
        double(&|clip| clip.loop_end = BeatTime(3839)),
        "the clip's Loop End can't be halved exactly"
    );
    assert_eq!(
        double(&|clip| envelope(clip, 2).region = Some(markers(2881))),
        "the Fade envelope's End can't be halved exactly"
    );
    // A pad's one lane goes by the pad's name, as its header does.
    assert_eq!(
        double(&|clip| envelope(clip, 1).points[0].time = BeatTime(960)),
        "two points of the Place envelope would meet"
    );
    assert_eq!(
        refused(
            &|clip| clip.events[0].position = BeatTime(1 << 43),
            SpeedChange::Half
        ),
        "the clip would be too long"
    );
}

#[test]
fn an_empty_slot_or_an_unknown_track_is_refused() {
    let mut p = set();
    p.tracks[0].slots[0].clip = None;
    let said = edit::apply(&mut p, change(SpeedChange::Half)).unwrap_err();
    assert_eq!(said.0, "slot is empty");
    let elsewhere = ProjectEdit::ChangeClipSpeed {
        track: TrackId(99),
        slot: 0,
        change: SpeedChange::Half,
    };
    let said = edit::apply(&mut p, elsewhere).unwrap_err();
    assert_eq!(said.0, "unknown track");
}
