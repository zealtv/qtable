//! A scene's tempo and time signature (format 22): stored, refused outside Live's scene
//! range, and taken into the set when the scene launches, without an undo step.
use std::time::{Duration, Instant};

use qtable_engine::edit::{ProjectEdit, apply};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::{Project, Scene, SceneId, Tempo, TimeSignature};

fn tempo(bpm: f64) -> Tempo {
    Tempo::new(bpm).unwrap()
}

fn signature(numerator: u16, denominator: u16) -> TimeSignature {
    TimeSignature::new(numerator, denominator).unwrap()
}

/// Scene A sets 120 and 4/4, B sets 90 and 7/8, C sets neither.
fn project() -> Project {
    let mut a = Scene::new(SceneId(1), "A");
    a.tempo = Some(tempo(120.0));
    a.time_signature = Some(signature(4, 4));
    let mut b = Scene::new(SceneId(2), "B");
    b.tempo = Some(tempo(90.0));
    b.time_signature = Some(signature(7, 8));
    Project {
        scenes: vec![a, b, Scene::new(SceneId(3), "C")],
        ..Project::default()
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-scene-tempo-{}-{name}.ron",
        std::process::id()
    ))
}

#[test]
fn scene_tempo_and_signature_round_trip_and_are_left_out_when_unset() {
    let project = project();
    let path = scratch("round-trip");
    file::save(&path, &project).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let loaded = file::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(loaded.scenes, project.scenes);
    assert!(text.contains("version: 24,"), "{text}");
    assert!(text.contains("tempo: (90.0),"), "{text}");
    assert!(
        text.contains("time_signature: (\n                    numerator: 7,"),
        "{text}"
    );
    // Scene C writes neither field: only the project's own tempo and signature, and A's and
    // B's, are in the file.
    assert_eq!(text.matches("tempo:").count(), 3, "{text}");
    assert_eq!(text.matches("time_signature:").count(), 3, "{text}");
}

#[test]
fn a_set_with_a_scene_outside_lives_range_is_refused() {
    let project = project();
    let path = scratch("refused");
    file::save(&path, &project).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let seven_eight = "numerator: 7,\n                    denominator: 8,";
    assert!(text.contains(seven_eight), "{text}");
    for (wrong, expected) in [
        (
            "numerator: 7,\n                    denominator: 32,",
            "denominator of 1, 2, 4, 8 or 16",
        ),
        (
            "numerator: 100,\n                    denominator: 8,",
            "numerator of 1 to 99",
        ),
        (
            "numerator: 0,\n                    denominator: 8,",
            "numerator must be positive",
        ),
    ] {
        std::fs::write(&path, text.replace(seven_eight, wrong)).unwrap();
        let error = file::load(&path).unwrap_err().to_string();
        assert!(error.contains(expected), "{wrong}: {error}");
    }
    for wrong in ["tempo: (0.0),", "tempo: (-90.0),"] {
        std::fs::write(&path, text.replace("tempo: (90.0),", wrong)).unwrap();
        let error = file::load(&path).unwrap_err().to_string();
        assert!(error.contains("tempo must be positive"), "{wrong}: {error}");
    }
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn the_scene_edits_set_and_clear_and_refuse_a_signature_outside_the_range() {
    let mut project = project();
    apply(
        &mut project,
        ProjectEdit::SetSceneTempo {
            scene: SceneId(3),
            tempo: Some(tempo(1200.0)),
        },
    )
    .unwrap();
    apply(
        &mut project,
        ProjectEdit::SetSceneTimeSignature {
            scene: SceneId(3),
            time_signature: Some(signature(99, 16)),
        },
    )
    .unwrap();
    assert_eq!(project.scenes[2].tempo, Some(tempo(1200.0)));
    assert_eq!(project.scenes[2].time_signature, Some(signature(99, 16)));
    apply(
        &mut project,
        ProjectEdit::SetSceneTempo {
            scene: SceneId(1),
            tempo: None,
        },
    )
    .unwrap();
    assert_eq!(project.scenes[0].tempo, None);
    let before = project.clone();
    for refused in [signature(7, 32), signature(100, 4)] {
        assert!(
            apply(
                &mut project,
                ProjectEdit::SetSceneTimeSignature {
                    scene: SceneId(2),
                    time_signature: Some(refused),
                },
            )
            .is_err()
        );
    }
    assert!(
        apply(
            &mut project,
            ProjectEdit::SetSceneTempo {
                scene: SceneId(9),
                tempo: None,
            },
        )
        .is_err()
    );
    assert_eq!(project, before);
}

/// Wait for the engine to take what a scene launch set.
fn follow(engine: &mut Engine) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !engine.follow_transport() {
        assert!(Instant::now() < deadline, "the scene's change never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_launch_sets_the_saved_tempo_and_signature_without_an_undo_step() {
    let mut engine = Engine::new(project()).unwrap();
    // The scenes hold no clips, so the transport stays stopped and takes B's change at once.
    engine
        .execute(Command::LaunchScene { scene: SceneId(2) })
        .unwrap();
    follow(&mut engine);
    assert_eq!(engine.project().tempo, tempo(90.0));
    assert_eq!(engine.project().time_signature, signature(7, 8));
    assert!(!engine.can_undo(), "a scene launch is no edit");
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.tempo_bpm, 90.0);
    assert_eq!(snapshot.time_signature, signature(7, 8));

    // Undoing an edit made before the launch leaves the transport's tempo and signature.
    engine
        .execute(Command::Edit(ProjectEdit::RenameScene {
            scene: SceneId(3),
            name: "renamed".into(),
        }))
        .unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    follow(&mut engine);
    assert_eq!(engine.project().tempo, tempo(120.0));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project().scenes[2].name, "C");
    assert_eq!(engine.project().tempo, tempo(120.0));
    assert_eq!(engine.project().time_signature, signature(4, 4));

    // A tempo set by hand is an undo step, and its undo goes back to the scene's tempo.
    engine.execute(Command::SetTempo(100.0)).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project().tempo, tempo(120.0));
    let deadline = Instant::now() + Duration::from_secs(5);
    while engine.snapshot().tempo_bpm != 120.0 {
        assert!(Instant::now() < deadline, "the transport stayed at 100");
        std::thread::sleep(Duration::from_millis(5));
    }

    // A scene that sets neither leaves them.
    engine
        .execute(Command::LaunchScene { scene: SceneId(3) })
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert!(!engine.follow_transport());
    assert_eq!(engine.project().tempo, tempo(120.0));
}
