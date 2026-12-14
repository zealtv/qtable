//! The snapshot publishes how far a scene's pending follow action has run, in beats, so a client
//! draws its bar and countdown without timing anything itself.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine, SceneFollowProgress, Snapshot};
use qtable_engine::model::*;
use std::time::{Duration, Instant};

#[path = "support/scheduler_project.rs"]
mod fixture;

/// Two bars of 4/4: 800 ms at the fixture's 600 BPM.
const TWO_BARS: u64 = 8 * 960;

/// Two scenes of one-beat clips that send nothing, each following Next after two bars.
fn project() -> Project {
    let mut project = fixture::project(9, &[0.0]);
    project.global_quantisation = GlobalQuantisation::None;
    project.follow_actions_enabled = true;
    for slot in &mut project.tracks[0].slots {
        let clip = slot.clip.as_mut().unwrap();
        clip.events.clear();
        clip.follow_actions.actions.enabled = false;
        clip.quantisation = LaunchQuantisation::None;
    }
    for scene in &mut project.scenes {
        scene.follow_actions.actions.enabled = true;
        scene.follow_actions.actions.action_a = FollowAction::Next;
        scene.follow_actions.time = BeatTime(TWO_BARS);
    }
    project
}

fn wait_for(engine: &Engine, what: &str, mut done: impl FnMut(&Snapshot) -> bool) -> Snapshot {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = engine.snapshot();
        if done(&snapshot) {
            return snapshot;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn follow_of(snapshot: &Snapshot, scene: u64) -> Option<SceneFollowProgress> {
    snapshot
        .scene_follow
        .filter(|follow| follow.scene == SceneId(scene))
}

/// Progress and remaining time are measured from the later of the launch beat and now.
fn assert_measured_at_current_beat(snapshot: &Snapshot) {
    let follow = snapshot.scene_follow.unwrap();
    let from = snapshot.current_beat.max(follow.launch_beat);
    let total = (follow.due_beat.ticks() - follow.launch_beat.ticks()) as f64;
    let elapsed = (from.ticks() - follow.launch_beat.ticks()) as f64;
    assert!(
        (follow.progress - (elapsed / total).min(1.0)).abs() < 1e-9,
        "{follow:?} at {:?}",
        snapshot.current_beat
    );
    assert_eq!(
        follow.remaining.ticks(),
        follow.due_beat.ticks().saturating_sub(from.ticks())
    );
}

#[test]
fn a_two_bar_scene_follow_fills_and_resets_when_it_fires() {
    let mut engine = Engine::new(project()).unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let first = wait_for(&engine, "scene 1's span", |s| follow_of(s, 1).is_some());
    let one = first.scene_follow.unwrap();
    assert_eq!(one.due_beat.ticks() - one.launch_beat.ticks(), TWO_BARS);
    assert!(one.remaining.ticks() <= TWO_BARS);
    let (mut last, mut highest, mut samples) = (0.0, 0.0, 0);
    let second = wait_for(&engine, "the follow to scene 2", |s| {
        if let Some(follow) = follow_of(s, 1) {
            assert_measured_at_current_beat(s);
            assert!(follow.progress >= last, "progress went back");
            last = follow.progress;
            highest = f64::max(highest, follow.progress);
            samples += 1;
        }
        follow_of(s, 2).is_some()
    });
    assert!(
        samples > 20 && highest > 0.8,
        "{samples} samples, {highest}"
    );
    // Scene 2's span starts where scene 1's fell due, from an empty bar.
    let two = second.scene_follow.unwrap();
    assert_eq!(two.launch_beat, one.due_beat);
    assert_eq!(two.due_beat.ticks() - two.launch_beat.ticks(), TWO_BARS);
    assert!(two.progress < 0.5, "{two:?}");
    assert_measured_at_current_beat(&second);
    engine.execute(Command::Stop).unwrap();
    wait_for(&engine, "stop to clear the span", |s| {
        s.scene_follow.is_none()
    });
}

#[test]
fn a_follow_time_edit_relaunch_and_the_global_toggle_keep_the_span_right() {
    let mut engine = Engine::new(project()).unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let one = wait_for(&engine, "scene 1's span", |s| follow_of(s, 1).is_some())
        .scene_follow
        .unwrap();
    // Four bars from the same launch.
    let mut follow_actions = engine.project().scenes[0].follow_actions.clone();
    follow_actions.time = BeatTime(2 * TWO_BARS);
    engine
        .execute(Command::Edit(ProjectEdit::SetSceneFollowActions {
            scene: SceneId(1),
            follow_actions,
        }))
        .unwrap();
    let longer = wait_for(&engine, "the longer span", |s| {
        follow_of(s, 1).is_some_and(|f| f.due_beat != one.due_beat)
    });
    let follow = longer.scene_follow.unwrap();
    assert_eq!(follow.launch_beat, one.launch_beat);
    assert_eq!(
        follow.due_beat.ticks(),
        one.launch_beat.ticks() + 2 * TWO_BARS
    );
    assert_measured_at_current_beat(&longer);
    // Off globally hides it; back on, it returns where the timer stands.
    engine
        .execute(Command::SetFollowActionsEnabled(false))
        .unwrap();
    let off = wait_for(&engine, "the toggle to hide it", |s| {
        s.scene_follow.is_none()
    });
    assert_eq!(off.last_triggered_scene, Some(SceneId(1)));
    engine
        .execute(Command::SetFollowActionsEnabled(true))
        .unwrap();
    let on = wait_for(&engine, "the span to return", |s| s.scene_follow.is_some());
    assert_eq!(on.scene_follow.map(|f| f.due_beat), Some(follow.due_beat));
    // A relaunch starts it again from the new launch.
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let relaunched = wait_for(&engine, "the relaunched span", |s| {
        follow_of(s, 1).is_some_and(|f| f.launch_beat > follow.launch_beat)
    });
    let again = relaunched.scene_follow.unwrap();
    assert_eq!(
        again.due_beat.ticks() - again.launch_beat.ticks(),
        2 * TWO_BARS
    );
    assert_measured_at_current_beat(&relaunched);
}

#[test]
fn a_scene_tempo_and_signature_keep_the_span_in_beats() {
    let mut project = project();
    project.scenes[0].tempo = Some(Tempo::new(300.0).unwrap());
    project.scenes[0].time_signature = Some(TimeSignature::new(3, 4).unwrap());
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let snapshot = wait_for(&engine, "the scene's tempo and a filling bar", |s| {
        s.tempo_bpm == 300.0 && follow_of(s, 1).is_some_and(|f| f.progress > 0.0)
    });
    assert_eq!(snapshot.time_signature, TimeSignature::new(3, 4).unwrap());
    let follow = snapshot.scene_follow.unwrap();
    assert_eq!(
        follow.due_beat.ticks() - follow.launch_beat.ticks(),
        TWO_BARS
    );
    assert_measured_at_current_beat(&snapshot);
}

#[test]
fn a_follow_that_will_do_nothing_publishes_no_progress() {
    // Both actions No Action, then a draw that can only pick No Action.
    for (a, chance_a, b, chance_b) in [
        (FollowAction::NoAction, 1, FollowAction::NoAction, 0),
        (FollowAction::Next, 0, FollowAction::NoAction, 1),
    ] {
        let mut project = project();
        let actions = &mut project.scenes[0].follow_actions.actions;
        (actions.action_a, actions.chance_a) = (a, chance_a);
        (actions.action_b, actions.chance_b) = (b, chance_b);
        let mut engine = Engine::new(project).unwrap();
        engine
            .execute(Command::LaunchScene { scene: SceneId(1) })
            .unwrap();
        wait_for(&engine, "the scene to launch", |s| {
            s.last_triggered_scene == Some(SceneId(1)) && s.tracks[0].playing_slot.is_some()
        });
        for _ in 0..20 {
            assert!(engine.snapshot().scene_follow.is_none(), "{a:?} / {b:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_scene_waiting_for_its_quantise_point_shows_an_empty_bar_and_the_whole_time() {
    let mut project = project();
    project.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    for slot in &mut project.tracks[0].slots {
        slot.clip.as_mut().unwrap().quantisation = LaunchQuantisation::Global;
    }
    let mut engine = Engine::new(project).unwrap();
    engine.execute(Command::Play).unwrap();
    wait_for(&engine, "the transport to pass the first beat", |s| {
        s.current_beat.ticks() > 960
    });
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let waiting = wait_for(&engine, "the span", |s| s.scene_follow.is_some());
    let follow = waiting.scene_follow.unwrap();
    assert!(follow.launch_beat > waiting.current_beat, "{follow:?}");
    assert_eq!(follow.progress, 0.0);
    assert_eq!(follow.remaining.ticks(), TWO_BARS);
    assert_measured_at_current_beat(&waiting);
}
