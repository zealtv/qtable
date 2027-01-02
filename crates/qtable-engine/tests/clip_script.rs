//! A clip's script is its text, kept word for word beside its hits and lanes: every edit that copies or
//! moves the clip, or changes something else in it, keeps the text, and a new clip has none (decided
//! 2027-01-01). Nothing plays it here. Its file is tested with the file formats.
use qtable_engine::edit::{
    CaptureDestination, EditReport, EnvelopeEdit, LaneEdit, PastedClip, ProjectEdit, apply,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const SURFACE: DeviceId = DeviceId(1);
/// Rows with a mistake in them, blank lines, a tab, quotes and an end with no line break: what an edit
/// that tidied a text would change.
const TEXT: &str = "-- \"hats\" \\ caf\u{e9}\n\n\tx.x. qq /hat {surface.gain}  \r\nlua";

/// Two tracks of three slots, the first with a clip of a bar that holds a hit, an envelope's Surface
/// and `TEXT`, and nothing in the rest.
fn project() -> Project {
    let mut p = Project {
        scenes: (1..=3).map(|n| Scene::new(SceneId(n), "Scene")).collect(),
        ..Project::default()
    };
    let mut track = Track::new(ONE, "One", 3);
    track
        .first_surface_mut_or_insert(&mut p.definitions, || SURFACE)
        .into_definition()
        .parameters
        .push(ParameterDef {
            key: EntryKey("gain".into()),
            name: "Gain".into(),
            path: OscAddress::Relative("/gain".into()),
            fields: vec![FieldDef::new(FieldKey("v".into()), FieldType::Float, true)],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
    let mut clip = Clip::new(ClipId(1), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), "/go 1").unwrap(),
    ));
    clip.events.push(hit(0));
    track.slots[0].clip = Some(clip);
    p.tracks = vec![track, Track::new(TWO, "Two", 3)];
    p.seed_values();
    write(&mut p, TEXT).unwrap();
    p
}

fn hit(at: u64) -> Event {
    Event {
        position: BeatTime(at),
        definition: HitRef::Message(MessageKey("m1".into())),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

fn write(p: &mut Project, script: &str) -> Result<EditReport, ModelError> {
    let (track, slot, script) = (ONE, 0, script.into());
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    };
    apply(p, edit)
}

fn script(p: &Project, track: TrackId, slot: usize) -> Option<&str> {
    Some(&p.clip(track, slot)?.script)
}

/// Apply `edit` to a fresh set; then the slots listed hold the text, and no other slot does.
fn keeps(edit: ProjectEdit, wanted: &[(TrackId, usize)]) -> Project {
    let mut p = project();
    let what = format!("{edit:?}");
    apply(&mut p, edit).unwrap_or_else(|e| panic!("{what}: {e}"));
    let mut found = Vec::new();
    for track in &p.tracks {
        for slot in 0..track.slots.len() {
            match script(&p, track.id, slot) {
                Some(TEXT) => found.push((track.id, slot)),
                Some("") | None => {}
                Some(other) => panic!("{what}: {other:?}"),
            }
        }
    }
    assert_eq!(found, wanted, "{what}");
    p
}

#[test]
fn any_text_is_kept_word_for_word_and_empty_takes_it_away() {
    let mut p = project();
    assert_eq!(script(&p, ONE, 0), Some(TEXT));
    let clip = p.clip(ONE, 0).unwrap();
    assert_eq!((clip.events.len(), clip.lanes.len()), (1, 1), "beside it");
    for text in ["lua\nplay()", "python\nprint(1)", "qq qq", " \n", ""] {
        write(&mut p, text).unwrap();
        assert_eq!(script(&p, ONE, 0), Some(text));
        p.validate().unwrap();
    }
    let (track, slot, script) = (ONE, 1, "x /a".into());
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    };
    let before = p.clone();
    assert!(apply(&mut p, edit).is_err(), "an empty slot has none");
    assert_eq!(p, before);
}

#[test]
fn a_script_makes_a_looping_clip_of_one_bar_in_an_empty_slot() {
    let mut p = project();
    let make = |slot, script: &str| ProjectEdit::CreateScriptClip {
        track: ONE,
        slot,
        name: "Euclid".into(),
        script: script.into(),
    };
    for (slot, text) in [(1, "x... /kick"), (2, "lua\nplay()")] {
        apply(&mut p, make(slot, text)).unwrap();
        assert_eq!(script(&p, ONE, slot), Some(text));
        let clip = p.clip(ONE, slot).unwrap();
        assert_eq!(clip.name, "Euclid");
        assert_eq!(clip.length(), p.time_signature.bar_length());
        assert!(clip.looping, "it goes on past its one bar");
        assert!(clip.events.is_empty() && clip.lanes.is_empty());
        assert_eq!(clip.colour, p.track(ONE).unwrap().colour);
        p.validate().unwrap();
    }
    // Any other new clip still plays once.
    let (track, slot, length) = (TWO, 0, p.time_signature.bar_length());
    apply(
        &mut p,
        ProjectEdit::CreateClip {
            track,
            slot,
            length,
        },
    )
    .unwrap();
    assert!(!p.clip(TWO, 0).unwrap().looping);
    let before = p.clone();
    for slot in [0, 99] {
        assert!(apply(&mut p, make(slot, "x /a")).is_err(), "slot {slot}");
        assert_eq!(p, before);
    }
}

/// The set with a clip a user made in its second slot: a bar, Loop off, nothing in it.
fn with_new_clip() -> Project {
    let mut p = project();
    let (track, slot, length) = (ONE, 1, BeatTime(3840));
    let create = ProjectEdit::CreateClip {
        track,
        slot,
        length,
    };
    apply(&mut p, create).unwrap();
    p
}

fn apply_new(p: &mut Project, script: &str) -> bool {
    let (track, slot, script) = (ONE, 1, script.into());
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    };
    apply(p, edit).unwrap();
    p.clip(ONE, 1).unwrap().looping
}

fn set_loop(p: &mut Project, looping: bool) {
    let mut markers = p.clip(ONE, 1).unwrap().region();
    markers.looping = looping;
    let (track, slot) = (ONE, 1);
    let edit = ProjectEdit::SetClipMarkers {
        track,
        slot,
        markers,
    };
    apply(p, edit).unwrap();
}

#[test]
fn the_first_script_in_an_empty_clip_turns_loop_on_and_a_later_one_leaves_it() {
    let mut p = with_new_clip();
    assert!(apply_new(&mut p, "x... /kick"));
    set_loop(&mut p, false);
    assert!(!apply_new(&mut p, "x.x. /kick"), "switched off by hand");
    // Lua, or a text with a mistake in it, is a script too, as it is in a clip made from one.
    for text in ["lua\nplay()", "x... what"] {
        assert!(apply_new(&mut with_new_clip(), text), "{text:?}");
    }
}

#[test]
fn what_plays_nothing_leaves_loop_off_and_the_script_after_it_is_the_first() {
    let mut p = with_new_clip();
    for text in [" \n", "-- kick to come", "-- later\n-- much later", ""] {
        assert!(!apply_new(&mut p, text), "{text:?}");
    }
    apply_new(&mut p, "-- kick to come");
    assert!(apply_new(&mut p, "-- kick\nx... /kick"));
}

#[test]
fn a_clip_with_lanes_keeps_its_loop() {
    let gain = ArgumentRef {
        device: DeviceRef::Chain(SURFACE),
        parameter: ParameterKey("gain".into()),
        field: FieldKey("v".into()),
    };
    let (track, slot) = (ONE, 1);
    for edit in [
        ProjectEdit::EditLane {
            track,
            slot,
            edit: LaneEdit::AddMessage("/go 1".into()),
        },
        ProjectEdit::EditEnvelope {
            track,
            slot,
            edit: EnvelopeEdit::Add { target: gain },
        },
    ] {
        let mut p = with_new_clip();
        apply(&mut p, edit).unwrap();
        assert!(!apply_new(&mut p, "x... /kick"));
    }
}

#[test]
fn one_undo_takes_back_the_first_script_and_its_loop() {
    let mut engine = Engine::new(with_new_clip()).unwrap();
    let held = |engine: &Engine| {
        let clip = engine.project().clip(ONE, 1).unwrap();
        (clip.script.clone(), clip.looping)
    };
    let (track, slot, script) = (ONE, 1, "x... /kick".to_owned());
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    };
    engine.execute(Command::Edit(edit)).unwrap();
    let after = ("x... /kick".to_owned(), true);
    assert_eq!(held(&engine), after);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(held(&engine), (String::new(), false));
    engine.execute(Command::Redo).unwrap();
    assert_eq!(held(&engine), after);
}

#[test]
fn a_copied_or_duplicated_clip_has_the_text_too() {
    let clip = project().clip(ONE, 0).unwrap().clone();
    let pasted = |track, slot| PastedClip {
        track,
        slot,
        clip: clip.clone(),
        carried: vec![],
    };
    let to = |track, slot| ((ONE, 0), (track, slot));
    let cases = [
        (
            ProjectEdit::PasteClip {
                track: TWO,
                slot: 1,
                clip: Box::new(clip.clone()),
                carried: vec![],
            },
            vec![(ONE, 0), (TWO, 1)],
        ),
        (
            ProjectEdit::PasteClips {
                clips: vec![pasted(ONE, 2), pasted(TWO, 0)],
            },
            vec![(ONE, 0), (ONE, 2), (TWO, 0)],
        ),
        (
            ProjectEdit::DuplicateClip {
                track: ONE,
                slot: 0,
            },
            vec![(ONE, 0), (ONE, 1)],
        ),
        (
            ProjectEdit::DuplicateClips {
                clips: vec![(ONE, 0)],
                rows: 2,
            },
            vec![(ONE, 0), (ONE, 2)],
        ),
        (
            ProjectEdit::MoveClips {
                track: ONE,
                slots: vec![0],
                offset: 1,
                copy: true,
            },
            vec![(ONE, 0), (ONE, 1)],
        ),
        (
            ProjectEdit::MoveClipsAcross {
                moves: vec![to(TWO, 2)],
                copy: true,
            },
            vec![(ONE, 0), (TWO, 2)],
        ),
    ];
    for (edit, wanted) in cases {
        keeps(edit, &wanted);
    }
}

#[test]
fn a_moved_clip_takes_the_text_with_it() {
    for (edit, wanted) in [
        (
            ProjectEdit::MoveClip {
                from: (ONE, 0),
                to: (TWO, 0),
            },
            (TWO, 0),
        ),
        (
            ProjectEdit::MoveClips {
                track: ONE,
                slots: vec![0],
                offset: 2,
                copy: false,
            },
            (ONE, 2),
        ),
        (
            ProjectEdit::MoveClipsAcross {
                moves: vec![((ONE, 0), (TWO, 1))],
                copy: false,
            },
            (TWO, 1),
        ),
        (ProjectEdit::MoveScene { from: 0, to: 2 }, (ONE, 2)),
    ] {
        keeps(edit, &[wanted]);
    }
}

#[test]
fn a_pasted_tracks_clips_keep_their_text() {
    let p = project();
    let edit = ProjectEdit::PasteTracks {
        tracks: vec![p[ONE].clone()],
        definitions: p.definitions.clone(),
        before: None,
        group: None,
    };
    let mut p = project();
    apply(&mut p, edit).unwrap();
    let copies = p.tracks.iter().filter(|track| track.id != TWO);
    let texts: Vec<_> = copies.map(|t| script(&p, t.id, 0)).collect();
    assert_eq!(texts, [Some(TEXT), Some(TEXT)]);
}

/// What changes something else in the clip: its speed, what it is called, its loop, the hits typed or
/// recorded into it, its lanes, and a capture into it.
#[test]
fn an_edit_of_the_rest_of_the_clip_leaves_the_text() {
    let (track, slot) = (ONE, 0);
    let gain = ArgumentRef {
        device: DeviceRef::Chain(SURFACE),
        parameter: ParameterKey("gain".into()),
        field: FieldKey("v".into()),
    };
    let mut double = project().clip(ONE, 0).unwrap().region();
    double.loop_end = BeatTime(1920);
    for edit in [
        ProjectEdit::ChangeClipSpeed {
            track,
            slot,
            change: SpeedChange::Double,
        },
        ProjectEdit::ChangeClipSpeed {
            track,
            slot,
            change: SpeedChange::Half,
        },
        ProjectEdit::RenameClip {
            track,
            slot,
            name: "Other".into(),
        },
        ProjectEdit::SetClipMarkers {
            track,
            slot,
            markers: double,
        },
        ProjectEdit::AddEvent {
            track,
            slot,
            event: hit(960),
            carried: None,
        },
        ProjectEdit::EditLane {
            track,
            slot,
            edit: LaneEdit::SetMessage {
                lane: MessageKey("m1".into()),
                text: "/went 2".into(),
            },
        },
        ProjectEdit::CaptureToClip {
            track,
            values: vec![(gain.clone(), 0.5)],
            destination: CaptureDestination::Clip { slot },
        },
    ] {
        let p = keeps(edit, &[(ONE, 0)]);
        assert_ne!(p, project(), "the edit did something");
    }
    // Taking its Surface away takes the lanes and hits that play it, and no words.
    let devices = vec![SURFACE];
    keeps(ProjectEdit::RemoveDevices { devices }, &[(ONE, 0)]);
}

#[test]
fn a_new_clip_has_no_script() {
    let gain = ArgumentRef {
        device: DeviceRef::Chain(SURFACE),
        parameter: ParameterKey("gain".into()),
        field: FieldKey("v".into()),
    };
    let (track, slot, length) = (ONE, 1, BeatTime(3840));
    for edit in [
        ProjectEdit::CreateClip {
            track,
            slot,
            length,
        },
        ProjectEdit::CaptureToClip {
            track,
            values: vec![(gain, 0.5)],
            destination: CaptureDestination::NewClip { from: Some(slot) },
        },
    ] {
        let p = keeps(edit, &[(ONE, 0)]);
        assert_eq!(script(&p, ONE, 1), Some(""));
    }
}

#[test]
fn undo_and_redo_give_each_text_back() {
    let mut engine = Engine::new(project()).unwrap();
    let text = |engine: &Engine| script(engine.project(), ONE, 0).map(str::to_owned);
    let set = |script: &str| {
        let (track, slot, script) = (ONE, 0, script.into());
        Command::Edit(ProjectEdit::SetClipScript {
            track,
            slot,
            script,
        })
    };
    engine.execute(set("lua\nplay()")).unwrap();
    engine.execute(set("")).unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::DeleteClip {
            track: ONE,
            slot: 0,
        }))
        .unwrap();
    for wanted in [Some(""), Some("lua\nplay()"), Some(TEXT)] {
        engine.execute(Command::Undo).unwrap();
        assert_eq!(text(&engine).as_deref(), wanted);
    }
    for wanted in [Some("lua\nplay()"), Some(""), None] {
        engine.execute(Command::Redo).unwrap();
        assert_eq!(text(&engine).as_deref(), wanted);
    }
}
