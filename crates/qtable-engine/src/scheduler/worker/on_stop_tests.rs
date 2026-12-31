//! When the Triggers rows marked to fire on a stop fire, and when they don't: each way a track can stop,
//! on a real worker taken through its steps in time of the test's own, so each message's time is exact.
use super::*;
use crate::model::*;
use crate::scheduler::tests;
use std::sync::mpsc;

/// The beat most of these stop on, in ms: beat 1 at 120 BPM.
const BEAT: f64 = 500.0;
/// Between two hits of a clip: 120 ticks.
const STEP: f64 = 62.5;
/// A grid with lines every 250 ms.
const GRID: GlobalQuantisation =
    GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Eighth));
const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const GROUP: TrackId = TrackId(101);
const A: TrackId = TrackId(201);
const B: TrackId = TrackId(202);
const LIST: DeviceId = DeviceId(900);

/// Three scenes. Track 1, `delay` ms late, has in each a looped beat of eight hits, and a Triggers list
/// whose second and third rows of four fire on a stop. Track 2, on time, has the same clips and no list. Both
/// send to Output A. No launch grid.
fn set(delay: f64) -> Project {
    let mut project = tests::project(delay, true);
    project.global_quantisation = GlobalQuantisation::None;
    let mut third = project.scenes[1].clone();
    third.id = SceneId(3);
    project.scenes.push(third);
    let track = &mut project.tracks[0];
    let mut first = track.slots[0].clip.clone().unwrap();
    let hit = first.events[0].clone();
    first.events = (0..8)
        .map(|n| Event {
            position: BeatTime(n * 120),
            ..hit.clone()
        })
        .collect();
    let last = track.slots[1].clone();
    track.slots.push(last);
    for (n, slot) in track.slots.iter_mut().enumerate() {
        slot.clip = Some(Clip {
            id: ClipId(n as u64 + 1),
            ..first.clone()
        });
    }
    let mut second = tests::copy_track(&project.tracks[0], TWO);
    second.delay_ms = 0.0;
    for slot in &mut second.slots {
        slot.clip.as_mut().unwrap().id.0 += 10;
    }
    project.tracks[0].devices.push(list(LIST));
    project.tracks.push(second);
    project.validate().unwrap();
    project
}

/// Four rows, of which `t2` and `t3` fire on a stop.
fn list(id: DeviceId) -> Device {
    let mut list = TriggersDevice::default();
    for text in ["/one 1", "/dark 1", "/quiet 1", "/four 1"] {
        let row = TriggerRow::parse(list.fresh_key(), "", text).unwrap();
        list.entries.push(row);
    }
    for row in &mut list.entries[1..3] {
        row.on_stop = true;
    }
    Device::new(id, DeviceKind::Triggers(list))
}

fn clip(project: &mut Project, track: TrackId, slot: usize) -> &mut Clip {
    project[track].slots[slot].clip.as_mut().unwrap()
}

fn clip_follow(project: &mut Project, slot: usize, action: FollowAction, ticks: u64) {
    let follow = &mut clip(project, ONE, slot).follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = action;
    follow.linked = false;
    follow.time = BeatTime(ticks);
}

fn scene_follow(project: &mut Project, scene: usize, action: FollowAction, ticks: u64) {
    let follow = &mut project.scenes[scene - 1].follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = action;
    follow.time = BeatTime(ticks);
}

fn once(clip: &mut Clip) {
    clip.looping = false;
}

/// What a test does at a time, in ms.
enum Do {
    Press(Box<SchedulerCommand>),
    Edit(Box<dyn Fn(&mut Project) + Send>),
    /// Half or Double Speed on track 1's first clip.
    Speed(SpeedChange),
    /// Nothing planned is taken until the next step, as when the thread is held up.
    Stall,
}
use Do::*;

fn edit(change: impl Fn(&mut Project) + Send + 'static) -> Do {
    Edit(Box::new(change))
}

fn press(command: SchedulerCommand) -> Do {
    Press(Box::new(command))
}

fn speed(worker: &Worker, change: SpeedChange) -> SchedulerCommand {
    let mut project = (*worker.planner.project).clone();
    let press = crate::edit::ProjectEdit::ChangeClipSpeed {
        track: ONE,
        slot: 0,
        change,
    };
    crate::edit::apply(&mut project, press).unwrap();
    let speed = crate::ingress::ClipSpeed {
        track: ONE,
        clip: project.clip(ONE, 0).unwrap().id,
        doublings: change.doublings(),
    };
    let update = crate::ingress::ValidatedProject::from_edit(project).with_speeds(vec![speed]);
    let controls = worker.stages.controls();
    let prepared = parameter_controls::PreparedProject::on_scheduler(update, controls);
    SchedulerCommand::UpdateValidatedProject(prepared)
}

fn play(slot: usize) -> Do {
    press(SchedulerCommand::Launch(ONE, slot))
}

fn stop() -> Do {
    press(SchedulerCommand::StopTrack(ONE))
}

fn scene(id: u64) -> Do {
    press(SchedulerCommand::LaunchScene(SceneId(id)))
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// A clip's hit, by its slot.
    Hit(usize),
    /// A row, by its key.
    Row(String),
}

/// What went, in the order it went: when, in ms, from which track and to which Output.
#[derive(Debug, Default)]
struct Went(Vec<(f64, TrackId, TrackId, What)>);

impl Went {
    /// When each marked row went to `output` from `track`; both go together, in the list's order.
    #[track_caller]
    fn stops_on(&self, track: TrackId, output: TrackId) -> Vec<f64> {
        let rows: Vec<_> = (self.0.iter())
            .filter(|w| (w.1, w.2) == (track, output))
            .filter_map(|w| match &w.3 {
                What::Row(key) => Some((w.0, key.as_str())),
                What::Hit(_) => None,
            })
            .collect();
        for pair in rows.chunks(2) {
            assert!(
                matches!(pair, [(a, "t2"), (b, "t3")] if a == b),
                "both rows, in order: {rows:?}"
            );
        }
        rows.iter().step_by(2).map(|row| row.0).collect()
    }

    #[track_caller]
    fn stops(&self, expected: &[f64]) {
        let went = self.stops_on(ONE, A);
        let right = went.len() == expected.len()
            && (went.iter().zip(expected)).all(|(a, b)| (a - b).abs() < 0.3);
        assert!(right, "stops told at {went:?}, not {expected:?}\n{self:?}");
    }

    fn hits(&self, track: TrackId, output: TrackId) -> Vec<(f64, usize)> {
        (self.0.iter())
            .filter(|w| (w.1, w.2) == (track, output))
            .filter_map(|w| match w.3 {
                What::Hit(slot) => Some((w.0, slot)),
                What::Row(_) => None,
            })
            .collect()
    }

    /// The rows went to `output` after the last hit of `slot`.
    #[track_caller]
    fn follow_the_last_hit(&self, output: TrackId, slot: usize) {
        let own: Vec<_> = self
            .0
            .iter()
            .filter(|w| (w.1, w.2) == (ONE, output))
            .collect();
        let last = own.iter().rposition(|w| w.3 == What::Hit(slot)).unwrap();
        let row = own
            .iter()
            .position(|w| matches!(w.3, What::Row(_)))
            .unwrap();
        assert!(last < row, "a row went before the last hit: {own:?}");
    }
}

/// `project`, taken through `steps` and on to `until` ms, a quarter of a millisecond at a time in the
/// worker's own order: plan, then a fired row or an event that is due.
#[track_caller]
fn run(project: Project, steps: Vec<(f64, Do)>, until: f64) -> Went {
    project.validate().unwrap();
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project,
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let start = Instant::now();
            let mut went = Went::default();
            let mut steps = steps.into_iter().peekable();
            let mut stalled = false;
            for quarter in 0.. {
                let ms = f64::from(quarter) / 4.0;
                if ms >= until {
                    break;
                }
                let now = start + Duration::from_micros(250) * quarter;
                while let Some((_, step)) = steps.next_if(|(at, _)| *at <= ms) {
                    stalled = matches!(step, Stall);
                    let command = match step {
                        Press(command) => *command,
                        Edit(change) => {
                            let mut project = (*worker.planner.project).clone();
                            change(&mut project);
                            SchedulerCommand::UpdateProject(project)
                        }
                        Speed(change) => speed(&worker, change),
                        Stall => continue,
                    };
                    assert!(worker.on_command(command.enqueued(now), now));
                }
                if !stalled {
                    pass(&mut worker, now, ms, &mut went);
                }
            }
            let _ = results.send(went);
        },
    )
    .unwrap();
    let went = outcome.recv_timeout(Duration::from_secs(20)).unwrap();
    let error = |e: &SchedulerEvent| matches!(e, SchedulerEvent::Error(_));
    assert!(!handle.events.try_iter().any(|e| error(&e)));
    went
}

fn pass(worker: &mut Worker, now: Instant, ms: f64, went: &mut Went) {
    loop {
        worker.plan(now);
        let next = worker.pending.front().map(|event| event.at);
        if let Some(shot) = worker.oneshots.pop_due(now, next) {
            let row = What::Row(shot.event.key.0);
            went.0.push((ms, shot.track, shot.output, row));
            continue;
        }
        if next.is_none_or(|at| at > now) {
            break;
        }
        let event = worker.pending.pop_front().unwrap();
        if let PlannedAction::Send { output, .. } = event.action {
            let voices = &worker.planner.voices;
            let voice = voices.iter().find(|v| v.id == event.voice).unwrap();
            let hit = What::Hit(voice.slot);
            went.0.push((ms, voice.track, output, hit));
        }
        worker.dispatch_clip(event, false);
    }
}

// One clip takes over from another: no stop.

#[test]
fn a_replaced_clip_fires_nothing() {
    for grid in [GlobalQuantisation::None, GRID] {
        for next in [play(1), play(0), scene(2)] {
            let mut project = set(0.0);
            project.global_quantisation = grid;
            let went = run(project, vec![(0.0, play(0)), (300.0, next)], 1200.0);
            went.stops(&[]);
            assert!(went.hits(ONE, A).len() > 15, "it plays on: {went:?}");
        }
    }
}

#[test]
fn a_follow_action_into_another_clip_fires_nothing() {
    use FollowAction::*;
    for delay in [0.0, -100.0, 100.0] {
        for action in [Next, PlayAgain, Jump(SceneId(3)), NoAction] {
            for by_scene in [false, true] {
                let mut project = set(delay);
                if by_scene {
                    scene_follow(&mut project, 1, action, 960);
                } else {
                    clip_follow(&mut project, 0, action, 960);
                }
                run(project, vec![(0.0, scene(1))], 1200.0).stops(&[]);
            }
        }
    }
}

#[test]
fn a_launch_after_a_stop_for_the_same_beat_is_a_replacement() {
    for delay in [0.0, -100.0, 100.0] {
        let mut project = set(delay);
        project.global_quantisation = GRID;
        let steps = vec![(0.0, play(0)), (300.0, stop()), (310.0, play(1))];
        let went = run(project.clone(), steps, 1200.0);
        went.stops(&[]);
        // The other way round, the stop has the last word.
        let steps = vec![(0.0, play(0)), (300.0, play(1)), (310.0, stop())];
        run(project, steps, 1200.0).stops(&[BEAT + f64::max(delay, 0.0)]);
    }
}

// The stops.

#[test]
fn a_stop_by_hand_fires_where_it_lands() {
    let all = || press(SchedulerCommand::StopAll);
    let group = || press(SchedulerCommand::StopGroup(GROUP));
    for (grid, at) in [(GlobalQuantisation::None, 300.0), (GRID, BEAT)] {
        for press in [stop(), all(), group(), play(2), scene(3)] {
            let mut project = set(0.0);
            project.global_quantisation = grid;
            let mut track = Track::new_group(GROUP, "g", project.scenes.len());
            track.colour = LIVE_CLIP_PALETTE[0];
            project.insert_group(track, &[ONE]);
            // An empty slot, with its stop button.
            project[ONE].slots[2].clip = None;
            let went = run(project, vec![(0.0, play(0)), (300.0, press)], 1200.0);
            went.stops(&[at]);
            went.follow_the_last_hit(A, 0);
        }
    }
}

#[test]
fn a_second_press_of_stop_fires_nothing_more() {
    for grid in [GlobalQuantisation::None, GRID] {
        let mut project = set(0.0);
        project.global_quantisation = grid;
        let steps = vec![
            (0.0, play(0)),
            (300.0, stop()),
            (320.0, stop()),
            (700.0, stop()),
        ];
        let at = if grid == GRID { BEAT } else { 300.0 };
        run(project, steps, 1200.0).stops(&[at]);
    }
}

#[test]
fn a_follow_actions_stop_fires_on_its_beat() {
    for delay in [0.0, -100.0, 100.0] {
        for by_scene in [false, true] {
            let mut project = set(delay);
            if by_scene {
                scene_follow(&mut project, 1, FollowAction::Stop, 960);
            } else {
                clip_follow(&mut project, 0, FollowAction::Stop, 960);
            }
            let went = run(project, vec![(0.0, scene(1))], 1200.0);
            went.stops(&[BEAT + f64::max(delay, 0.0)]);
            went.follow_the_last_hit(A, 0);
        }
    }
}

/// A scene's follow action into a row that stops the track, with a stop button or a clip that is off.
#[test]
fn a_scene_that_stops_the_track_fires_on_its_beat() {
    for early in [false, true] {
        for off in [false, true] {
            let mut project = set(0.0);
            // Another track's lead carries the scene out ahead for them all.
            project[TWO].delay_ms = if early { -100.0 } else { 0.0 };
            scene_follow(&mut project, 1, FollowAction::Next, 960);
            if off {
                clip(&mut project, ONE, 1).active = false;
            } else {
                project[ONE].slots[1].clip = None;
            }
            run(project, vec![(0.0, scene(1))], 1200.0).stops(&[BEAT]);
        }
    }
}

#[test]
fn the_transports_stop_fires_at_once_and_a_second_one_not() {
    let transport = || press(SchedulerCommand::Stop);
    for delay in [0.0, -100.0, 100.0] {
        let steps = vec![
            (0.0, play(0)),
            (300.0, transport()),
            (400.0, transport()),
            (500.0, press(SchedulerCommand::Play)),
            (800.0, transport()),
        ];
        let late = f64::max(delay, 0.0);
        let went = run(set(delay), steps, 1200.0);
        // Play starts the clip again, so the next Stop is a stop again.
        went.stops(&[300.0 + late, 800.0 + late]);
    }
}

#[test]
fn a_playing_clip_turned_off_deleted_or_moved_away_fires_at_once() {
    let off = || edit(|p| clip(p, ONE, 0).active = false);
    let deleted = || edit(|p| p[ONE].slots[0].clip = None);
    let moved = || {
        edit(|p| {
            let mut gone = p[ONE].slots[0].clip.take().unwrap();
            gone.events.clear();
            p[TWO].slots[0].clip = Some(gone);
        })
    };
    for change in [off(), deleted(), moved()] {
        let went = run(set(0.0), vec![(0.0, play(0)), (300.0, change)], 1200.0);
        went.stops(&[300.0]);
    }
    // The clip played from a slot of its own track is the same clip.
    let along = edit(|p| p[ONE].slots.swap(0, 2));
    run(set(0.0), vec![(0.0, play(0)), (300.0, along)], 1200.0).stops(&[]);
    // With the track or the list gone, nothing is left to fire.
    let track = edit(|p| p.tracks.retain(|track| track.id != ONE));
    let device = edit(|p| {
        p[ONE].devices.retain(|device| device.id != LIST);
        p[ONE].slots[0].clip = None;
    });
    for change in [track, device] {
        run(set(0.0), vec![(0.0, play(0)), (300.0, change)], 1200.0).stops(&[]);
    }
}

#[test]
fn a_deactivated_clip_launched_stops_the_track_on_its_beat() {
    for (grid, at) in [(GlobalQuantisation::None, 300.0), (GRID, BEAT)] {
        let mut project = set(0.0);
        project.global_quantisation = grid;
        clip(&mut project, ONE, 1).active = false;
        let steps = vec![(0.0, play(0)), (300.0, play(1))];
        run(project, steps, 1200.0).stops(&[at]);
    }
}

#[test]
fn a_clip_that_ends_fires_at_its_end() {
    for delay in [0.0, -100.0, 100.0] {
        let mut project = set(delay);
        once(clip(&mut project, ONE, 0));
        let went = run(project, vec![(0.0, play(0))], 1600.0);
        went.stops(&[BEAT + f64::max(delay, 0.0)]);
        went.follow_the_last_hit(A, 0);
    }
}

/// Its own follow action, a scene's, or a launch by hand waiting for that beat takes over from it. One that
/// waits for a later beat doesn't.
#[test]
fn a_clip_that_ends_as_another_starts_fires_nothing() {
    for delay in [0.0, -100.0, 100.0] {
        for next in 0..4 {
            let mut project = set(delay);
            once(clip(&mut project, ONE, 0));
            let mut steps = vec![(0.0, scene(1))];
            match next {
                0 => clip_follow(&mut project, 0, FollowAction::Next, 960),
                1 => scene_follow(&mut project, 1, FollowAction::Next, 960),
                _ => {
                    let line = if next == 2 {
                        QuantisationValue::Note(NoteValue::Quarter)
                    } else {
                        QuantisationValue::Note(NoteValue::Half)
                    };
                    let line = LaunchQuantisation::Value(line);
                    clip(&mut project, ONE, 1).quantisation = line;
                    steps.push((300.0, play(1)));
                }
            }
            let went = run(project, steps, 1300.0);
            let gap = [BEAT + f64::max(delay, 0.0)];
            went.stops(if next == 3 { &gap } else { &[] });
            assert!(went.hits(ONE, A).iter().any(|hit| hit.1 == 1));
        }
    }
}

// Never for a clip that hasn't played.

#[test]
fn a_waiting_clip_cancelled_fires_nothing() {
    let transport = || press(SchedulerCommand::Stop);
    let deleted = || edit(|p| p[ONE].slots[1].clip = None);
    let off = || edit(|p| clip(p, ONE, 1).active = false);
    for delay in [0.0, -100.0, 100.0] {
        for cancel in [stop(), transport(), deleted(), off()] {
            let mut project = set(delay);
            project.global_quantisation = GRID;
            let other = press(SchedulerCommand::Launch(TWO, 0));
            let steps = vec![(0.0, other), (300.0, play(1)), (320.0, cancel)];
            run(project, steps, 1200.0).stops(&[]);
        }
    }
}

/// Track 1 plays on when the clip waiting to replace its own is cancelled, except that a waiting clip
/// turned off or deleted leaves the stop at its beat, as it did.
#[test]
fn a_clip_whose_successor_goes_stops_where_it_would_have_been_replaced() {
    for delay in [0.0, 100.0] {
        for deleted in [false, true] {
            let mut project = set(delay);
            project.global_quantisation = GRID;
            let gone = edit(move |p| match deleted {
                true => p[ONE].slots[1].clip = None,
                false => clip(p, ONE, 1).active = false,
            });
            let steps = vec![(0.0, play(0)), (300.0, play(1)), (320.0, gone)];
            let went = run(project, steps, 1200.0);
            went.stops(&[BEAT + delay]);
            went.follow_the_last_hit(A, 0);
        }
    }
    let mut project = set(0.0);
    project.global_quantisation = GRID;
    let cancel = press(SchedulerCommand::CancelSceneLaunch);
    let steps = vec![(0.0, play(0)), (300.0, scene(2)), (320.0, cancel)];
    run(project, steps, 1200.0).stops(&[]);
}

// Early tracks, whose follow actions are carried out ahead of the beat.

/// Follow Actions off in the stretch between the action and its beat takes the stop back; on time
/// or by another's lead, for a clip's and a scene's. Once the stop has landed it stands.
#[test]
fn a_stop_taken_back_never_fires() {
    for early in [ONE, TWO] {
        for by_scene in [false, true] {
            if early == TWO && !by_scene {
                // A clip's own action on a track that isn't early is never ahead.
                continue;
            }
            for (off, expected) in [(450.0, &[][..]), (510.0, &[BEAT][..])] {
                let mut project = set(0.0);
                project[early].delay_ms = -100.0;
                if by_scene {
                    scene_follow(&mut project, 1, FollowAction::Stop, 960);
                } else {
                    clip_follow(&mut project, 0, FollowAction::Stop, 960);
                }
                let switch = press(SchedulerCommand::SetFollowActionsEnabled(false));
                let went = run(project, vec![(0.0, scene(1)), (off, switch)], 1200.0);
                went.stops(expected);
            }
        }
    }
}

/// A stop by hand for a beat before a scene's that has gone ahead: the track is silent between them. The
/// stop is told where it lands, whatever the scene does there after it.
#[test]
fn a_stop_with_a_launch_waiting_after_it_fires_once() {
    for next in 0..3 {
        let mut project = set(0.0);
        project.global_quantisation = GRID;
        project[TWO].delay_ms = -400.0;
        let after = if next == 2 {
            FollowAction::Stop
        } else {
            FollowAction::Next
        };
        scene_follow(&mut project, 1, after, 960);
        if next == 1 {
            project[ONE].slots[1].clip = None;
        }
        let went = run(project, vec![(0.0, scene(1)), (50.0, stop())], 1200.0);
        went.stops(&[250.0]);
        let on = went.hits(ONE, A).iter().any(|hit| hit.1 == 1);
        assert_eq!(on, next == 0, "{went:?}");
    }
}

/// The clip already ends at 250 ms, where another was to take over before it was deleted, as a scene's action
/// for 500 goes ahead at 100: that is no stop yet.
#[test]
fn an_action_carried_out_ahead_tells_no_stop_still_to_come() {
    let mut project = set(0.0);
    project.global_quantisation = GRID;
    project[TWO].delay_ms = -400.0;
    scene_follow(&mut project, 1, FollowAction::Stop, 960);
    let deleted = edit(|p| p[ONE].slots[1].clip = None);
    let steps = vec![(0.0, scene(1)), (50.0, play(1)), (60.0, deleted)];
    run(project, steps, 1200.0).stops(&[250.0]);
}

/// The early track's message goes on the beat itself: after its last hit, which went early, and late by
/// that much for the receiver.
#[test]
fn an_early_tracks_message_goes_on_the_beat() {
    for delay in [-100.0, -30.0] {
        let mut project = set(delay);
        project.global_quantisation = GRID;
        let went = run(project, vec![(0.0, play(0)), (300.0, stop())], 1200.0);
        went.stops(&[BEAT]);
        let last = went.hits(ONE, A).last().unwrap().0;
        assert!((last - (BEAT - STEP + delay)).abs() < 0.3, "{last}");
    }
}

// Where it goes, and when on each Output.

#[test]
fn each_output_hears_it_by_its_own_delay_after_the_last_hit() {
    for delay in [0.0, 40.0, 700.0] {
        let mut project = set(delay);
        project[ONE].route = Route::Outputs(vec![A, B]);
        let mut other = Track::new_output(B, "other", "127.0.0.1", 9998);
        other.delay_ms = 250.0;
        project.outputs.push(other);
        let went = run(project, vec![(0.0, play(0)), (290.0, stop())], 1600.0);
        for (output, late) in [(A, delay), (B, delay + 250.0)] {
            let stops = went.stops_on(ONE, output);
            assert!(
                matches!(stops[..], [at] if (at - (290.0 + late)).abs() < 0.3),
                "{output:?}: {stops:?}"
            );
            went.follow_the_last_hit(output, 0);
        }
    }
}

/// Every list on the track, in the chain's order, and each track for itself.
#[test]
fn every_marked_row_of_the_track_fires_and_no_other_tracks() {
    let mut project = set(0.0);
    let second = DeviceId(901);
    project[ONE].devices.push(list(second));
    project[TWO].devices.push(list(DeviceId(902)));
    let went = run(project, vec![(0.0, scene(1)), (300.0, stop())], 700.0);
    let rows = |track| {
        let own = went.0.iter().filter(move |w| w.1 == track);
        own.filter(|w| matches!(w.3, What::Row(_))).count()
    };
    assert_eq!((rows(ONE), rows(TWO)), (4, 0));
}

/// The marks as they stand when the track stops, not as they were at the launch.
#[test]
fn a_row_marked_or_unmarked_as_the_clip_plays_counts_at_the_stop() {
    let mark = |on: bool| {
        edit(move |p| {
            let list = p[ONE].devices.last_mut().unwrap();
            for row in &mut list.triggers_mut().unwrap().entries[1..3] {
                row.on_stop = on;
            }
        })
    };
    let mut plain = set(0.0);
    let Edit(unmark) = mark(false) else {
        unreachable!()
    };
    unmark(&mut plain);
    let steps = |on| vec![(0.0, play(0)), (100.0, mark(on)), (300.0, stop())];
    run(plain, steps(true), 700.0).stops(&[300.0]);
    run(set(0.0), steps(false), 700.0).stops(&[]);
}

// An end with no event of its own to find it by.

/// A clip that ends while its track is muted, or another is soloed, ends there: nothing is left to tell when the
/// track is heard again, nor when another clip starts.
#[test]
fn a_clip_that_ends_unheard_fires_nothing_later() {
    let mute = |on: bool| edit(move |p| p[ONE].mixer.active = !on);
    let solo = |on: bool| edit(move |p| p[TWO].mixer.solo = on);
    for delay in [0.0, -100.0, 100.0] {
        for (off, on) in [(mute(true), mute(false)), (solo(true), solo(false))] {
            let mut project = set(delay);
            once(clip(&mut project, ONE, 0));
            let steps = vec![(0.0, play(0)), (200.0, off), (900.0, on), (1000.0, play(1))];
            let went = run(project, steps, 1300.0);
            went.stops(&[]);
            assert!(went.hits(ONE, A).iter().any(|hit| hit.1 == 1));
        }
    }
}

/// An edit moves the clip's end back past the last change of tempo, where the clock maps no beat any more: the
/// clip is over, and the edit is the stop. The clip that starts later is no second one.
#[test]
fn an_end_moved_to_before_a_change_of_tempo_fires_at_the_edit() {
    for delay in [0.0, 100.0] {
        let mut project = set(delay);
        let long = clip(&mut project, ONE, 0);
        once(long);
        set_end(long, 8 * 960);
        let tempo = press(SchedulerCommand::SetTempo(Tempo::new(121.0).unwrap()));
        let shorten = edit(|p| set_end(clip(p, ONE, 0), 2 * 960));
        let steps = vec![
            (0.0, play(0)),
            (1500.0, tempo),
            (1700.0, shorten),
            (2100.0, play(1)),
        ];
        run(project, steps, 2700.0).stops(&[1700.0 + delay]);
    }
}

fn set_end(clip: &mut Clip, end: u64) {
    clip.end = BeatTime(end);
    clip.loop_end = BeatTime(end);
}

// What comes between a stop and its message.

/// The message keeps its time when Play comes before it has gone, and goes ahead of what plays again.
#[test]
fn play_before_a_delayed_message_has_gone_leaves_it_to_go() {
    let steps = vec![
        (0.0, play(0)),
        (300.0, press(SchedulerCommand::Stop)),
        (350.0, press(SchedulerCommand::Play)),
    ];
    let went = run(set(100.0), steps, 900.0);
    went.stops(&[400.0]);
    let again = went.hits(ONE, A).into_iter().find(|hit| hit.0 > 401.0);
    assert!((again.unwrap().0 - 450.0).abs() < 0.3, "{went:?}");
}

/// A second Stop rewinds the clock to before the first, while the clip is still held for its delayed hits. An
/// edit then brings back no clip whose end has come, and nothing is told again.
#[test]
fn an_edit_after_a_second_stop_tells_nothing_again() {
    let changes: [fn(&mut Project); 2] = [
        |p| p[ONE].delay_ms = 900.0,
        |p| clip(p, ONE, 0).events.truncate(2),
    ];
    for change in changes {
        let steps = vec![
            (0.0, play(0)),
            (600.0, press(SchedulerCommand::Stop)),
            (700.0, press(SchedulerCommand::Stop)),
            (800.0, edit(change)),
        ];
        run(set(1000.0), steps, 2600.0).stops(&[1600.0]);
    }
}

/// Cancel Scene Launch takes back a scene's Stop that has gone ahead of its beat.
#[test]
fn a_scenes_stop_cancelled_before_its_beat_never_fires() {
    for (at, expected) in [(450.0, &[][..]), (510.0, &[BEAT][..])] {
        let mut project = set(-100.0);
        scene_follow(&mut project, 1, FollowAction::Stop, 960);
        let cancel = press(SchedulerCommand::CancelSceneLaunch);
        let steps = vec![(0.0, scene(1)), (at, cancel)];
        run(project, steps, 1200.0).stops(expected);
    }
}

// A command that waits for the hits due just after it, on the worker's own loop in real time.

/// A Stop comes less than 2 ms before a waiting clip's beat, and is held while the clip's first hit goes. It
/// drops that clip as of when it came, and the track stops all the same: with another clip playing up to
/// the beat, or none.
#[test]
fn a_stop_held_past_a_clips_first_hit_fires() {
    use qtable_test_support::TestReceiver;
    for replaces in [true, false] {
        // Four of the clip before, up to the beat, and the first of the one that waits.
        let hits = if replaces { 5 } else { 1 };
        let mut held = 0;
        for _ in 0..12 {
            let receiver = TestReceiver::bind().unwrap();
            let mut project = set(0.0);
            project.global_quantisation = GRID;
            let destination = project.outputs[0].output.as_mut().unwrap();
            destination.destination.port = receiver.addr().port();
            let (started, start) = mpsc::channel();
            let handle = spawn_running(
                project,
                Duration::from_millis(12),
                measurements::Diagnostics::packets(false),
                |_, _| None,
                move |mut worker| {
                    let t0 = Instant::now();
                    let first = if replaces {
                        SchedulerCommand::Launch(ONE, 0)
                    } else {
                        SchedulerCommand::Play
                    };
                    for command in [first, SchedulerCommand::Launch(ONE, 1)] {
                        worker.on_command(command.enqueued(t0), t0 + Duration::from_micros(1));
                    }
                    started.send(t0).unwrap();
                    worker.run();
                },
            )
            .unwrap();
            let beat = start.recv().unwrap() + Duration::from_millis(250);
            while Instant::now() < beat - Duration::from_micros(1200) {
                std::hint::spin_loop();
            }
            handle.send(SchedulerCommand::Stop).unwrap();
            let in_time = Instant::now() < beat;
            // The rows are the last to come; without them, a second is time enough on a busy machine.
            let mut came: Vec<String> = Vec::new();
            while came.last().is_none_or(|last| last != "/quiet")
                && let Ok(more) = receiver.wait_for_messages(1, Duration::from_secs(1))
            {
                came.extend(more.into_iter().map(|(_, message)| message.addr));
            }
            let count = |address: &str| came.iter().filter(|a| *a == address).count();
            // On a busy machine the Stop may come too late to be held.
            if !in_time || count("/e0") != hits {
                continue;
            }
            held += 1;
            assert_eq!(came[hits..], ["/dark", "/quiet"], "replaces {replaces}");
            if held == 3 {
                break;
            }
        }
        // The next test asks the same of the check itself, at times of its own.
        if held == 0 {
            eprintln!("replaces {replaces}: no Stop came in time to be held, so nothing was tried");
        }
    }
}

/// The same, asked of the check itself: a command as of 1.5 ms before a beat, applied just after it. What
/// started on the beat has played; what is only cut off there still plays as of the command, and its own
/// event tells its end, after its last hits.
#[test]
fn a_held_command_counts_starts_as_of_now_and_ends_as_of_when_it_came() {
    for (deletes, told) in [(false, 2), (true, 0)] {
        let mut project = set(0.0);
        project.global_quantisation = GRID;
        let start = Instant::now() - Duration::from_millis(501);
        let came = start + Duration::from_micros(498_500);
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planner = Planner::new(project, Duration::ZERO).unwrap();
        planner.launch_at(ONE, 0, BeatTime::ZERO).unwrap();
        planner.launch_at(ONE, 1, BeatTime(960)).unwrap();
        let mut watch = on_stop::Watch::default();
        if !deletes {
            // The clip before went as the next one took over.
            planner.voices.retain(|voice| voice.slot == 1);
        }
        let moment = watch.at_command(&planner, &clock, came);
        if deletes {
            let mut project = (*planner.project).clone();
            project[ONE].slots[1].clip = None;
            planner.update_project(project, &clock, came).unwrap();
        } else {
            planner.stop_transport(&clock, came);
        }
        assert_eq!(
            watch.stopped(&planner, moment).len(),
            told,
            "deletes {deletes}"
        );
    }
}

// A thread held up takes what it missed in order: still one message a stop.

#[test]
fn a_command_that_comes_before_a_missed_stop_is_taken_fires_it_once() {
    let commands = || {
        [
            (
                "tempo",
                press(SchedulerCommand::SetTempo(Tempo::new(121.0).unwrap())),
            ),
            ("transport", press(SchedulerCommand::Stop)),
            ("stop", stop()),
        ]
    };
    // The clip has ended, or a stop or the place of a clip since deleted has come due, at 500, and at 503
    // none has been taken.
    for due in ["end", "stop", "deleted"] {
        for delay in [0.0, 100.0] {
            for (name, command) in commands() {
                let mut project = set(delay);
                project.global_quantisation = GRID;
                let mut steps = vec![(0.0, play(0))];
                match due {
                    "end" => once(clip(&mut project, ONE, 0)),
                    "stop" => steps.push((300.0, stop())),
                    _ => {
                        steps.push((300.0, play(1)));
                        steps.push((310.0, edit(|p| p[ONE].slots[1].clip = None)));
                    }
                }
                steps.push((498.0, Stall));
                steps.push((503.0, command));
                let told = run(project, steps, 1500.0).stops_on(ONE, A);
                assert!(
                    matches!(told[..], [at] if (499.0..505.0).contains(&(at - delay))),
                    "{due} due, then {name}, delay {delay}: told at {told:?}"
                );
            }
        }
    }
}

// A set with no marked row.

/// The hits are the same with the rows marked and not, and unmarked they fire nothing.
#[test]
fn unmarked_rows_leave_playback_as_it_was() {
    let steps = || {
        vec![
            (0.0, scene(1)),
            (300.0, play(1)),
            (610.0, stop()),
            (800.0, scene(2)),
            (900.0, press(SchedulerCommand::Stop)),
        ]
    };
    for delay in [0.0, -100.0, 100.0] {
        let marked = set(delay);
        let mut plain = marked.clone();
        let triggers = plain[ONE].devices.last_mut().unwrap();
        for row in &mut triggers.triggers_mut().unwrap().entries {
            row.on_stop = false;
        }
        let (marked, plain) = (run(marked, steps(), 1300.0), run(plain, steps(), 1300.0));
        plain.stops(&[]);
        let late = f64::max(delay, 0.0);
        marked.stops(&[610.0 + late, 900.0 + late]);
        for track in [ONE, TWO] {
            assert_eq!(marked.hits(track, A), plain.hits(track, A));
        }
    }
}

// Half and Double Speed while the clip plays.

/// A clip that plays once goes on from its place, so its end moves: the rows fire once, at the new end, after
/// its last hit. A press once it is over tells nothing again.
#[test]
fn a_change_of_speed_moves_the_end_and_its_one_message() {
    use SpeedChange::{Double, Half};
    // The presses, and the end they give: what was left at each, twice or half as long.
    let cases: [(&[(f64, SpeedChange)], f64); 7] = [
        (&[(200.0, Half)], 800.0),
        (&[(200.0, Double)], 350.0),
        (&[(200.0, Half), (250.0, Double)], 525.0),
        (&[(200.0, Double), (250.0, Half)], 450.0),
        (&[(200.0, Half), (250.0, Half)], 1350.0),
        (&[(550.0, Half)], BEAT),
        (&[(550.0, Double)], BEAT),
    ];
    for delay in [0.0, 100.0, -100.0] {
        for (presses, end) in cases {
            let mut project = set(delay);
            once(clip(&mut project, ONE, 0));
            let presses = presses.iter().map(|&(at, change)| (at, Speed(change)));
            let steps = std::iter::once((0.0, play(0))).chain(presses).collect();
            let went = run(project, steps, 2000.0);
            went.stops(&[end + f64::max(delay, 0.0)]);
            went.follow_the_last_hit(A, 0);
            assert_eq!(went.hits(ONE, A).len(), 8, "{delay} {end}: {went:?}");
        }
    }
}

/// Another clip waits to take over just as the first ends. At Double the first ends before that, and the
/// track stops until then; at Half it is cut off as the other starts, which is no stop.
#[test]
fn a_change_of_speed_opens_or_closes_the_gap_before_a_waiting_clip() {
    for legato in [false, true] {
        for (change, stops) in [
            (SpeedChange::Double, &[387.5][..]),
            (SpeedChange::Half, &[]),
        ] {
            let mut project = set(0.0);
            project.global_quantisation = GRID;
            once(clip(&mut project, ONE, 0));
            clip(&mut project, ONE, 1).legato = legato;
            let steps = vec![(0.0, play(0)), (260.0, play(1)), (275.0, Speed(change))];
            let went = run(project, steps, 1200.0);
            went.stops(stops);
            let hits = went.hits(ONE, A);
            let next: Vec<_> = hits.iter().filter(|hit| hit.1 == 1).collect();
            // Legato takes over from a clip that lasts so long: at Half that one stands 528 ticks into its
            // loop by then, 72 before a hit.
            let (first, count) = match (legato, change) {
                (true, SpeedChange::Half) => (BEAT + 37.5, 11),
                _ => (BEAT, 12),
            };
            assert!(
                (next[0].0 - first).abs() < 0.3,
                "{legato} {change:?}: {went:?}"
            );
            assert_eq!(next.len(), count, "{legato} {change:?}: {went:?}");
        }
    }
}

/// Stop pressed twice, back at the start, with hits still held by a delay: a press then starts nothing again,
/// tells no second stop, and what was held still goes.
#[test]
fn a_change_of_speed_after_a_second_stop_tells_nothing_again() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        for looping in [false, true] {
            let mut project = set(200.0);
            clip(&mut project, ONE, 0).looping = looping;
            let halt = || press(SchedulerCommand::Stop);
            let steps = vec![
                (0.0, play(0)),
                (300.0, halt()),
                (310.0, halt()),
                (320.0, Speed(change)),
            ];
            let went = run(project, steps, 1500.0);
            went.stops(&[500.0]);
            let times: Vec<_> = went.hits(ONE, A).iter().map(|hit| hit.0).collect();
            assert_eq!(times.len(), 5, "{change:?} {looping}: {went:?}");
            for (n, at) in times.iter().enumerate() {
                assert!((at - 200.0 - n as f64 * STEP).abs() < 0.3, "{times:?}");
            }
        }
    }
}
