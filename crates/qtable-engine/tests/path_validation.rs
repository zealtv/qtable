use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::{file, model::*};
use std::fs;

const FORBIDDEN: [char; 9] = [' ', '#', '*', ',', '?', '[', ']', '{', '}'];

fn project() -> Project {
    let mut p = file::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v5-prefixes.ron"
    ))
    .unwrap();
    // A Probe on a track, a group, an output and Main stands in for what each strip's Volume was.
    for track in p
        .tracks
        .iter_mut()
        .chain(&mut p.outputs)
        .chain([&mut p.main])
    {
        *track = track.clone().with_probe();
    }
    let mut clip = Clip::new(
        ClipId(1),
        "Cue",
        BeatTime::from_beats(4).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    let play = OscAddress::Relative("/play".into());
    clip.events
        .push(p.hit(TrackId(1), BeatTime::ZERO, play, vec![]).unwrap());
    p.tracks
        .iter_mut()
        .find(|t| t.id == TrackId(1))
        .unwrap()
        .slots[0]
        .clip = Some(clip);
    p
}

/// The event the first lane of track 1's first clip plays.
fn first_lane(p: &Project) -> EventRef {
    p[TrackId(1)].slots[0].clip.as_ref().unwrap().lane_refs()[0].clone()
}

/// Retype that event's path in its definition, keeping it relative.
fn entry_path(p: &Project, path: String) -> DefinitionEdit {
    DefinitionEdit::SetEntryPath {
        key: first_lane(p).key,
        path: OscAddress::Relative(path),
    }
}

#[test]
fn every_forbidden_character_is_rejected_in_a_part_and_all_address_fields() {
    for character in FORBIDDEN.into_iter().chain(['/']) {
        let part = format!("a{character}b");
        assert!(validate_address_part(&part).is_err(), "{character:?}");
    }
    for character in FORBIDDEN {
        let invalid = format!("/a{character}b/child");
        assert!(Path::new(&invalid).is_err());
        assert!(validate_address(&invalid).is_err());
        let mut p = project();
        let original = p.clone();
        for id in [TrackId(1), TrackId(10), TrackId(201), p.main.id] {
            let error = edit::apply(
                &mut p,
                ProjectEdit::SetTrackPath {
                    track: id,
                    path: invalid.clone(),
                },
            )
            .unwrap_err()
            .to_string();
            assert!(error.contains("cannot contain"), "{error}");
            assert_eq!(p, original);
            let mut output = p.track(id).unwrap().probe().level_output.clone();
            output.address = invalid.clone();
            assert!(
                edit::apply(
                    &mut p,
                    ProjectEdit::SetParameterOutput {
                        target: qtable_engine::model::ParameterRef::probe_level(id),
                        output
                    }
                )
                .is_err()
            );
            assert_eq!(p, original);
        }
        for edit in [
            DefinitionEdit::AddEvent {
                path: OscAddress::Relative(invalid.clone()),
                name: String::new(),
            },
            entry_path(&p, invalid.clone()),
        ] {
            let device = first_lane(&p).device;
            let edit = ProjectEdit::edit_definition_of(&p, device, edit).unwrap();
            assert!(edit::apply(&mut p, edit).is_err());
        }
        // A hit can only play an event its track defines.
        let mut stray = p[TrackId(1)].slots[0].clip.as_ref().unwrap().events[0].clone();
        stray.definition.event_mut().unwrap().key = EntryKey("stray".into());
        assert!(
            edit::apply(
                &mut p,
                ProjectEdit::AddEvent {
                    track: TrackId(1),
                    slot: 0,
                    event: stray,
                    carried: None,
                }
            )
            .is_err()
        );
        assert_eq!(p, original);
    }

    for valid in ["/a/b", "/kick-1/volume_db", "/a//b"] {
        assert!(Path::new(valid).is_ok());
        assert!(validate_address(valid).is_ok());
    }
}

#[test]
fn a_set_holding_forbidden_characters_loads_round_trips_and_can_be_repaired_independently() {
    let path =
        std::env::temp_dir().join(format!("qtable-address-compat-{}.ron", std::process::id()));
    let fixture = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v5-prefixes.ron"
    ))
    .unwrap();
    // Braces are the exception: from 2026-12-10 a brace outside a Target Path is refused on
    // load (`path_variables::loading_refuses_a_brace_outside_the_target_path_and_says_where`),
    // since it would reach the wire as text.
    for character in FORBIDDEN.into_iter().filter(|c| !matches!(c, '{' | '}')) {
        let source = fixture
            .replace("/bop", &format!("/bo{character}p"))
            .replace("/kites", &format!("/ki{character}tes"))
            .replace("/show", &format!("/sho{character}w"));
        fs::write(&path, source).unwrap();
        let mut p = file::load(&path).unwrap();
        p[TrackId(1)].path = ron::from_str(&format!("\"/track{character}path\"")).unwrap();
        // A clip with a hit on `/pla?y` in its first lane, and an empty lane on `/empty?lane`.
        let play = OscAddress::Relative(format!("/pla{character}y"));
        let play = p.ensure_event(TrackId(1), play, &[]).unwrap();
        let empty = OscAddress::Absolute(format!("/empty{character}lane"));
        let empty = p.ensure_event(TrackId(1), empty, &[]).unwrap();
        let mut clip = Clip::new(ClipId(1), "Cue", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
        clip.events.push(Event {
            position: BeatTime::ZERO,
            definition: play.clone().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        });
        clip.lanes
            .push(Lane::Events(EventLane { definition: play }));
        clip.lanes
            .push(Lane::Events(EventLane { definition: empty }));
        p[TrackId(1)].slots[0].clip = Some(clip);
        assert!(p.validate().is_err());
        file::save(&path, &p).unwrap();
        assert_eq!(file::load(&path).unwrap(), p);
        let mut engine = Engine::new(p).unwrap();
        engine
            .execute(Command::Edit(ProjectEdit::SetTrackPath {
                track: TrackId(201),
                path: "/fixed".into(),
            }))
            .unwrap();
        engine
            .execute(Command::Edit(ProjectEdit::RenameTrack {
                track: TrackId(1),
                name: "Still editable".into(),
            }))
            .unwrap();
        let device = first_lane(engine.project()).device;
        let fixed = entry_path(engine.project(), "/fixed".into());
        engine
            .execute(Command::Edit(
                ProjectEdit::edit_definition_of(engine.project(), device, fixed).unwrap(),
            ))
            .unwrap();
        assert_eq!(engine.project()[TrackId(201)].path.as_str(), "/fixed");
    }
    fs::remove_file(path).unwrap();
}
