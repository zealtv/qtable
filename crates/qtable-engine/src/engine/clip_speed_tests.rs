//! Half and Double Speed on a clip that plays, through the engine: the press, its undo and its redo each keep
//! the clip's place, alone or as one step of several, and no other edit does.
use super::*;
use crate::edit::ProjectEdit;
use crate::model::*;

const T: TrackId = TrackId(1);
const BEAT: u64 = 960;

/// A looping 64-beat clip, playing, on a set with no output.
fn playing() -> Engine {
    let mut track = Track::new(T, "Clips", 1);
    track.route = Route::empty();
    let clip = Clip::new(ClipId(1), "Long", BeatTime(64 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    track.slots[0].clip = Some(clip);
    let project = Project {
        tracks: vec![track],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        global_quantisation: GlobalQuantisation::None,
        ..Project::default()
    };
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::LaunchClip { track: T, slot: 0 })
        .unwrap();
    let from = place(&engine);
    // Far enough in that the place kept differs from the place not kept.
    wait(&engine, |_, at| {
        at.zip(from.or(Some(0)))
            .is_some_and(|(at, from)| at > from + 3 * BEAT)
    });
    engine
}

fn place(engine: &Engine) -> Option<u64> {
    let snapshot = engine.snapshot();
    snapshot.clip_positions.first().map(|clip| clip.position.0)
}

fn wait(engine: &Engine, until: impl Fn(&Engine, Option<u64>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !until(engine, place(engine)) {
        assert!(Instant::now() < deadline, "at {:?}", place(engine));
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Run `change` and give the place before it, and the place soon after.
fn across(engine: &mut Engine, change: impl FnOnce(&mut Engine)) -> (f64, f64) {
    let before = place(engine).unwrap();
    change(engine);
    std::thread::sleep(Duration::from_millis(60));
    (before as f64, place(engine).unwrap() as f64)
}

/// `after` is `times` as far as `before`, but for the time the test takes, up to a beat.
fn scaled((before, after): (f64, f64), times: f64) {
    let on = after - before * times;
    assert!(
        (-2.0..2.0 * BEAT as f64).contains(&on),
        "{before} to {after}, not {times} times"
    );
}

fn press(change: SpeedChange) -> Command {
    Command::Edit(ProjectEdit::ChangeClipSpeed {
        track: T,
        slot: 0,
        change,
    })
}

fn joined(engine: &mut Engine, gesture: Gesture, command: Command) {
    let receipt = Receipt {
        received_at: Instant::now(),
        sequence: None,
    };
    let context = engine.command_context(receipt).with_gesture(Some(gesture));
    engine.execute_with_context(command, context).unwrap();
}

#[test]
fn a_press_its_undo_and_its_redo_each_keep_the_place() {
    let mut engine = playing();
    let half = across(&mut engine, |engine| {
        engine.execute(press(SpeedChange::Half)).unwrap();
    });
    scaled(half, 2.0);
    let undone = across(&mut engine, |engine| {
        engine.execute(Command::Undo).unwrap();
    });
    scaled(undone, 0.5);
    let redone = across(&mut engine, |engine| {
        engine.execute(Command::Redo).unwrap();
    });
    scaled(redone, 2.0);
    let undone = across(&mut engine, |engine| {
        engine.execute(Command::Undo).unwrap();
    });
    scaled(undone, 0.5);
}

#[test]
fn presses_joined_in_one_step_are_undone_together_in_place() {
    let mut engine = playing();
    let gesture = engine.gesture();
    let pressed = across(&mut engine, |engine| {
        for _ in 0..2 {
            joined(engine, gesture, press(SpeedChange::Half));
        }
    });
    scaled(pressed, 4.0);
    let undone = across(&mut engine, |engine| {
        engine.execute(Command::Undo).unwrap();
    });
    scaled(undone, 0.25);
    assert_eq!(
        engine.project().clip(T, 0).unwrap().end,
        BeatTime(64 * BEAT)
    );
}

/// Undoing a change of length counts the clip's beats on, as an undo always did, whatever else it undoes.
#[test]
fn a_step_that_holds_another_change_is_undone_as_before() {
    let mut engine = playing();
    let gesture = engine.gesture();
    let length = Command::Edit(ProjectEdit::SetClipLength {
        track: T,
        slot: 0,
        length: BeatTime(96 * BEAT),
    });
    joined(&mut engine, gesture, press(SpeedChange::Half));
    joined(&mut engine, gesture, length);
    std::thread::sleep(Duration::from_millis(60));
    let undone = across(&mut engine, |engine| {
        engine.execute(Command::Undo).unwrap();
    });
    scaled(undone, 1.0);
}

/// What a step says of the speeds it changed, by the presses and other changes joined in it.
#[test]
fn a_step_tells_the_speeds_it_changed_only_while_it_holds_nothing_else() {
    let mut engine = playing();
    let doublings = |engine: &Engine| {
        let step = engine.history.peek_undo().unwrap();
        step.speeds
            .iter()
            .map(|speed| speed.doublings)
            .collect::<Vec<_>>()
    };
    let length = |end| {
        Command::Edit(ProjectEdit::SetClipLength {
            track: T,
            slot: 0,
            length: BeatTime(end * BEAT),
        })
    };
    let gesture = engine.gesture();
    for wanted in 1..=3 {
        joined(&mut engine, gesture, press(SpeedChange::Half));
        assert_eq!(doublings(&engine), [wanted]);
    }
    joined(&mut engine, gesture, press(SpeedChange::Double));
    assert_eq!(doublings(&engine), [2]);
    joined(&mut engine, gesture, length(96));
    assert!(doublings(&engine).is_empty());
    joined(&mut engine, gesture, press(SpeedChange::Half));
    assert!(
        doublings(&engine).is_empty(),
        "the other change is still in it"
    );
}

/// An undo finds whatever plays by then: a clip launched again since the press is the one to keep its place, and one
/// stopped since then starts from its Start when it is launched.
#[test]
fn an_undo_after_a_relaunch_or_a_stop_keeps_what_plays_in_place() {
    let mut engine = playing();
    engine.execute(press(SpeedChange::Half)).unwrap();
    engine
        .execute(Command::LaunchClip { track: T, slot: 0 })
        .unwrap();
    wait(&engine, |_, at| at.is_some_and(|at| at < BEAT));
    wait(&engine, |_, at| at.is_some_and(|at| at > 5 * BEAT));
    let undone = across(&mut engine, |engine| {
        engine.execute(Command::Undo).unwrap();
    });
    scaled(undone, 0.5);
    engine.execute(Command::StopTrack { track: T }).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    engine.execute(Command::Redo).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(
        engine.project().clip(T, 0).unwrap().end,
        BeatTime(64 * BEAT)
    );
    engine
        .execute(Command::LaunchClip { track: T, slot: 0 })
        .unwrap();
    wait(&engine, |_, at| at.is_some_and(|at| at < BEAT));
}
