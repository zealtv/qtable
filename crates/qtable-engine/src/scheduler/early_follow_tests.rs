//! Follow actions on tracks that send early: carried out ahead of the beat by as much, and what they do
//! still falls on the beat. Every hit's time and every silence, through the worker's steps.
use super::commands::{Io, apply};
use super::*;
use crate::model::*;

/// The follow action's beat, in ms: beat 1 at 120 BPM.
const BEAT: f64 = 500.0;
/// Halfway through the 100 ms an early track goes ahead by.
const STRETCH: f64 = 450.0;
/// Between two hits of a clip: 120 ticks.
const STEP: f64 = 62.5;
const EARLY: TrackId = TrackId(1);
const ON_TIME: TrackId = TrackId(2);
const A: TrackId = TrackId(201);
const B: TrackId = TrackId(202);

/// Three scenes. Track 1 sends 100 ms early and track 2 on time, to Output A, each with a clip of eight
/// hits a beat in every scene. No launch grid.
fn set() -> Project {
    let mut project = super::tests::project(-100.0, true);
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
    let mut second = super::tests::copy_track(&project.tracks[0], ON_TIME);
    second.delay_ms = 0.0;
    for slot in &mut second.slots {
        slot.clip.as_mut().unwrap().id.0 += 10;
    }
    project.tracks.push(second);
    project
}

fn clip(project: &mut Project, track: TrackId, slot: usize) -> &mut Clip {
    project[track].slots[slot].clip.as_mut().unwrap()
}

/// The clip in `slot` of `track` does `action` after `ticks`.
fn clip_follow(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    action: FollowAction,
    ticks: u64,
) {
    let follow = &mut clip(project, track, slot).follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = action;
    follow.linked = false;
    follow.time = BeatTime(ticks);
}

/// Scene `scene`, from 1, does `action` after `ticks`.
fn scene_follow(project: &mut Project, scene: usize, action: FollowAction, ticks: u64) {
    let follow = &mut project.scenes[scene - 1].follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = action;
    follow.time = BeatTime(ticks);
}

/// A scene's follow action at `BEAT` into scene 2, or both tracks' own into slot 1.
fn into_the_second(by_scene: bool) -> Project {
    let mut project = set();
    let next = FollowAction::Jump(SceneId(2));
    if by_scene {
        scene_follow(&mut project, 1, next, 960);
    } else {
        for track in [EARLY, ON_TIME] {
            clip_follow(&mut project, track, 0, next, 960);
        }
    }
    project
}

struct Rig {
    planner: Planner,
    clock: InternalClock,
    stages: output_stage::OutputStages,
    sender: OscSender,
    tx: EventSink,
    events: Receiver<SchedulerEvent>,
    resolver: Resolver,
    reaper: reaper::Reaper,
    oneshots: oneshots::Queue,
    streams: streams::Streams,
    start: Instant,
    /// Quarters of a millisecond taken.
    steps: u32,
    /// What is planned and still to go, and until when an empty plan stands.
    pending: VecDeque<DueEvent>,
    quiet_until: Instant,
    /// When each hit went, in ms from the start: its track, its Output and its clip's slot.
    sent: Vec<(f64, TrackId, TrackId, usize)>,
    silent: Vec<(f64, TrackId)>,
    /// The most voices held at once.
    voices: usize,
}

impl Rig {
    /// Scene 1 launched on a stopped transport.
    fn new(project: Project) -> Self {
        project.validate().unwrap();
        let start = Instant::now();
        let planner = Planner::new(project, Duration::from_millis(12)).unwrap();
        let project = &planner.project;
        let clock = InternalClock::new(project.tempo, project.time_signature);
        let controls = parameter_controls::controls(project);
        let stages = output_stage::OutputStages::new(project, controls, start);
        let (queue, events) = mpsc::sync_channel(1024);
        let mut rig = Self {
            planner,
            clock,
            stages,
            sender: OscSender::new().unwrap(),
            tx: EventSink::new(queue),
            events,
            resolver: Resolver::spawn(CommandSender::channel().0).unwrap(),
            reaper: reaper::Reaper::spawn().unwrap(),
            oneshots: Default::default(),
            streams: streams::Streams::new(streams::channel().1),
            start,
            steps: 0,
            pending: VecDeque::new(),
            quiet_until: start,
            sent: vec![],
            silent: vec![],
            voices: 0,
        };
        rig.command(SchedulerCommand::LaunchScene(SceneId(1)));
        rig
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_micros(250) * self.steps
    }

    fn ms(&self) -> f64 {
        f64::from(self.steps) / 4.0
    }

    /// Up to `until` ms, in the worker's order at every quarter of a millisecond: settle, plan once
    /// nothing planned is left, then consume what is due, automation synced where the worker syncs it.
    fn run(mut self, until: f64) -> Self {
        while self.ms() < until {
            let now = self.now();
            self.planner.settle(&mut self.clock, now);
            loop {
                if self.pending.is_empty() && now >= self.quiet_until {
                    self.pending = self.planner.plan(&self.clock, now).into();
                    if self.pending.is_empty() {
                        self.quiet_until = now + self.planner.lookahead;
                    }
                }
                let Some(event) = self.pending.pop_front_if(|event| event.at <= now) else {
                    break;
                };
                if let PlannedAction::Send { output, .. } = event.action {
                    let voice = self.planner.voices.iter().find(|v| v.id == event.voice);
                    let voice = voice.unwrap();
                    let hit = (self.ms(), voice.track, output, voice.slot);
                    self.sent.push(hit);
                }
                let (silent, error) = self.planner.consume_with_error(&event);
                assert!(error.is_none(), "{error:?}");
                let at = self.ms();
                self.silent
                    .extend(silent.into_iter().map(|track| (at, track)));
                let adopted = self.planner.adopt_transport_change(&mut self.clock);
                if adopted
                    || self
                        .stages
                        .automation_changes(&self.planner, &self.clock, event.at)
                {
                    self.stages
                        .sync_automation(&self.planner, &self.clock, event.at);
                }
                self.voices = self.voices.max(self.planner.voices.len());
            }
            self.steps += 1;
        }
        self
    }

    fn command(&mut self, command: SchedulerCommand) {
        let now = self.now();
        self.pending.clear();
        self.quiet_until = now;
        let io = Io {
            sender: &mut self.sender,
            tx: &mut self.tx,
            resolver: &self.resolver,
            reaper: &self.reaper,
            oneshots: &mut self.oneshots,
            streams: &mut self.streams,
            activity: &Default::default(),
        };
        let (planner, clock) = (&mut self.planner, &mut self.clock);
        assert!(apply(command, now, planner, clock, &mut self.stages, io));
        let error = |e: &SchedulerEvent| matches!(e, SchedulerEvent::Error(_));
        assert!(!self.events.try_iter().any(|e| error(&e)));
    }

    /// `run` to halfway through the stretch, then `command`.
    fn pressed(project: Project, command: SchedulerCommand) -> Self {
        let mut rig = Self::new(project).run(STRETCH);
        rig.command(command);
        rig
    }

    fn hits_to(&self, track: TrackId, output: TrackId) -> Vec<(f64, usize)> {
        let own = self.sent.iter().filter(|s| (s.1, s.2) == (track, output));
        own.map(|&(at, _, _, slot)| (at, slot)).collect()
    }

    /// `track` sent to `output`, `delay` ms from the beat, each hit of what `plays` says, and nothing
    /// else: the clip in a slot, or none, from each ms on. A hit due before `from` ms may go late.
    #[track_caller]
    fn played(
        &self,
        (track, output, delay): (TrackId, TrackId, f64),
        plays: &[(f64, Option<usize>)],
    ) {
        let hits = (0..).map(|n| f64::from(n) * STEP);
        let expected: Vec<_> = hits
            .take_while(|at| at + delay < self.ms() - 0.5)
            .filter_map(|at| {
                let (_, slot) = plays.iter().rev().find(|(from, _)| at >= *from)?;
                Some(((at + delay).max(0.0), (*slot)?))
            })
            .collect();
        let sent = self.hits_to(track, output);
        let right = sent.len() == expected.len()
            && (sent.iter().zip(&expected)).all(|(a, b)| a.1 == b.1 && (a.0 - b.0).abs() < 0.3);
        assert!(right, "{track:?}:\nsent {sent:?}\nnot  {expected:?}");
    }

    #[track_caller]
    fn silent_at(&self, expected: &[(f64, TrackId)]) {
        let right = self.silent.len() == expected.len()
            && (self.silent.iter().zip(expected))
                .all(|(a, b)| a.1 == b.1 && (a.0 - b.0).abs() < 0.3);
        assert!(right, "silent {:?}, not {expected:?}", self.silent);
    }
}

const TO_EARLY: (TrackId, TrackId, f64) = (EARLY, A, -100.0);
const TO_ON_TIME: (TrackId, TrackId, f64) = (ON_TIME, A, 0.0);
const CHANGED: [(f64, Option<usize>); 2] = [(0.0, Some(0)), (BEAT, Some(1))];
const STOPPED: [(f64, Option<usize>); 2] = [(0.0, Some(0)), (BEAT, None)];
const PLAYED_ON: [(f64, Option<usize>); 1] = [(0.0, Some(0))];

#[test]
fn an_early_track_changes_clips_early_and_the_others_on_the_beat() {
    for by_scene in [true, false] {
        let rig = Rig::new(into_the_second(by_scene)).run(900.0);
        rig.played(TO_EARLY, &CHANGED);
        rig.played(TO_ON_TIME, &CHANGED);
        rig.silent_at(&[]);
    }
}

/// Every follow action that chooses a clip, the track's group being its three slots.
#[test]
fn a_clips_own_follow_action_starts_the_next_early() {
    use FollowAction::*;
    for (action, slot) in [
        (PlayAgain, 0),
        (Next, 1),
        (Previous, 2),
        (Last, 2),
        (NoAction, 0),
    ] {
        let mut project = set();
        clip_follow(&mut project, EARLY, 0, action, 600);
        let rig = Rig::new(project).run(520.0);
        // 600 ticks are 312.5 ms, on the clips' own grid of hits: a new clip starts its beat there.
        rig.played(TO_EARLY, &[(0.0, Some(0)), (312.5, Some(slot))]);
        let launched = rig.planner.voices.iter().any(|v| v.launch == BeatTime(600));
        assert_eq!(launched, action != NoAction);
    }
}

// Stops: each waits for its beat.

#[test]
fn a_scenes_stop_waits_for_the_beat_on_every_track() {
    let mut project = set();
    scene_follow(&mut project, 1, FollowAction::Stop, 960);
    let rig = Rig::new(project).run(900.0);
    rig.played(TO_EARLY, &STOPPED);
    rig.played(TO_ON_TIME, &STOPPED);
    rig.silent_at(&[(BEAT, EARLY), (BEAT, ON_TIME)]);
}

/// A scene with a stop button, or a clip that is turned off, where the track without a delay plays.
#[test]
fn a_track_the_next_scene_stops_plays_up_to_the_beat() {
    for deactivated in [false, true] {
        let mut project = into_the_second(true);
        if deactivated {
            clip(&mut project, ON_TIME, 1).active = false;
        } else {
            project[ON_TIME].slots[1].clip = None;
        }
        let rig = Rig::new(project).run(900.0);
        rig.played(TO_EARLY, &CHANGED);
        rig.played(TO_ON_TIME, &STOPPED);
        rig.silent_at(&[(BEAT, ON_TIME)]);
    }
}

/// Its last hits go on time to the Output that isn't early.
#[test]
fn a_clips_stop_waits_for_the_beat_on_each_of_its_outputs() {
    let mut project = set();
    project.tracks.truncate(1);
    project[EARLY].delay_ms = 0.0;
    project[EARLY].route = Route::Outputs(vec![A, B]);
    project
        .outputs
        .push(Track::new_output(B, "on time", "127.0.0.1", 9998));
    project.outputs[0].delay_ms = -100.0;
    clip_follow(&mut project, EARLY, 0, FollowAction::Stop, 960);
    let rig = Rig::new(project).run(900.0);
    rig.played((EARLY, A, -100.0), &STOPPED);
    rig.played((EARLY, B, 0.0), &STOPPED);
    rig.silent_at(&[(BEAT, EARLY)]);
}

/// A press of Stop for a beat before the follow action's stands: the track is silent between them,
/// whether the scene then launches a clip on it, stops it or stops everything.
#[test]
fn a_stop_due_before_the_follow_action_still_comes_first() {
    // The transport runs on a grid of 1/8: a press at 200 ms stops at 250.
    let between = 250.0;
    for next in 0..3 {
        let mut project = into_the_second(true);
        project.global_quantisation = GRID;
        project[EARLY].delay_ms = -400.0;
        match next {
            0 => {}
            1 => project[ON_TIME].slots[1].clip = None,
            _ => scene_follow(&mut project, 1, FollowAction::Stop, 960),
        }
        let mut rig = Rig::new(project).run(50.0);
        rig.command(SchedulerCommand::StopTrack(ON_TIME));
        // 50 ms in, the 1/8 grid's next line is at 250: still to come when the action goes, at 100.
        let rig = rig.run(700.0);
        let after = (next == 0).then_some(1);
        rig.played(
            TO_ON_TIME,
            &[(0.0, Some(0)), (between, None), (BEAT, after)],
        );
    }
}

/// So does one for the action's own beat, where the scene's clip starts later by its own quantisation: as in a
/// set with no early track, where the stop is taken first. It is the hand's, so it stands when the action is
/// taken back.
#[test]
fn a_stop_on_the_actions_beat_stands_where_the_next_clip_starts_later() {
    let quarter = QuantisationValue::Note(NoteValue::Quarter);
    let half = QuantisationValue::Note(NoteValue::Half);
    let off = SchedulerCommand::SetFollowActionsEnabled(false);
    for (early, back) in [
        (false, None),
        (true, None),
        (true, Some(off)),
        (true, Some(SchedulerCommand::CancelSceneLaunch)),
    ] {
        let mut project = into_the_second(true);
        project.global_quantisation = GlobalQuantisation::Value(quarter);
        project[EARLY].delay_ms = if early { -400.0 } else { 0.0 };
        clip(&mut project, ON_TIME, 1).quantisation = LaunchQuantisation::Value(half);
        let mut rig = Rig::new(project).run(50.0);
        rig.command(SchedulerCommand::StopTrack(ON_TIME));
        let mut rig = rig.run(300.0);
        let after = back.is_none().then_some(1);
        if let Some(back) = back {
            rig.command(back);
        }
        let rig = rig.run(1400.0);
        let plays = [(0.0, Some(0)), (BEAT, None), (2.0 * BEAT, after)];
        rig.played(TO_ON_TIME, &plays);
    }
}

// Order: every follow action is still taken in the order of the beats.

/// The track that isn't early changes clip by its own follow action just before the scene's, or on the
/// same beat. The scene goes ahead of both beats, and still has the last word.
#[test]
fn a_clips_follow_action_before_the_scenes_leaves_the_scenes_launch_alone() {
    for ticks in [840, 960] {
        let mut project = into_the_second(true);
        clip_follow(&mut project, ON_TIME, 0, FollowAction::Last, ticks);
        let rig = Rig::new(project).run(900.0);
        let mut plays = CHANGED.to_vec();
        if ticks == 840 {
            plays.insert(1, (437.5, Some(2)));
        }
        rig.played(TO_ON_TIME, &plays);
    }
}

/// With no track early, a follow action is carried out on its beat as it always was: it is due then, its
/// Stop is immediate, and nothing waits.
#[test]
fn a_set_with_no_early_track_plans_as_before() {
    for scene in [true, false] {
        for action in [FollowAction::Jump(SceneId(2)), FollowAction::Stop] {
            let mut project = set();
            project[EARLY].delay_ms = 30.0;
            if scene {
                scene_follow(&mut project, 1, action, 960);
            } else {
                clip_follow(&mut project, ON_TIME, 0, action, 960);
            }
            let mut rig = Rig::new(project).run(BEAT - 5.0);
            assert_eq!(rig.planner.voices.len(), 2);
            let plan = rig.planner.plan(&rig.clock, rig.now());
            let beat = rig.clock.instant_at(BeatTime(960)).unwrap();
            let follow = |e: &&DueEvent| {
                use PlannedAction::*;
                matches!(e.action, Follow { due, .. } | SceneFollow { due, .. } if due == beat)
            };
            assert_eq!(plan.iter().find(follow).unwrap().at, beat);
            let stop = |e: &DueEvent| matches!(e.action, PlannedAction::StopTrack(_));
            assert!(!plan.iter().any(stop));
            rig = rig.run(BEAT + 1.0);
            assert!(rig.planner.stops.is_empty());
        }
    }
}

// A press halfway through the stretch, on a launch grid of a beat's half: its next line is the
// follow action's beat.

const GRID: GlobalQuantisation =
    GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Eighth));
const BAR: GlobalQuantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));

fn on_grid(by_scene: bool, grid: GlobalQuantisation) -> Project {
    let mut project = into_the_second(by_scene);
    project.global_quantisation = grid;
    project
}

impl Rig {
    /// The hits of the early track that went from 390 ms on, up to `until`.
    fn early_hits(&self, until: f64) -> Vec<(f64, usize)> {
        let mut hits = self.hits_to(EARLY, A);
        hits.retain(|(at, _)| (390.0..until).contains(at));
        hits
    }
}

#[test]
fn a_clip_launched_by_hand_in_the_stretch_replaces_the_queued_one() {
    for by_scene in [true, false] {
        for track in [EARLY, ON_TIME] {
            let by_hand = SchedulerCommand::Launch(track, 2);
            let rig = Rig::pressed(on_grid(by_scene, GRID), by_hand).run(700.0);
            let third = [(0.0, Some(0)), (BEAT, Some(2))];
            if track == ON_TIME {
                rig.played(TO_ON_TIME, &third);
                rig.played(TO_EARLY, &CHANGED);
            } else {
                // The queued clip's first hit had gone, and the hand's goes as soon as it can.
                let hits = [(400.0, 1), (450.0, 2), (462.5, 2), (525.0, 2)];
                assert_eq!(rig.early_hits(580.0), hits);
                rig.played(TO_ON_TIME, &CHANGED);
            }
        }
    }
}

/// On a grid whose next line is past the beat, the clip that plays goes on up to that line.
#[test]
fn a_clip_launched_by_hand_for_later_holds_too() {
    for by_scene in [true, false] {
        let by_hand = SchedulerCommand::Launch(EARLY, 2);
        let rig = Rig::pressed(on_grid(by_scene, BAR), by_hand).run(2100.0);
        let hits = [(400.0, 1), (450.0, 0), (462.5, 0), (525.0, 0)];
        assert_eq!(rig.early_hits(580.0), hits);
        assert_eq!(rig.hits_to(EARLY, A).last(), Some(&(2087.5, 2)));
        let last = rig.hits_to(EARLY, A).into_iter().rfind(|hit| hit.1 == 0);
        assert_eq!(last, Some((1837.5, 0)));
    }
}

#[test]
fn a_stop_in_the_stretch_holds() {
    use SchedulerCommand::*;
    for by_scene in [true, false] {
        for stop in [StopTrack(EARLY), StopTrack(ON_TIME), StopAll] {
            let all = matches!(stop, StopAll);
            let early = all || matches!(stop, StopTrack(EARLY));
            let rig = Rig::pressed(on_grid(by_scene, GRID), stop).run(700.0);
            if early {
                assert_eq!(rig.early_hits(700.0), [(400.0, 1)]);
            } else {
                rig.played(TO_EARLY, &CHANGED);
            }
            let on_time = if all || !early { &STOPPED } else { &CHANGED };
            rig.played(TO_ON_TIME, on_time);
            let stopped = [(EARLY, early), (ON_TIME, all || !early)];
            let silent: Vec<_> = (stopped.iter().filter(|(_, stopped)| *stopped))
                .map(|&(track, _)| (BEAT, track))
                .collect();
            rig.silent_at(&silent);
        }
    }
}

/// The follow action's own stop, still waiting for its beat, gives way to a clip launched by hand.
#[test]
fn a_clip_launched_by_hand_takes_the_place_of_a_queued_stop() {
    for by_scene in [true, false] {
        let mut project = on_grid(by_scene, GRID);
        if by_scene {
            scene_follow(&mut project, 1, FollowAction::Stop, 960);
        } else {
            clip_follow(&mut project, EARLY, 0, FollowAction::Stop, 960);
        }
        let rig = Rig::pressed(project, SchedulerCommand::Launch(EARLY, 2)).run(580.0);
        assert_eq!(rig.early_hits(580.0), [(450.0, 2), (462.5, 2), (525.0, 2)]);
        let on_time = if by_scene { &STOPPED } else { &CHANGED };
        rig.played(TO_ON_TIME, on_time);
    }
}

/// Scene 2 sets 240 BPM.
fn with_a_tempo(grid: GlobalQuantisation) -> Project {
    let mut project = on_grid(true, grid);
    project.scenes[1].tempo = Some(Tempo::new(240.0).unwrap());
    project
}

#[test]
fn cancelling_the_scene_launch_in_the_stretch_drops_its_clips_and_its_tempo() {
    for cancel in [
        SchedulerCommand::CancelSceneLaunch,
        SchedulerCommand::StopAll,
    ] {
        let cancels = matches!(cancel, SchedulerCommand::CancelSceneLaunch);
        let mut rig = Rig::new(with_a_tempo(GRID)).run(STRETCH);
        assert!(rig.clock.pending_change().is_some());
        rig.command(cancel);
        assert!(rig.clock.pending_change().is_none());
        let rig = rig.run(700.0);
        rig.played(TO_ON_TIME, if cancels { &PLAYED_ON } else { &STOPPED });
        assert_eq!(rig.clock.tempo().bpm(), 120.0);
    }
}

/// Two scenes' follow actions within one stretch: both launches are dropped, on a track with a clip in
/// the first of them alone too.
#[test]
fn cancelling_drops_every_scene_still_waiting() {
    let mut project = into_the_second(true);
    scene_follow(&mut project, 2, FollowAction::Jump(SceneId(3)), 120);
    let slot = &mut project[ON_TIME].slots[2];
    (slot.clip, slot.has_stop_button) = (None, false);
    let mut rig = Rig::new(project).run(470.0);
    assert_eq!(rig.planner.last_triggered_scene, Some(SceneId(3)));
    rig.command(SchedulerCommand::CancelSceneLaunch);
    let rig = rig.run(900.0);
    rig.played(TO_ON_TIME, &PLAYED_ON);
}

#[test]
fn a_scene_launched_by_hand_in_the_stretch_replaces_the_follow_actions() {
    let mut project = with_a_tempo(GRID);
    project.scenes[2].tempo = Some(Tempo::new(60.0).unwrap());
    let by_hand = SchedulerCommand::LaunchScene(SceneId(3));
    let rig = Rig::pressed(project, by_hand).run(600.0);
    assert_eq!(rig.clock.tempo().bpm(), 60.0);
    // Scene 2's first two hits had gone, at its 240 BPM.
    assert_eq!(rig.hits_to(ON_TIME, A).last(), Some(&(500.0, 2)));
    assert_eq!(
        rig.early_hits(530.0),
        [(400.0, 1), (431.25, 1), (450.0, 2), (525.0, 2)]
    );
}

/// 50 ms before the beat, half the tempo puts it 100 ms on, and the queued launch with it.
#[test]
fn a_tempo_change_by_hand_in_the_stretch_moves_what_is_queued() {
    for by_scene in [true, false] {
        let slower = SchedulerCommand::SetTempo(Tempo::new(60.0).unwrap());
        let rig = Rig::pressed(on_grid(by_scene, GRID), slower).run(700.0);
        let hits = rig.hits_to(ON_TIME, A);
        let first = hits.iter().find(|hit| hit.1 == 1).unwrap();
        assert!((first.0 - 550.0).abs() < 0.6, "{hits:?}");
    }
}

#[test]
fn an_edit_of_the_follow_action_in_the_stretch_comes_too_late() {
    for by_scene in [true, false] {
        for change in 0..3 {
            let mut edited = into_the_second(by_scene);
            for track in [EARLY, ON_TIME] {
                match change {
                    0 => edited[EARLY].delay_ms = 0.0,
                    1 if by_scene => scene_follow(&mut edited, 1, FollowAction::Stop, 1920),
                    1 => clip_follow(&mut edited, track, 0, FollowAction::Stop, 1920),
                    _ if by_scene => edited.scenes[0].follow_actions.actions.enabled = false,
                    _ => {
                        let follow = &mut clip(&mut edited, track, 0).follow_actions;
                        follow.actions.enabled = false;
                    }
                }
            }
            let edit = SchedulerCommand::UpdateProject(edited);
            let rig = Rig::pressed(into_the_second(by_scene), edit).run(900.0);
            let hits = rig.hits_to(EARLY, A);
            if change == 0 {
                // On time from here on. The hit of the beat had gone early, and isn't sent again.
                let before = (0..8).map(|n| ((f64::from(n) * STEP - 100.0).max(0.0), 0));
                let after = (9..15).map(|n| (f64::from(n) * STEP, 1));
                let expected: Vec<_> = before.chain([(400.0, 1)]).chain(after).collect();
                assert_eq!(hits, expected);
            } else {
                rig.played(TO_EARLY, &CHANGED);
            }
            if by_scene {
                rig.played(TO_ON_TIME, &CHANGED);
            }
        }
    }
}

// Chains, automation and what clients see.

/// A clip shorter than the lead launches the next before it has started itself. Every hit is on time,
/// and no more clips wait than the lead holds.
#[test]
fn a_chain_of_clips_shorter_than_the_lead_keeps_its_time() {
    for early in [100.0, 1000.0] {
        for (action, clips) in [(FollowAction::PlayAgain, 1), (FollowAction::Next, 3)] {
            let mut project = set();
            project.tracks.truncate(1);
            project[EARLY].delay_ms = -early;
            for slot in 0..3 {
                let clip = clip(&mut project, EARLY, slot);
                (clip.end, clip.loop_end) = (BeatTime(240), BeatTime(240));
                clip.events.truncate(2);
                clip_follow(&mut project, EARLY, slot, action, 240);
            }
            let rig = Rig::new(project).run(1500.0);
            let plays: Vec<_> = (0..40)
                .map(|n| (f64::from(n) * 125.0, Some(n as usize % clips)))
                .collect();
            rig.played((EARLY, A, -early), &plays);
            assert!(rig.voices <= early as usize / 125 + 3, "{}", rig.voices);
        }
    }
}

/// The early track's level goes from 0 to 0.4 through the first clip's beat and 0.6 to 1 through the second's.
fn add_envelopes(project: &mut Project) {
    for (slot, [from, to]) in [[0.0, 0.4], [0.6, 1.0]].into_iter().enumerate() {
        let points = [(0, from), (960, to)];
        let envelope = AutomationEnvelope {
            region: None,
            target: ArgumentRef::probe_level(EARLY),
            points: points
                .map(|(at, v)| Breakpoint::new(BeatTime(at), v))
                .into(),
        };
        let lanes = &mut clip(project, EARLY, slot).lanes;
        lanes.push(Lane::Envelope(envelope));
    }
}

/// Each clip's envelope is read at its own beats on either side of the change, before the change comes
/// and after, a scene's tempo included, and the jump between them goes early on the early track.
#[test]
fn an_early_tracks_envelopes_change_on_the_beat() {
    for by_scene in [true, false] {
        let mut project = into_the_second(by_scene);
        if by_scene {
            project.scenes[1].tempo = Some(Tempo::new(240.0).unwrap());
        }
        add_envelopes(&mut project);
        let mut rig = Rig::new(project).run(390.0);
        let jump = |e: &DueEvent| matches!(e.action, PlannedAction::Automate { .. });
        let plan = rig.planner.plan(&rig.clock, rig.now());
        let jump = plan.into_iter().find(jump).unwrap().at - rig.start;
        assert!((jump.as_secs_f64() * 1e3 - 400.0).abs() < 0.3, "{jump:?}");
        // A quarter of the second clip's beat after the change.
        let quarter = if by_scene { 62.5 } else { 125.0 };
        for now in [STRETCH, 502.0] {
            rig = rig.run(now);
            for (at, value) in [(499.0, 0.4), (500.0, 0.6), (500.0 + quarter, 0.7)] {
                if at < now && now > BEAT && at < BEAT {
                    continue;
                }
                let at = rig.start + Duration::from_secs_f64(at / 1e3);
                let read = rig.stages.automation_values(at)[0].value;
                assert!((read - value).abs() < 0.002, "{read}, not {value}");
            }
        }
    }
}

#[test]
fn a_queued_launch_shows_as_one_until_its_beat() {
    for by_scene in [true, false] {
        let rig = Rig::new(into_the_second(by_scene)).run(STRETCH);
        let mut state = super::follow_queue_tests::published(&rig.planner, &rig.clock);
        state.publish(&rig.planner, &rig.clock, rig.now());
        let shown = |track| {
            let tracks = state.tracks.iter().filter(move |t| t.track == track);
            tracks.map(|t| (t.slot, t.launch, t.cutoff, t.next_follow_beat))
        };
        let beat = BeatTime(960);
        let queued = [(0, BeatTime::ZERO, Some(beat), None), (1, beat, None, None)];
        assert!(shown(EARLY).eq(queued));
        // A clip's own follow action on the track with no delay is still to come.
        let to_come = [(0, BeatTime::ZERO, None, Some(beat))];
        assert!(if by_scene {
            shown(ON_TIME).eq(queued)
        } else {
            shown(ON_TIME).eq(to_come)
        });
    }
}

// Follow Actions turned off in the stretch.

const OFF: SchedulerCommand = SchedulerCommand::SetFollowActionsEnabled(false);
const ON: SchedulerCommand = SchedulerCommand::SetFollowActionsEnabled(true);

/// The clips play on, whether the queued one has sent its first hit or not.
#[test]
fn follow_actions_off_in_the_stretch_takes_the_launch_back() {
    for by_scene in [true, false] {
        for sent in [true, false] {
            let mut project = into_the_second(by_scene);
            if by_scene {
                project.scenes[1].tempo = Some(Tempo::new(240.0).unwrap());
            }
            if !sent {
                // The queued clip's first hit is its fourth.
                clip(&mut project, EARLY, 1).events.drain(..3);
            }
            let rig = Rig::pressed(project, OFF).run(900.0);
            // What the clip that plays was held back from goes at once.
            let first = if by_scene {
                vec![(400.0, 1), (431.25, 1)]
            } else {
                vec![(400.0, 1)]
            };
            let first = if sent { first } else { vec![] };
            let on = [(450.0, 0), (462.5, 0), (525.0, 0), (587.5, 0)];
            let hits: Vec<_> = first.into_iter().chain(on).collect();
            assert_eq!(rig.early_hits(600.0), hits);
            if by_scene {
                rig.played(TO_ON_TIME, &PLAYED_ON);
                assert_eq!(rig.clock.tempo().bpm(), 120.0);
                assert_eq!(rig.planner.last_triggered_scene, Some(SceneId(1)));
            }
            rig.silent_at(&[]);
        }
    }
}

#[test]
fn follow_actions_off_in_the_stretch_takes_a_stop_back() {
    for by_scene in [true, false] {
        for row in [true, false] {
            let mut project = into_the_second(by_scene);
            match (by_scene, row) {
                (true, true) => project[ON_TIME].slots[1].clip = None,
                (true, false) => scene_follow(&mut project, 1, FollowAction::Stop, 960),
                (false, _) => {
                    project.tracks.truncate(1);
                    clip_follow(&mut project, EARLY, 0, FollowAction::Stop, 960);
                }
            }
            let rig = Rig::pressed(project, OFF).run(900.0);
            assert_eq!(rig.hits_to(EARLY, A).last(), Some(&(837.5, 0)));
            if by_scene {
                rig.played(TO_ON_TIME, &PLAYED_ON);
            }
            rig.silent_at(&[]);
        }
    }
}

/// The switch is undone as an edit of the set.
#[test]
fn an_undo_of_the_switch_takes_the_action_back_too() {
    for by_scene in [true, false] {
        let mut off = into_the_second(by_scene);
        off.follow_actions_enabled = false;
        let undo = SchedulerCommand::UpdateProject(off);
        let rig = Rig::pressed(into_the_second(by_scene), undo).run(900.0);
        assert_eq!(rig.hits_to(EARLY, A).last(), Some(&(837.5, 0)));
        rig.played(TO_ON_TIME, &PLAYED_ON);
    }
}

/// Off and on again before the beat, the action goes: a launch with a tempo, a Stop, and a chain of
/// two, which takes the first clip's own.
#[test]
fn follow_actions_on_again_before_the_beat_lets_the_action_go() {
    for by_scene in [true, false] {
        for stop in [true, false] {
            let mut project = into_the_second(by_scene);
            if by_scene {
                project.scenes[1].tempo = Some(Tempo::new(240.0).unwrap());
            }
            if stop && by_scene {
                scene_follow(&mut project, 1, FollowAction::Stop, 960);
            } else if stop {
                for track in [EARLY, ON_TIME] {
                    clip_follow(&mut project, track, 0, FollowAction::Stop, 960);
                }
            }
            let mut rig = Rig::pressed(project, OFF).run(480.0);
            rig.command(ON);
            let rig = rig.run(530.0);
            rig.played(TO_ON_TIME, if stop { &STOPPED } else { &CHANGED });
            let bpm = if by_scene && !stop { 240.0 } else { 120.0 };
            assert_eq!(rig.clock.tempo().bpm(), bpm);
            let both = [(BEAT, EARLY), (BEAT, ON_TIME)];
            rig.silent_at(if stop { &both } else { &[] });
            // The clip that played had its held hits back from 450, and gives way again at 480.
            let own = [(450.0, 0), (462.5, 0)];
            let mut hits = rig.early_hits(490.0);
            hits.retain(|hit| hit.1 == 0);
            assert_eq!(hits, own);
            let again = |hit: &&(f64, TrackId, TrackId, usize)| hit.0 == 480.0 && hit.3 == 1;
            assert_eq!(rig.sent.iter().any(|hit| again(&hit)), !stop);
        }
    }
    // Past the beat it is spent, as an action missed while they are off is.
    let mut rig = Rig::pressed(into_the_second(true), OFF).run(560.0);
    rig.command(ON);
    rig.run(900.0).played(TO_ON_TIME, &PLAYED_ON);
}

/// Only what the follow actions asked for, and only before its beat: a launch or a stop by hand in the
/// stretch stands, and so does an action whose beat has passed.
#[test]
fn follow_actions_off_leaves_the_rest_alone() {
    for by_scene in [true, false] {
        for command in [
            SchedulerCommand::Launch(EARLY, 2),
            SchedulerCommand::StopTrack(EARLY),
        ] {
            let launched = matches!(command, SchedulerCommand::Launch(..));
            // The stop is the follow action's own first, and the press makes it the hand's.
            let mut project = on_grid(by_scene, GRID);
            if !launched && by_scene {
                scene_follow(&mut project, 1, FollowAction::Stop, 960);
            } else if !launched {
                clip_follow(&mut project, EARLY, 0, FollowAction::Stop, 960);
            }
            let mut rig = Rig::pressed(project, command);
            rig.command(OFF);
            let rig = rig.run(700.0);
            let last = rig.hits_to(EARLY, A).last().unwrap().1;
            assert_eq!(last, if launched { 2 } else { 0 });
            rig.silent_at(if launched { &[] } else { &[(BEAT, EARLY)] });
        }
        let mut rig = Rig::new(into_the_second(by_scene)).run(BEAT + 1.0);
        rig.command(OFF);
        let rig = rig.run(900.0);
        rig.played(TO_EARLY, &CHANGED);
        rig.played(TO_ON_TIME, &CHANGED);
    }
}

/// A scene launched by hand still waits for its beat when its own follow action has been carried out: only
/// the second goes, with its tempo.
#[test]
fn a_scene_launched_by_hand_keeps_its_place_and_tempo() {
    let mut project = set();
    project.global_quantisation = GRID;
    for (scene, bpm) in [(1, 240.0), (2, 60.0)] {
        project.scenes[scene].tempo = Some(Tempo::new(bpm).unwrap());
    }
    scene_follow(&mut project, 2, FollowAction::Jump(SceneId(3)), 120);
    // Scene 2 waits for 500 ms; its follow action, 31.25 ms on, goes at 431.25.
    let mut rig = Rig::new(project).run(400.0);
    rig.command(SchedulerCommand::LaunchScene(SceneId(2)));
    let mut rig = rig.run(STRETCH);
    assert_eq!(rig.planner.last_triggered_scene, Some(SceneId(3)));
    rig.command(OFF);
    assert_eq!(rig.planner.last_triggered_scene, Some(SceneId(2)));
    let rig = rig.run(700.0);
    assert_eq!(rig.clock.tempo().bpm(), 240.0);
    let last = |track| rig.hits_to(track, A).last().unwrap().1;
    assert_eq!((last(EARLY), last(ON_TIME)), (1, 1));
}

#[test]
fn follow_actions_off_in_the_stretch_gives_the_envelope_back() {
    for by_scene in [true, false] {
        let mut project = into_the_second(by_scene);
        add_envelopes(&mut project);
        let rig = Rig::pressed(project, OFF);
        // A quarter into the first clip's second time round.
        let at = rig.start + Duration::from_millis(625);
        let read = rig.stages.automation_values(at)[0].value;
        assert!((read - 0.1).abs() < 0.002, "{read}");
    }
}

// The review's cases: a press is never later than its own line, and what a scene had queued goes with it.

/// The second scene has a stop button on the track that isn't early, so its stop falls on the grid's next line
/// after the beat, at 1000 ms. A press in the stretch stops the track on its own line, at the beat.
#[test]
fn a_stop_pressed_in_the_stretch_comes_on_its_own_line() {
    use SchedulerCommand::*;
    let grid = GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Quarter));
    for press in [None, Some(StopTrack(ON_TIME)), Some(StopAll)] {
        let mut project = on_grid(true, grid);
        project[ON_TIME].slots[1].clip = None;
        let stopped = if press.is_some() { BEAT } else { 1000.0 };
        let mut rig = Rig::new(project).run(STRETCH);
        if let Some(press) = press {
            rig.command(press);
        }
        let rig = rig.run(1300.0);
        rig.played(TO_ON_TIME, &[(0.0, Some(0)), (stopped, None)]);
    }
    // A clip's own Stop, carried out 400 ms ahead, on a grid of 1/16.
    let mut project = on_grid(
        false,
        GlobalQuantisation::Value(QuantisationValue::Note(NoteValue::Sixteenth)),
    );
    project[EARLY].delay_ms = -400.0;
    clip_follow(&mut project, EARLY, 0, FollowAction::Stop, 960);
    let mut rig = Rig::new(project).run(200.0);
    rig.command(StopTrack(EARLY));
    let rig = rig.run(700.0);
    rig.silent_at(&[(250.0, EARLY)]);
}

/// The clip a follow action has queued, pressed by hand or with its scene: with no grid it starts at once,
/// and on a grid whose next line is the beat it is the hand's from then on, whatever the switch does.
#[test]
fn a_press_on_the_queued_clip_makes_it_the_hands() {
    use SchedulerCommand::*;
    for by_scene in [true, false] {
        for scene in [true, false] {
            let press = || match scene {
                true => LaunchScene(SceneId(2)),
                false => Launch(ON_TIME, 1),
            };
            let mut project = into_the_second(by_scene);
            for track in [EARLY, ON_TIME] {
                project[track].delay_ms -= 100.0;
            }
            let rig = Rig::pressed(project, press()).run(700.0);
            let hits = rig.hits_to(ON_TIME, A);
            let first = hits.iter().rfind(|hit| hit.1 == 0).unwrap().0;
            assert!(first < STRETCH, "{hits:?}");
            let launch = rig.planner.voices.iter().find(|v| v.track == ON_TIME);
            assert_eq!(launch.unwrap().launch, BeatTime(864));

            let mut project = on_grid(by_scene, GRID);
            for track in [EARLY, ON_TIME] {
                project[track].delay_ms = -100.0;
            }
            let mut rig = Rig::pressed(project, press());
            rig.command(OFF);
            let rig = rig.run(700.0);
            rig.played((ON_TIME, A, -100.0), &CHANGED);
        }
    }
}

/// Cancel Scene Launch before the beat of a scene's Stop, or of its stop button: the clips play on.
#[test]
fn cancelling_the_scene_launch_in_the_stretch_drops_its_stops() {
    for all in [true, false] {
        for grid in [GlobalQuantisation::None, GRID] {
            let mut project = on_grid(true, grid);
            if all {
                scene_follow(&mut project, 1, FollowAction::Stop, 960);
            } else {
                project[ON_TIME].slots[1].clip = None;
            }
            let rig = Rig::pressed(project, SchedulerCommand::CancelSceneLaunch).run(900.0);
            rig.played(TO_ON_TIME, &PLAYED_ON);
            assert_eq!(rig.hits_to(EARLY, A).last(), Some(&(837.5, 0)));
            rig.silent_at(&[]);
        }
    }
}

/// The clip that waited had a Stop of its own a 1/8 on, carried out ahead too: with the clip cancelled, the
/// one that plays isn't stopped there.
#[test]
fn cancelling_drops_the_stop_of_a_clip_that_waited() {
    let mut project = into_the_second(true);
    project[EARLY].delay_ms = -400.0;
    clip_follow(&mut project, ON_TIME, 1, FollowAction::Stop, 240);
    project[ON_TIME].delay_ms = -300.0;
    let mut rig = Rig::new(project).run(400.0);
    assert!(rig.planner.stops.contains_key(&ON_TIME));
    rig.command(SchedulerCommand::CancelSceneLaunch);
    let rig = rig.run(900.0);
    assert_eq!(rig.hits_to(ON_TIME, A).last(), Some(&(887.5, 0)));
    rig.silent_at(&[]);
}

/// A one-shot on a track 100 ms late ends just before the scene is carried out, with hits still to go.
#[test]
fn a_late_track_beside_an_early_one_loses_no_hits() {
    let late = (ON_TIME, A, 100.0);
    for next in 0..3 {
        let mut project = into_the_second(true);
        project[ON_TIME].delay_ms = 100.0;
        let one_shot = clip(&mut project, ON_TIME, 0);
        one_shot.looping = false;
        (one_shot.end, one_shot.loop_end) = (BeatTime(720), BeatTime(720));
        one_shot.events.truncate(6);
        match next {
            0 => {}
            1 => project[ON_TIME].slots[1].clip = None,
            _ => scene_follow(&mut project, 1, FollowAction::Stop, 960),
        }
        let ended = [(0.0, Some(0)), (375.0, None)];
        let mut plays = ended.to_vec();
        plays.extend((next == 0).then_some((BEAT, Some(1))));
        let rig = Rig::new(project.clone()).run(900.0);
        rig.played(late, &plays);
        let mut silent = vec![(375.0, ON_TIME)];
        silent.extend((next == 2).then_some((BEAT, EARLY)));
        rig.silent_at(&silent);
        // With nothing playing there, no stop waits on the track.
        let waiting = Rig::new(project.clone()).run(STRETCH);
        assert_eq!(waiting.planner.stops.contains_key(&ON_TIME), next == 2);
        // Taken back, the track stays silent.
        let rig = Rig::pressed(project, OFF).run(900.0);
        rig.played(late, &ended);
    }
    // One that plays on up to the beat sends its last hits after it.
    let mut project = into_the_second(true);
    project[ON_TIME].delay_ms = 100.0;
    let rig = Rig::new(project).run(900.0);
    rig.played(late, &CHANGED);
    rig.played(TO_EARLY, &CHANGED);
}

/// A press of Stop due before the scene's beat, where the scene has queued a clip after it: it shows as a
/// stop, its silence is reported, and Cancel Scene Launch leaves it.
#[test]
fn a_stop_before_a_queued_launch_is_still_a_stop() {
    for command in [None, Some(SchedulerCommand::CancelSceneLaunch), Some(OFF)] {
        let mut project = into_the_second(true);
        project.global_quantisation = GRID;
        project[EARLY].delay_ms = -400.0;
        let mut rig = Rig::new(project).run(50.0);
        rig.command(SchedulerCommand::StopTrack(ON_TIME));
        // The scene is carried out at 100 ms, and the stop falls at 250.
        let mut rig = rig.run(150.0);
        let mut state = super::follow_queue_tests::published(&rig.planner, &rig.clock);
        state.publish(&rig.planner, &rig.clock, rig.now());
        assert_eq!(state.pending_stops, [(ON_TIME, BeatTime(480))]);
        let launched = command.is_none();
        if let Some(command) = command {
            rig.command(command);
        }
        let rig = rig.run(900.0);
        rig.silent_at(&[(250.0, ON_TIME)]);
        let after = launched.then_some(1);
        rig.played(TO_ON_TIME, &[(0.0, Some(0)), (250.0, None), (BEAT, after)]);
        assert!(rig.planner.stops_before.is_empty());
    }
}

/// The stop is a clip's own follow action, just before the scene's: Follow Actions off takes both back.
#[test]
fn follow_actions_off_takes_back_a_stop_before_a_queued_launch() {
    let mut project = into_the_second(true);
    clip_follow(&mut project, ON_TIME, 0, FollowAction::Stop, 840);
    let rig = Rig::new(project.clone()).run(900.0);
    let plays = [(0.0, Some(0)), (437.5, None), (BEAT, Some(1))];
    rig.played(TO_ON_TIME, &plays);
    rig.silent_at(&[(437.5, ON_TIME)]);
    let mut rig = Rig::new(project.clone()).run(420.0);
    rig.command(OFF);
    let rig = rig.run(900.0);
    rig.played(TO_ON_TIME, &PLAYED_ON);
    rig.silent_at(&[]);
    let mut rig = Rig::new(project).run(420.0);
    rig.command(OFF);
    rig.command(ON);
    rig.run(900.0).played(TO_ON_TIME, &plays);
}

/// The thread wakes late, from 300 ms: after the scene was due to be carried out, or after its beat too. What
/// is past the late limit is dropped, and the rest goes at once, of the right clips.
#[test]
fn a_stall_over_the_change_keeps_the_order_of_the_beats() {
    for until in [460.0, 530.0] {
        let mut project = into_the_second(true);
        project[ON_TIME].delay_ms = 20.0;
        let mut rig = Rig::new(project).run(300.0);
        rig.steps = (until * 4.0) as u32;
        rig.pending.clear();
        rig.quiet_until = rig.now();
        let mut late = late::LateSends::new(&rig.planner.project);
        let now = rig.now();
        late.skip_stale(&mut rig.planner, &rig.clock, now, &Default::default());
        let rig = rig.run(900.0);
        for (track, delay) in [(EARLY, -100.0), (ON_TIME, 20.0)] {
            let hits = rig.hits_to(track, A);
            // Each hit's clip and beat, in order: the clip changes at the beat, and none is out of place.
            let bound = 150.0;
            let expected: Vec<_> = (0..16)
                .map(|n| (f64::from(n) * STEP + delay, usize::from(n >= 8)))
                .filter(|(at, _)| *at < 300.0 || *at >= until - bound)
                .filter(|(at, _)| *at < 899.5)
                .map(|(at, slot)| match at {
                    _ if at < 300.0 => (at.max(0.0), slot),
                    _ => (at.max(until), slot),
                })
                .collect();
            let right = hits.len() == expected.len()
                && (hits.iter().zip(&expected)).all(|(a, b)| a.1 == b.1 && (a.0 - b.0).abs() < 0.3);
            assert!(right, "{track:?}, to {until}:\n{hits:?}\n{expected:?}");
        }
    }
}

// A clip's own follow action brought to before a scene's that has gone ahead.

/// What a hand does to the clip playing in `pressed_before_the_scene`.
#[derive(Clone, Copy, Debug)]
enum Sooner {
    DoubleSpeed,
    End,
    FollowTime,
}

/// The clip of scene 1 on `track` does `action` after 1040 ticks, 80 past the beat of the scene's own
/// follow action. In the stretch, at 864 ticks, `sooner` brings it to just before that beat.
fn pressed_before_the_scene(track: TrackId, action: FollowAction, sooner: Sooner) -> Rig {
    let mut project = into_the_second(true);
    clip_follow(&mut project, track, 0, action, 1040);
    let own = clip(&mut project, track, 0);
    own.follow_actions.linked = !matches!(sooner, Sooner::FollowTime);
    (own.end, own.loop_end) = (BeatTime(1040), BeatTime(1040));
    let id = own.id;
    let mut edited = project.clone();
    let own = clip(&mut edited, track, 0);
    let mut speeds = vec![];
    let beat = match sooner {
        Sooner::DoubleSpeed => {
            let (slot, change) = (0, SpeedChange::Double);
            let edit = crate::edit::ProjectEdit::ChangeClipSpeed {
                track,
                slot,
                change,
            };
            crate::edit::apply(&mut edited, edit).unwrap();
            speeds.push(crate::ingress::ClipSpeed {
                track,
                clip: id,
                doublings: change.doublings(),
            });
            // Half of the 176 ticks that were left.
            952
        }
        Sooner::End => {
            (own.end, own.loop_end) = (BeatTime(920), BeatTime(920));
            920
        }
        Sooner::FollowTime => {
            own.follow_actions.time = BeatTime(920);
            920
        }
    };
    let update = crate::ingress::ValidatedProject::from_edit(edited).with_speeds(speeds);
    let mut rig = Rig::new(project).run(STRETCH);
    let controls = rig.stages.controls();
    let update = parameter_controls::PreparedProject::on_scheduler(update, controls);
    rig.command(SchedulerCommand::UpdateValidatedProject(update));
    let playing = rig.planner.voices.iter().find(|v| v.track == track);
    let follow = rig.planner.follow_beat(playing.unwrap());
    assert_eq!(follow, Some(BeatTime(beat)), "{sooner:?}");
    rig
}

/// The scene still has the last word: its clip starts on its beat, and plays on from there.
#[test]
fn a_clips_follow_action_brought_before_a_scene_gone_ahead_leaves_the_scenes_clip() {
    let mut wrong = vec![];
    for (track, delay) in [(EARLY, -100.0), (ON_TIME, 0.0)] {
        for action in [FollowAction::Jump(SceneId(3)), FollowAction::Stop] {
            for sooner in [Sooner::DoubleSpeed, Sooner::End, Sooner::FollowTime] {
                let rig = pressed_before_the_scene(track, action, sooner).run(900.0);
                let hits = rig.hits_to(track, A);
                let scenes = hits.iter().filter(|hit| hit.1 == 1).map(|hit| hit.0);
                let expected = (8..).map(|n| f64::from(n) * STEP + delay);
                let expected: Vec<_> = expected.take_while(|at| *at < 899.5).collect();
                // Up to the beat the first clip plays on, and nothing else ever does.
                let right = scenes.clone().count() == expected.len()
                    && scenes.zip(&expected).all(|(a, b)| (a - b).abs() < 0.3)
                    && (hits.iter()).all(|&(at, slot)| slot == 1 || slot == 0 && at < BEAT)
                    && rig.silent.is_empty();
                if !right {
                    wrong.push(format!("{track:?}, {action:?}, {sooner:?}: {hits:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
