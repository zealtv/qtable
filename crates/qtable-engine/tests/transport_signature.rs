use qtable_engine::{
    edit::ProjectEdit,
    engine::{Command, Engine, Receipt},
    file,
    model::*,
};
use std::time::{Duration, Instant};

fn sig(n: u16, d: u16) -> TimeSignature {
    TimeSignature::new(n, d).unwrap()
}

fn wait(engine: &Engine, signature: TimeSignature) {
    let until = Instant::now() + Duration::from_secs(5);
    while engine.snapshot().time_signature != signature {
        assert!(
            Instant::now() < until,
            "scheduler did not take {signature:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn signature_changes_save_and_a_gesture_undo_and_redo_remeter_the_clock() {
    let mut engine = Engine::new(Project::default()).unwrap();
    let gesture = engine.gesture();
    for signature in [sig(3, 4), sig(7, 8)] {
        let context = engine
            .command_context(Receipt {
                received_at: Instant::now(),
                sequence: None,
            })
            .with_gesture(Some(gesture));
        engine
            .execute_with_context(Command::SetTimeSignature(signature), context)
            .unwrap();
    }
    wait(&engine, sig(7, 8));
    assert_eq!(engine.project().time_signature, sig(7, 8));
    let dir = std::env::temp_dir().join(format!("qtable-signature-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("set.ron");
    file::save(&path, engine.project()).unwrap();
    assert_eq!(file::load(&path).unwrap().time_signature, sig(7, 8));
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(
        engine.execute(Command::Undo).unwrap().history_step,
        Some("Set Time Signature")
    );
    wait(&engine, sig(4, 4));
    assert_eq!(engine.project().time_signature, sig(4, 4));
    assert!(!engine.can_undo(), "the drag is one step");
    engine.execute(Command::Redo).unwrap();
    wait(&engine, sig(7, 8));
    assert_eq!(engine.project().time_signature, sig(7, 8));
    engine.execute(Command::SetTempo(90.0)).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(
        engine.project().time_signature,
        sig(7, 8),
        "tempo undo carries the meter"
    );
}

#[test]
fn hand_signature_refuses_values_outside_the_live_range_atomically() {
    let mut engine = Engine::new(Project::default()).unwrap();
    for signature in [sig(100, 4), sig(4, 32)] {
        assert!(
            engine
                .execute(Command::SetTimeSignature(signature))
                .is_err()
        );
        assert_eq!(engine.project().time_signature, sig(4, 4));
        assert!(!engine.can_undo());
    }
}

#[test]
fn a_tempo_only_scene_after_a_hand_change_keeps_the_hand_signature_saved() {
    let mut a = Scene::new(SceneId(1), "Meter");
    a.time_signature = Some(sig(7, 8));
    let mut b = Scene::new(SceneId(2), "Tempo");
    b.tempo = Some(Tempo::new(90.0).unwrap());
    let mut engine = Engine::new(Project {
        scenes: vec![a, b],
        ..Project::default()
    })
    .unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    wait(&engine, sig(7, 8));
    engine.follow_transport();
    engine
        .execute(Command::SetTimeSignature(sig(3, 4)))
        .unwrap();
    wait(&engine, sig(3, 4));
    engine
        .execute(Command::LaunchScene { scene: SceneId(2) })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while engine.snapshot().tempo_bpm != 90.0 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
    }
    engine.follow_transport();
    assert_eq!(engine.project().time_signature, sig(3, 4));
    assert_eq!(engine.snapshot().time_signature, sig(3, 4));
    // Undo an unrelated edit after a scene has changed transport: keep both transport fields.
    engine
        .execute(Command::Edit(ProjectEdit::RenameScene {
            scene: SceneId(2),
            name: "Renamed".into(),
        }))
        .unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project().time_signature, sig(3, 4));
    assert_eq!(engine.project().tempo.bpm(), 90.0);
}

#[test]
fn undo_restores_a_file_signature_outside_the_hand_range_to_the_transport() {
    // Only a set file can hold these; the hand entry refuses them.
    for file_signature in [sig(7, 32), sig(120, 4)] {
        let mut engine = Engine::new(Project {
            time_signature: file_signature,
            ..Project::default()
        })
        .unwrap();
        engine
            .execute(Command::SetTimeSignature(sig(4, 4)))
            .unwrap();
        wait(&engine, sig(4, 4));
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project().time_signature, file_signature);
        wait(&engine, file_signature);
        engine.execute(Command::Redo).unwrap();
        wait(&engine, sig(4, 4));
    }
}
