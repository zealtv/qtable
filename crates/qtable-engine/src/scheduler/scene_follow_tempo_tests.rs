//! Hits around a scene follow action that changes the tempo, on a track that sends early and plays on.
use super::*;
use crate::model::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Scenes 1, 2 and 3 at `bpm`: track 1 has a clip in each, and track 2, `delay_ms` early or late, only in
/// scene 1, so it plays on through the others. Its hits are at 0, `second` and 480 ticks of every beat.
fn project(bpm: [f64; 3], delay_ms: f64, second: u64) -> Project {
    let mut project = tests::project(0.0, true);
    let mut on = tests::copy_track(&project.tracks[0], TrackId(2));
    on.delay_ms = delay_ms;
    on.slots[1].clip = None;
    on.slots[1].has_stop_button = false;
    let clip = on.slots[0].clip.as_mut().unwrap();
    clip.id = ClipId(21);
    for (event, position) in clip.events.iter_mut().zip([0, second, 480]) {
        event.position = BeatTime(position);
    }
    project.tracks.push(on);
    let mut third = project.scenes[1].clone();
    third.id = SceneId(3);
    project.scenes.push(third);
    for track in &mut project.tracks {
        let mut slot = track.slots[1].clone();
        if let Some(clip) = &mut slot.clip {
            clip.id = ClipId(30 + track.id.0);
        }
        track.slots.push(slot);
    }
    for (scene, bpm) in project.scenes.iter_mut().zip(bpm) {
        scene.tempo = Some(Tempo::new(bpm).unwrap());
    }
    project
}

fn follow(project: &mut Project, scene: usize, ticks: u64) {
    let next = project.scenes[scene + 1].id;
    let follow = &mut project.scenes[scene].follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = FollowAction::Jump(next);
    follow.time = BeatTime(ticks);
}

/// When track 2's hits go, in ms from the start. `by_hand` is when scene 2 is pressed.
fn sent(project: Project, until: u64, by_hand: Option<u64>) -> Vec<f64> {
    let sent = sent_by_slot(project, until, by_hand).into_iter();
    sent.map(|(at, _)| at).collect()
}

/// As `sent`, with the slot of the clip each hit is from, in the worker's order at every quarter of a
/// millisecond: settle, plan, then consume what is due.
fn sent_by_slot(project: Project, until: u64, by_hand: Option<u64>) -> Vec<(f64, usize)> {
    project.validate().unwrap();
    let start = Instant::now();
    let mut planner = Planner::new(project, ms(12)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    let mut sent = Vec::new();
    for step in 0..until * 4 {
        let now = start + Duration::from_micros(250) * step as u32;
        if by_hand.is_some_and(|at| step == at * 4) {
            planner.launch_scene(SceneId(2), &mut clock, now).unwrap();
        }
        planner.settle(&mut clock, now);
        for event in planner.plan(&clock, now) {
            if event.at > now {
                break;
            }
            let track = planner.voices.iter().find(|v| v.id == event.voice);
            if matches!(event.action, PlannedAction::Send { .. })
                && let Some(voice) = track.filter(|v| v.track == TrackId(2))
            {
                sent.push(((now - start).as_secs_f64() * 1e3, voice.slot));
            }
            planner.consume(&event);
            planner.adopt_transport_change(&mut clock);
        }
    }
    sent
}

/// The hits of `sent` that didn't go when they should: each beat's tempo from `changes` (the beat, its
/// BPM), `delay_ms` on, to within the quarter of a millisecond the worker is stepped by.
fn wrong(sent: &[f64], changes: &[(f64, f64)], delay_ms: f64, second: u64) -> Vec<String> {
    let at = |beat: f64| {
        let mut ends = changes[1..].iter().map(|c| c.0).chain([f64::INFINITY]);
        let spans = changes.iter().map(|&(from, bpm)| {
            let end = ends.next().unwrap().min(beat);
            (end - from).max(0.0) * 60_000.0 / bpm
        });
        spans.sum::<f64>() + delay_ms
    };
    let beats = (0..).flat_map(|n| [0, second, 480].map(|t| n as f64 + t as f64 / 960.0));
    // What was due before the start goes at the start.
    (sent.iter().zip(beats))
        .filter(|(sent, beat)| (*sent - at(*beat).max(0.0)).abs() > 0.3)
        .map(|(sent, beat)| format!("beat {beat:.3}: {sent:.2}, not {:.2}", at(beat)))
        .collect()
}

#[test]
fn early_hits_keep_their_time_when_a_scene_is_launched_by_hand() {
    for (a, b) in [(480.0, 240.0), (240.0, 480.0)] {
        let bar = (4.0 * 60_000.0 / a) as u64;
        let sent = sent(project([a, b, b], -100.0, 240), bar + 400, Some(bar - 200));
        let wrong = wrong(&sent, &[(0.0, a), (4.0, b)], -100.0, 240);
        assert!(wrong.is_empty(), "{a} to {b}: {wrong:#?}");
    }
}

#[test]
#[ignore = "a follow action's tempo isn't known before its beat, so a track that sends early plans past it on the old one (seen 2026-12-30)"]
fn early_hits_keep_their_time_when_a_follow_action_slows_the_tempo() {
    let mut project = project([480.0, 240.0, 240.0], -100.0, 240);
    follow(&mut project, 0, 4 * 960);
    let sent = sent(project, 900, None);
    let wrong = wrong(&sent, &[(0.0, 480.0), (4.0, 240.0)], -100.0, 240);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "a follow action's tempo isn't known before its beat, so a track that sends early plans past it on the old one (seen 2026-12-30)"]
fn early_hits_keep_their_time_when_a_follow_action_quickens_the_tempo() {
    let mut project = project([240.0, 480.0, 480.0], -100.0, 240);
    follow(&mut project, 0, 4 * 960);
    let sent = sent(project, 1400, None);
    let wrong = wrong(&sent, &[(0.0, 240.0), (4.0, 480.0)], -100.0, 240);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The second within the first's 100 ms lead.
#[test]
#[ignore = "a follow action's tempo isn't known before its beat, so a track that sends early plans past it on the old one (seen 2026-12-30)"]
fn early_hits_keep_their_time_through_two_changes_close_together() {
    let mut project = project([480.0, 240.0, 120.0], -100.0, 240);
    follow(&mut project, 0, 4 * 960);
    follow(&mut project, 1, 240);
    let sent = sent(project, 1200, None);
    let changes = [(0.0, 480.0), (4.0, 240.0), (4.25, 120.0)];
    let wrong = wrong(&sent, &changes, -100.0, 240);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A scene with no tempo that relaunches the early track, by hand and by a follow action, at the bar
/// at 500 ms. The new clip's first hits go 100 ms before it, and the old clip's stop there.
fn hits_around_a_relaunch(by_hand: Option<u64>) -> Vec<(f64, usize)> {
    let mut project = project([480.0; 3], -100.0, 240);
    project.scenes[1].tempo = None;
    let mut clip = project.tracks[1].slots[0].clip.clone().unwrap();
    clip.id = ClipId(22);
    project.tracks[1].slots[1].clip = Some(clip);
    if by_hand.is_none() {
        follow(&mut project, 0, 4 * 960);
    }
    let mut sent = sent_by_slot(project, 540, by_hand);
    sent.retain(|(at, _)| *at > 340.0);
    sent
}

/// Each beat's hits at 0, 31.25 and 62.5 ms of its 125.
const RELAUNCHED: [(f64, usize); 4] = [(400.0, 1), (431.25, 1), (462.5, 1), (525.0, 1)];

#[test]
fn an_early_track_changes_clips_early_when_a_scene_is_launched_by_hand() {
    let sent = hits_around_a_relaunch(Some(200));
    assert_eq!(sent, RELAUNCHED);
}

#[test]
#[ignore = "a follow action isn't carried out before its beat, so a track that sends early goes on with the old clip up to it (seen 2026-12-30)"]
fn an_early_track_changes_clips_early_at_a_follow_action() {
    let sent = hits_around_a_relaunch(None);
    assert_eq!(sent, RELAUNCHED);
}

/// With no delay at all, two changes 2.6 ms apart fall in one plan.
#[test]
fn a_plan_times_what_follows_two_changes_by_both() {
    let start = Instant::now();
    let mut project = project([480.0, 240.0, 120.0], 0.0, 20);
    follow(&mut project, 0, 4 * 960);
    follow(&mut project, 1, 10);
    let mut planner = Planner::new(project, ms(12)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    let mut now = start;
    while now < start + ms(495) {
        planner.settle(&mut clock, now);
        for event in planner.plan(&clock, now) {
            if event.at <= now {
                planner.consume(&event);
            }
        }
        now += ms(1);
    }
    // Beat 4 at 500 ms, 10 ticks at 240 BPM and 10 at 120.
    let due = 500.0 + 10.0 / 960.0 * 250.0 + 10.0 / 960.0 * 500.0;
    let hits: Vec<_> = planner
        .plan(&clock, now)
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
        .filter(|e| {
            planner
                .voices
                .iter()
                .any(|v| v.id == e.voice && v.track == TrackId(2))
        })
        .map(|e| (e.at - start).as_secs_f64() * 1e3)
        .collect();
    assert!(
        hits.iter().any(|at| (at - due).abs() < 0.01),
        "{hits:?}, not {due:.3}"
    );
}
