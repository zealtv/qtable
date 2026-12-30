//! A deactivated clip (Clip Activator off) as Live 12.1 treated one over AbletonOSC and in its GUI
//! on 2026-12-15: a launch of it, direct or by its scene, stops the track at the launch point and
//! plays nothing; turning a playing clip off stops it at once, and turning it on again starts
//! nothing; follow actions pass over it. A clip kept for the next Global Play is forgotten when
//! turned off, and stays forgotten when turned on again (observed 2026-12-16).
use super::follow_queue_tests::{edit, published};
use super::follow_tests::{fire, setup, setup_seeded};
use super::*;
use crate::model::*;

const BAR: BeatTime = BeatTime(3840);

fn deactivate(project: &mut Project, track: usize, slot: usize) {
    project.tracks[track].slots[slot]
        .clip
        .as_mut()
        .unwrap()
        .active = false;
}

/// Track 1 plays its slot 0 from beat zero; its slot 1 is deactivated.
fn playing_beside_deactivated() -> (InternalClock, Planner) {
    let mut project = super::tests::project(0.0, true);
    deactivate(&mut project, 0, 1);
    let mut clock = InternalClock::new(project.tempo, project.time_signature);
    clock.play(Instant::now());
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    (clock, planner)
}

#[test]
fn launching_a_deactivated_clip_stops_the_track_at_the_launch_point_and_plays_nothing() {
    let (mut clock, mut planner) = playing_beside_deactivated();
    let now = clock.instant_at(BeatTime(123)).unwrap();
    let launch = planner.launch(TrackId(1), 1, &mut clock, now).unwrap();
    assert_eq!(launch, BAR);
    assert_eq!(
        planner.stops.get(&TrackId(1)).map(|stop| stop.beat),
        Some(BAR)
    );
    assert!(planner.voices.iter().all(|voice| voice.slot == 0));
    // It shows as fired until the bar, as Live reports its slot as fired.
    assert_eq!(
        published(&planner, &clock).pending_stop_slots,
        vec![(TrackId(1), 1)]
    );
    fire(&clock, &mut planner, BAR.0 + 1);
    assert!(planner.voices.is_empty());
    assert!(planner.stops.is_empty());
}

#[test]
fn launching_a_deactivated_clip_on_a_stopped_transport_starts_nothing() {
    let (mut clock, mut planner) = playing_beside_deactivated();
    planner.stop_all();
    let now = Instant::now();
    clock.stop(now);
    planner
        .trigger_slot(TrackId(1), 1, &mut clock, now)
        .unwrap();
    assert!(!clock.is_playing());
    assert!(planner.voices.is_empty());
}

#[test]
fn a_scene_launch_stops_a_track_whose_slot_holds_a_deactivated_clip() {
    let mut project = super::tests::project(0.0, true);
    let mut second = super::tests::copy_track(&project.tracks[0], TrackId(2));
    for slot in &mut second.slots {
        slot.clip.as_mut().unwrap().id.0 += 10;
    }
    project.tracks.push(second);
    deactivate(&mut project, 0, 1);
    // The stop doesn't come from a stop button: a clip's slot keeps one it doesn't show.
    project.tracks[0].slots[1].has_stop_button = false;
    let mut clock = InternalClock::new(project.tempo, project.time_signature);
    clock.play(Instant::now());
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    planner.launch_at(TrackId(2), 0, BeatTime::ZERO).unwrap();
    let now = clock.instant_at(BeatTime(123)).unwrap();
    planner.launch_scene(SceneId(2), &mut clock, now).unwrap();
    assert_eq!(
        planner.stops.get(&TrackId(1)).map(|stop| stop.beat),
        Some(BAR)
    );
    assert!(
        !planner
            .voices
            .iter()
            .any(|voice| voice.track == TrackId(1) && voice.slot == 1)
    );
    let launched = planner
        .voices
        .iter()
        .find(|voice| voice.track == TrackId(2) && voice.slot == 1)
        .unwrap();
    assert_eq!(launched.launch, BAR);
    fire(&clock, &mut planner, BAR.0 + 1);
    assert!(planner.voices.iter().all(|voice| voice.track == TrackId(2)));
}

#[test]
fn deactivating_a_playing_clip_stops_it_at_once_and_reactivating_starts_nothing() {
    let (clock, mut planner) = playing_beside_deactivated();
    let mut project = (*planner.project).clone();
    deactivate(&mut project, 0, 0);
    let silenced = planner
        .update_project(project, &clock, Instant::now())
        .unwrap();
    assert_eq!(silenced, vec![TrackId(1)]);
    assert!(planner.voices.is_empty());
    edit(&clock, &mut planner, |project| {
        project.tracks[0].slots[0].clip.as_mut().unwrap().active = true;
    });
    assert!(planner.voices.is_empty());
}

#[test]
fn deactivating_a_clip_waiting_to_launch_leaves_the_track_stopping_there() {
    let project = super::tests::project(0.0, true);
    let mut clock = InternalClock::new(project.tempo, project.time_signature);
    clock.play(Instant::now());
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    let now = clock.instant_at(BeatTime(123)).unwrap();
    planner.launch(TrackId(1), 1, &mut clock, now).unwrap();
    edit(&clock, &mut planner, |project| deactivate(project, 0, 1));
    assert_eq!(planner.voices.len(), 1);
    assert_eq!(planner.voices[0].slot, 0);
    assert_eq!(planner.voices[0].cutoff, Some(BAR));
}

/// Live 12.1.1, observed 2026-12-30: the waiting clip's launch button turns at once into a stop
/// square that blinks as a queued stop does, and the playing clip stops at the launch point.
#[test]
fn a_clip_deactivated_while_it_waits_shows_the_stop_it_leaves() {
    let playing_with_a_launch_waiting = |plays: bool| {
        let project = super::tests::project(0.0, true);
        let mut clock = InternalClock::new(project.tempo, project.time_signature);
        clock.play(Instant::now());
        let mut planner = Planner::new(project, Duration::ZERO).unwrap();
        if plays {
            planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
        }
        let now = clock.instant_at(BeatTime(123)).unwrap();
        planner.launch(TrackId(1), 1, &mut clock, now).unwrap();
        (clock, planner)
    };
    let (clock, mut planner) = playing_with_a_launch_waiting(true);
    assert!(published(&planner, &clock).pending_stop_slots.is_empty());
    edit(&clock, &mut planner, |project| deactivate(project, 0, 1));
    let shown = published(&planner, &clock);
    assert_eq!(shown.pending_stop_slots, vec![(TrackId(1), 1)]);
    assert_eq!(shown.pending_stops, vec![(TrackId(1), BAR)]);
    fire(&clock, &mut planner, BAR.0 + 1);
    assert!(planner.voices.is_empty());
    assert!(planner.stops.is_empty());

    // Pressing the playing clip again takes the stop back, as it does any queued stop.
    let (mut clock, mut planner) = playing_with_a_launch_waiting(true);
    edit(&clock, &mut planner, |project| deactivate(project, 0, 1));
    let now = clock.instant_at(BeatTime(200)).unwrap();
    planner.launch(TrackId(1), 0, &mut clock, now).unwrap();
    assert!(planner.stops.is_empty());
    fire(&clock, &mut planner, BAR.0 + 1);
    assert_eq!(planner.voices.last().map(|voice| voice.slot), Some(0));

    // With nothing playing there is nothing to stop, and with the playing clip off too it has
    // stopped already.
    let (clock, mut planner) = playing_with_a_launch_waiting(false);
    edit(&clock, &mut planner, |project| deactivate(project, 0, 1));
    assert!(planner.voices.is_empty() && planner.stops.is_empty());
    let (clock, mut planner) = playing_with_a_launch_waiting(true);
    edit(&clock, &mut planner, |project| {
        deactivate(project, 0, 0);
        deactivate(project, 0, 1);
    });
    assert!(planner.voices.is_empty() && planner.stops.is_empty());
}

/// The stop it leaves suppresses the playing clip's follow action, as any queued stop does.
#[test]
fn the_playing_clips_follow_action_does_not_fire_while_a_withdrawn_launchs_stop_waits() {
    // Slot 0 plays, and its follow action to slot 1 falls at beat 480.
    let (mut clock, mut planner) = setup(FollowAction::Next, 0);
    let now = clock.instant_at(BeatTime(123)).unwrap();
    planner.launch(TrackId(1), 2, &mut clock, now).unwrap();
    edit(&clock, &mut planner, |project| deactivate(project, 0, 2));
    for beat in [481, BAR.0 - 1] {
        fire(&clock, &mut planner, beat);
        let playing: Vec<_> = planner.voices.iter().map(|voice| voice.slot).collect();
        assert_eq!(playing, [0], "at {beat}");
    }
    fire(&clock, &mut planner, BAR.0 + 1);
    assert!(planner.voices.is_empty());
}

#[test]
fn turning_a_withdrawn_clip_on_again_ends_its_blinking_but_not_the_stop() {
    let project = super::tests::project(0.0, true);
    let mut clock = InternalClock::new(project.tempo, project.time_signature);
    clock.play(Instant::now());
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    let now = clock.instant_at(BeatTime(123)).unwrap();
    planner.launch(TrackId(1), 1, &mut clock, now).unwrap();
    edit(&clock, &mut planner, |project| deactivate(project, 0, 1));
    assert_eq!(
        published(&planner, &clock).pending_stop_slots,
        vec![(TrackId(1), 1)]
    );
    edit(&clock, &mut planner, |project| {
        project.tracks[0].slots[1].clip.as_mut().unwrap().active = true;
    });
    let shown = published(&planner, &clock);
    assert!(shown.pending_stop_slots.is_empty());
    assert_eq!(shown.pending_stops, vec![(TrackId(1), BAR)]);
    fire(&clock, &mut planner, BAR.0 + 1);
    assert!(planner.voices.is_empty());
}

/// Track 1, in a group, plays its slot 0 from beat zero. Slot 1 waited to launch on the clip's own
/// `clip` grid and was deactivated at beat 123, with global quantisation at `global`. Slot 2 is empty.
fn stopping_for_a_withdrawn_launch(
    global: GlobalQuantisation,
    clip: QuantisationValue,
) -> (InternalClock, Planner) {
    let mut project = super::tests::project(0.0, true);
    project.global_quantisation = global;
    project.scenes.push(Scene::new(SceneId(3), "scene"));
    project.tracks[0].slots.push(Slot::default());
    let waiting = project.tracks[0].slots[1].clip.as_mut().unwrap();
    waiting.quantisation = LaunchQuantisation::Value(clip);
    let mut group = Track::new_group(TrackId(101), "group", 3);
    group.colour = LIVE_CLIP_PALETTE[0];
    project.insert_group(group, &[TrackId(1)]);
    let mut clock = InternalClock::new(project.tempo, project.time_signature);
    clock.play(Instant::now());
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    let now = clock.instant_at(BeatTime(123)).unwrap();
    planner.launch(TrackId(1), 1, &mut clock, now).unwrap();
    edit(&clock, &mut planner, |project| {
        project[TrackId(1)].slots[1].clip.as_mut().unwrap().active = false;
    });
    (clock, planner)
}

const PRESSES: [&str; 5] = [
    "Track Stop",
    "Stop All Clips",
    "the group's stop",
    "an empty slot's square",
    "the deactivated clip's square",
];

fn press(what: &str, clock: &mut InternalClock, planner: &mut Planner, beat: u64) {
    let now = clock.instant_at(BeatTime(beat)).unwrap();
    match what {
        "Track Stop" => drop(planner.request_stop(TrackId(1), clock, now).unwrap()),
        "Stop All Clips" => drop(planner.request_stop_all(clock, now).unwrap()),
        "the group's stop" => {
            drop(
                planner
                    .request_stop_group(TrackId(101), clock, now)
                    .unwrap(),
            );
        }
        "an empty slot's square" => {
            planner.trigger_slot(TrackId(1), 2, clock, now).unwrap();
        }
        "the deactivated clip's square" => {
            planner.trigger_slot(TrackId(1), 1, clock, now).unwrap();
        }
        other => panic!("{other}"),
    }
}

/// The stop a deactivated clip leaves is no press of Stop: the first press after it has its own
/// boundary, sooner or later than that one, and only then do further presses keep it.
#[test]
fn a_press_of_stop_replaces_the_stop_a_deactivated_clip_left() {
    const EIGHT_BARS: BeatTime = BeatTime(8 * 3840);
    let bars = QuantisationValue::Bars;
    for (global, clip, left, pressed) in [
        (bars(1), bars(8), EIGHT_BARS, BAR),
        (bars(8), bars(1), BAR, EIGHT_BARS),
    ] {
        for what in PRESSES {
            let (mut clock, mut planner) =
                stopping_for_a_withdrawn_launch(GlobalQuantisation::Value(global), clip);
            let stop = |planner: &Planner| planner.stops.get(&TrackId(1)).map(|stop| stop.beat);
            assert_eq!(stop(&planner), Some(left), "{what}");
            press(what, &mut clock, &mut planner, 200);
            assert_eq!(stop(&planner), Some(pressed), "{what}");
            // The rule for repeated presses stands, though the grid is shorter now.
            planner
                .set_global_quantisation(GlobalQuantisation::Value(QuantisationValue::Note(
                    NoteValue::Quarter,
                )))
                .unwrap();
            press(what, &mut clock, &mut planner, 300);
            assert_eq!(stop(&planner), Some(pressed), "{what}, pressed again");
            fire(&clock, &mut planner, pressed.0 - 1);
            assert!(!planner.voices.is_empty(), "{what}");
            fire(&clock, &mut planner, pressed.0 + 1);
            assert!(planner.voices.is_empty(), "{what}");
        }
    }
}

#[test]
fn with_global_quantisation_at_none_a_press_of_stop_ends_a_withdrawn_launchs_wait_at_once() {
    for what in PRESSES {
        let (mut clock, mut planner) =
            stopping_for_a_withdrawn_launch(GlobalQuantisation::None, QuantisationValue::Bars(8));
        assert_eq!(planner.stops.len(), 1, "{what}");
        press(what, &mut clock, &mut planner, 200);
        assert!(
            planner.voices.is_empty() && planner.stops.is_empty(),
            "{what}"
        );
    }
}

#[test]
fn global_play_does_not_restart_a_clip_deactivated_since_stop() {
    let (mut clock, mut planner) = playing_beside_deactivated();
    let stop = Instant::now() + Duration::from_millis(125);
    planner.stop_transport(&clock, stop);
    clock.stop(stop);
    assert_eq!(planner.resume_clips.len(), 1);
    edit(&clock, &mut planner, |project| deactivate(project, 0, 0));
    clock.rewind();
    planner
        .play_transport(&mut clock, stop + Duration::from_secs(1))
        .unwrap();
    assert!(planner.voices.is_empty());
}

/// Live 12.1, observed 2026-12-16 over AbletonOSC: a clip kept as the track's playing slot at Stop
/// is forgotten the moment it is deactivated, and reactivating it doesn't bring it back.
#[test]
fn global_play_does_not_restart_a_clip_deactivated_and_reactivated_while_stopped() {
    let (mut clock, mut planner) = playing_beside_deactivated();
    let stop = Instant::now() + Duration::from_millis(125);
    planner.stop_transport(&clock, stop);
    clock.stop(stop);
    assert_eq!(planner.resume_clips.len(), 1);
    edit(&clock, &mut planner, |project| deactivate(project, 0, 0));
    edit(&clock, &mut planner, |project| {
        project.tracks[0].slots[0].clip.as_mut().unwrap().active = true;
    });
    clock.rewind();
    planner
        .play_transport(&mut clock, stop + Duration::from_secs(1))
        .unwrap();
    assert!(planner.voices.is_empty());
}

#[test]
fn global_play_still_restarts_a_clip_that_was_not_deactivated() {
    let (mut clock, mut planner) = playing_beside_deactivated();
    let stop = Instant::now() + Duration::from_millis(125);
    planner.stop_transport(&clock, stop);
    clock.stop(stop);
    // Editing another clip while stopped leaves the armed clip armed.
    edit(&clock, &mut planner, |project| {
        project.tracks[0].slots[1].clip.as_mut().unwrap().active = false;
        project.tracks[0].slots[1].clip.as_mut().unwrap().name = "other".into();
    });
    clock.rewind();
    planner
        .play_transport(&mut clock, stop + Duration::from_secs(1))
        .unwrap();
    assert_eq!(planner.voices.len(), 1);
    assert_eq!(planner.voices[0].slot, 0);
}

/// The follow tests' track: clips in slots 0, 1, 2, 4 and 5, slot 3 empty; `source` plays and
/// its follow action fires at beat 480.
#[test]
fn ordered_follow_actions_pass_over_deactivated_clips() {
    for (action, source, off, expected) in [
        // As observed in Live 12.1: A's Next went to C, past the deactivated B.
        (FollowAction::Next, 0, &[1][..], Some(2)),
        (FollowAction::Next, 2, &[0], Some(1)),
        (FollowAction::Next, 0, &[1, 2], Some(0)),
        (FollowAction::Previous, 2, &[1], Some(0)),
        (FollowAction::Previous, 0, &[2], Some(1)),
        (FollowAction::First, 2, &[0], Some(1)),
        (FollowAction::Last, 0, &[2], Some(1)),
        // A Jump has nothing to pass to: onto a deactivated clip it stops the track.
        (FollowAction::Jump(SceneId(104)), 0, &[4], None),
    ] {
        let (clock, mut planner) = setup(action, source);
        for &slot in off {
            deactivate(Arc::make_mut(&mut planner.project), 0, slot);
        }
        fire(&clock, &mut planner, 480);
        assert_eq!(
            planner.voices.last().map(|voice| voice.slot),
            expected,
            "{action:?} from {source} with {off:?} off"
        );
    }
}

#[test]
fn any_and_other_never_choose_a_deactivated_clip() {
    for action in [FollowAction::Any, FollowAction::Other] {
        let mut chosen = Vec::new();
        for seed in 0..100 {
            let (clock, mut planner) = setup_seeded(action, 0, seed);
            deactivate(Arc::make_mut(&mut planner.project), 0, 1);
            fire(&clock, &mut planner, 480);
            chosen.push(planner.voices.last().unwrap().slot);
        }
        assert!(
            !chosen.contains(&1),
            "{action:?} chose the deactivated clip"
        );
        assert!(chosen.contains(&2), "{action:?} never chose the active one");
        assert_eq!(
            chosen.contains(&0),
            action == FollowAction::Any,
            "{action:?}"
        );
    }
}
