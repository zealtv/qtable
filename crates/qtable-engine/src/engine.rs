//! The single command surface shared by headless and interactive clients.
use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::edit::{EditReport, ProjectEdit};
use crate::history::{History, Joined, Step};
use crate::ingress::{ClipSpeed, Submission};
pub use crate::ingress::{CommandContext, Gesture, Receipt, ValidatedProject, ValueEdit};
use crate::model::{
    BeatTime, EventRef, GlobalQuantisation, Project, SceneId, TICKS_PER_BEAT, Tempo, TrackId,
};
use crate::resolver::UnresolvedOutput;
use crate::scheduler::{self, PublishedState, SchedulerHandle};
use crate::status::{EngineStatus, StatusLog};
use crate::supervise::lock_published;

#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum Command {
    LoadProject(Project),
    Edit(ProjectEdit),
    /// Capture to Clip: write each argument of `track`'s devices, at its value in force
    /// (`Engine::value_in_force`), into a clip as a one-point envelope
    /// (`ProjectEdit::CaptureToClip`, whose report names the clip's slot). One undo step,
    /// "Capture to Clip". The capture sends nothing; launching the clip sends the values.
    CaptureToClip {
        track: TrackId,
        arguments: Vec<crate::model::ArgumentRef>,
        destination: crate::edit::CaptureDestination,
    },
    /// Give these arguments back to their clip's envelopes together, or every overridden one when
    /// None. Runtime only.
    ReEnableAutomation {
        fields: Option<Vec<crate::model::FieldRef>>,
    },
    Play,
    Stop,
    SetTempo(f64),
    SetTimeSignature(crate::model::TimeSignature),
    SetGlobalQuantisation(GlobalQuantisation),
    SetFollowActionsEnabled(bool),
    /// Send the event once with its current values, including while stopped.
    FireEvent {
        track: TrackId,
        event: EventRef,
    },
    /// A Delivery's Send All: the last value of everything it remembers, once more, to each Output.
    /// Works while stopped; does nothing while the device is off.
    SendAll {
        device: crate::model::DeviceId,
    },
    LaunchClip {
        track: TrackId,
        slot: usize,
    },
    LaunchScene {
        scene: SceneId,
    },
    /// Launch a group row with one shared scheduler clock sample.
    LaunchGroupSlot {
        group: TrackId,
        slot: usize,
    },
    StopTrack {
        track: TrackId,
    },
    StopGroup {
        group: TrackId,
    },
    /// Cancel the scene trigger/follow chain, leaving its launched clips alone.
    CancelSceneLaunch,
    StopAll,
    /// Put the set back as it stood before the latest step; nothing happens with no step to
    /// undo. Playback carries on as after an edit made while playing. The report's
    /// `history_step` names the step undone, and is None when there was none.
    Undo,
    /// Take back the latest undo; nothing happens with no undone step to redo. The report's
    /// `history_step` names the step redone, and is None when there was none.
    Redo,
}

#[derive(Debug)]
pub enum EngineError {
    Project(crate::model::ModelError),
    Scheduler(std::io::Error),
    UnknownTrack(TrackId),
    UnknownScene(SceneId),
    UnknownEvent {
        track: TrackId,
        event: EventRef,
    },
    UnknownGroup(TrackId),
    UnknownSlot {
        track: TrackId,
        track_name: String,
        slot: usize,
    },
    EmptySlot {
        track: TrackId,
        track_name: String,
        slot: usize,
    },
    InvalidTempo(crate::model::ModelError),
    InvalidQuantisation(crate::model::ModelError),
}
impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project(error) => write!(f, "invalid project: {error}"),
            Self::Scheduler(error) => write!(f, "scheduler error: {error}"),
            Self::UnknownGroup(group) => write!(f, "unknown group with id {}", group.0),
            Self::UnknownScene(scene) => write!(f, "unknown scene with id {}", scene.0),
            Self::UnknownTrack(track) => write!(f, "unknown track with id {}", track.0),
            Self::UnknownEvent { track, event } => write!(
                f,
                "track {} has no event {:?} on device {}",
                track.0, event.key.0, event.device.0
            ),
            Self::UnknownSlot {
                track,
                track_name,
                slot,
            } => write!(
                f,
                "track {track} ({track_name:?}) has no slot {slot}",
                track = track.0
            ),
            Self::EmptySlot {
                track,
                track_name,
                slot,
            } => write!(
                f,
                "slot {slot} on track {track_name:?} (id {}) is empty",
                track.0
            ),
            Self::InvalidTempo(error) => write!(f, "invalid tempo: {error}"),
            Self::InvalidQuantisation(error) => write!(f, "invalid quantisation: {error}"),
        }
    }
}
impl std::error::Error for EngineError {}

#[derive(Clone, Debug)]
pub struct TriggeredSlot {
    pub slot: usize,
    pub launch_beat: BeatTime,
}
#[derive(Clone, Debug)]
pub struct TrackSnapshot {
    pub id: TrackId,
    pub playing_slot: Option<usize>,
    pub triggered: Option<TriggeredSlot>,
    pub play_position_beats: Option<f64>,
    /// How far through the current pass the playing clip has played, 0.0 to 1.0. The first
    /// pass runs from Start to the loop end, so an intro counts as a pass of its own; the
    /// Session grid draws this and works out nothing itself.
    pub pass_progress: Option<f64>,
    pub next_follow_beat: Option<BeatTime>,
    /// Slot the playing clip's follow action will launch next, chosen at launch.
    pub queued_follow_slot: Option<usize>,
    /// True when the resolved route contains no outputs.
    pub empty_route: bool,
}
/// How far the pending scene follow action has run, worked out at `Snapshot::current_beat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneFollowProgress {
    pub scene: SceneId,
    /// The beat the scene's clips started, and the beat its follow action falls due.
    pub launch_beat: BeatTime,
    pub due_beat: BeatTime,
    /// 0.0 to 1.0 through the follow time; 0.0 until the clips start.
    pub progress: f64,
    /// Ticks left until the follow action falls due; the whole follow time until the clips start.
    pub remaining: BeatTime,
}

impl SceneFollowProgress {
    fn at(span: scheduler::SceneFollowSpan, current: BeatTime) -> Self {
        let from = current.max(span.launch);
        let total = span.due.ticks().saturating_sub(span.launch.ticks()).max(1);
        let elapsed = from.ticks().saturating_sub(span.launch.ticks());
        Self {
            scene: span.scene,
            launch_beat: span.launch,
            due_beat: span.due,
            progress: (elapsed as f64 / total as f64).clamp(0.0, 1.0),
            remaining: BeatTime(span.due.ticks().saturating_sub(from.ticks())),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub playing: bool,
    pub tempo_bpm: f64,
    pub time_signature: crate::model::TimeSignature,
    /// `time_signature` and where its bar counting began: a scene that changes the signature
    /// starts its first bar where its clips start, and bar numbers count on from there.
    pub meter: crate::model::Meter,
    pub current_beat: BeatTime,
    pub global_quantisation: GlobalQuantisation,
    /// Track stop boundaries in musical time; empty after dispatch.
    pub pending_stops: Vec<(TrackId, BeatTime)>,
    /// Slots whose stop squares are pending (empty ones, and deactivated clips'), resolved against current scene order.
    pub pending_stop_slots: Vec<(TrackId, usize)>,
    /// Most recently accepted scene trigger; independent of clip playback.
    pub last_triggered_scene: Option<SceneId>,
    /// Output of the armed scene follow action, chosen at scene launch.
    pub queued_follow_scene: Option<SceneId>,
    /// The pending scene follow action, while one will do something when it falls due. Runtime
    /// state only: the Session grid and the scene's Detail View draw it and time nothing.
    pub scene_follow: Option<SceneFollowProgress>,
    pub tracks: Vec<TrackSnapshot>,
    /// Content positions for playing clips and the last position of stopped clips.
    pub clip_positions: Vec<scheduler::ClipPosition>,
    /// The same for each unlinked envelope, on its own region.
    pub lane_positions: Vec<scheduler::LanePosition>,
    /// Runtime effective values; never written into the saved project.
    pub automation: Vec<scheduler::AutomationValue>,
    /// Where each control a modulator moves stands, while `automation` and the set hold what sets
    /// it. Never written into the saved project.
    pub modulated: scheduler::ModulatedValues,
    /// Where each modulator's wave stands: still while the transport is stopped, and empty in a set with
    /// no modulator.
    pub waves: Vec<scheduler::WavePlace>,
    /// Each generator device's stream: the faults its generator has had, its late ticks and
    /// stalls this session, for the device's face.
    pub generators: Vec<scheduler::GeneratorStatus>,
    /// Outputs with no usable address yet; their sends are skipped.
    pub unresolved_outputs: Vec<UnresolvedOutput>,
    /// Outputs that sent a packet in the last 150 ms (for activity meters).
    pub active_outputs: Vec<TrackId>,
    /// Tracks that sent a packet in the last 150 ms (for track activity meters).
    pub active_tracks: Vec<TrackId>,
    /// Per-destination counts in the preceding second, including Main when configured.
    pub output_throughput: Vec<(TrackId, scheduler::Throughput)>,
    /// What each strip that has sent shows on its meter, gathered for the kind set with
    /// `Engine::set_meter_kind`.
    pub meters: crate::meter::Meters,
    /// Digest of scheduler events drained by `Engine::poll_events`.
    pub status: EngineStatus,
}

/// The undo step a tempo change by hand makes (`Command::SetTempo`).
pub(crate) const SET_TEMPO: &str = "Set Tempo";
pub(crate) const SET_TIME_SIGNATURE: &str = "Set Time Signature";

pub struct Engine {
    generation: Instant,
    submission_identity: u64,
    project: Project,
    scheduler: SchedulerHandle,
    lookahead: Duration,
    diagnostics: bool,
    #[cfg(feature = "dev-hooks")]
    measured: Option<scheduler::Measured>,
    published: Arc<Mutex<PublishedState>>,
    /// How many scene tempo and signature changes the set has taken (`follow_transport`), of
    /// the running scheduler's.
    scene_changes_seen: u64,
    log: Mutex<StatusLog>,
    project_revision: u64,
    history: History,
    /// Names the current content; see `Engine::content_id`.
    content_id: u64,
    last_content_id: u64,
    last_gesture: AtomicU64,
    /// Readers of the sent-message log (`watch_sent`); the scheduler's tap runs while any exist.
    sent_watchers: Arc<AtomicUsize>,
    /// Displays of the generators' points (`watch_points`); the feed runs while any exist.
    points_watchers: Arc<AtomicUsize>,
    /// The points feed's current watch session: a new one each time a watch begins with none
    /// alive, so a read never shows a view written for an earlier watch.
    points_session: AtomicU64,
    /// Which addresses edits have left behind, for the strips' meters (`crate::meter`).
    meter_moved: crate::meter::Moved,
    /// Replaced schedulers still stopping on threads of their own (`retire`). A load prunes the
    /// finished ones; dropping the engine waits for the rest, so a quit soon after a load still
    /// sends the old set's Ends.
    retiring: Vec<std::thread::JoinHandle<()>>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        for retiring in self.retiring.drain(..) {
            let _ = retiring.join();
        }
    }
}
impl Engine {
    /// A new token for one gesture. Attach it to every command of that gesture with
    /// `CommandContext::with_gesture`, and the content changes they make count as one step.
    pub fn gesture(&self) -> Gesture {
        Gesture::new(self.last_gesture.fetch_add(1, Ordering::Relaxed) + 1)
    }
    /// Say that no open step takes more commands: a gesture ended. The next command of a token
    /// that had a step starts a new one. Does nothing when no step is open.
    pub fn close_gestures(&mut self) {
        self.history.close_open_run();
    }
    fn apply_parameter_edit(
        &mut self,
        project: Project,
        fields: Vec<crate::model::FieldRef>,
        step: Option<&'static str>,
        gesture: Option<Gesture>,
        quiet: bool,
        speeds: Vec<ClipSpeed>,
    ) -> Result<(), EngineError> {
        // `edit::apply` has checked the candidate: structural edits validate
        // the whole project; SetParameter(s) atomically check only named values.
        // Resolution happens on the scheduler's resolver thread; unresolved
        // outputs never block or reject an edit.
        let structural = fields.is_empty();
        let command = if structural {
            self.forget_reissued(&project);
            // The send controls are built here, from those of the last project sent, so the
            // scheduler only merges the changed strips' slots.
            let update = ValidatedProject::from_edit(project.clone()).with_speeds(speeds.clone());
            self.scheduler.prepare(update, quiet)
        } else {
            scheduler::SchedulerCommand::UpdateParameters(ValueEdit::new(project.clone(), fields))
        };
        self.scheduler
            .send(command)
            .map_err(EngineError::Scheduler)?;
        self.commit(project, step, gesture, speeds);
        if structural {
            self.meter_moved.edited(&self.project, Instant::now());
        }
        Ok(())
    }
    /// Clear the sent log of every device id `after` holds and the set doesn't yet, so that a device
    /// an undo or redo brings back starts empty in a Monitor. A new device's id is its own
    /// (`Project::next_device_id`) and has no rows to clear. Called before the scheduler has the
    /// change, so nothing the device sends from then on is lost.
    fn forget_reissued(&self, after: &Project) {
        let ids = |project: &Project| -> Vec<crate::model::DeviceId> {
            project
                .tracks
                .iter()
                .chain(&project.outputs)
                .chain([&project.main])
                .flat_map(|track| &track.devices)
                .map(|device| device.id)
                .collect()
        };
        let held: std::collections::HashSet<_> = ids(&self.project).into_iter().collect();
        let mut new = ids(after);
        new.retain(|id| !held.contains(id));
        if !new.is_empty() {
            self.scheduler.forget_sent(&new);
        }
    }
    /// Make `after` the owned project. A change to the content takes a fresh identity, and a
    /// `step` label also records the set as it was before; an `after` equal to the current
    /// project changes nothing and makes no step; neither does a `step` of `None` (view state,
    /// mappings), which leaves the open step and the redo stack alone. With a `gesture` that the top step
    /// carries, the change joins that step instead; if that leaves the set as the step found it,
    /// the step disappears and the content identity it began with returns.
    /// `speeds` are the clips whose speed the change changed, if it did nothing else.
    fn commit(
        &mut self,
        after: Project,
        step: Option<&'static str>,
        gesture: Option<Gesture>,
        speeds: Vec<ClipSpeed>,
    ) {
        let before = std::mem::replace(&mut self.project, after);
        self.bump_revision();
        if before == self.project {
            return;
        }
        if let Some(label) = step {
            // A step-making change removes a mapping only by removing its control (a mapping
            // edit makes no step), so a shorter list is the cheap test for the rows to keep.
            let dropped = if self.project.mappings.len() < before.mappings.len() {
                crate::edit::deleted_mappings(&before, &self.project)
            } else {
                Vec::new()
            };
            match gesture.map(|gesture| self.history.join(gesture, &self.project)) {
                Some(Joined::Step) => {
                    self.history.extend_dropped(dropped);
                    self.history.extend_speeds(speeds);
                    self.content_id = self.fresh_content_id();
                    return;
                }
                Some(Joined::Vanished {
                    before_id,
                    mappings_differ,
                }) => {
                    // The file differs from the one the step began with when mappings
                    // changed meanwhile; those stay outside the history.
                    self.content_id = if mappings_differ {
                        self.fresh_content_id()
                    } else {
                        before_id
                    };
                    return;
                }
                Some(Joined::No) | None => {}
            }
            self.history.record(Step {
                label,
                before: Arc::new(before),
                before_id: self.content_id,
                gesture,
                dropped,
                speeds,
            });
        }
        self.content_id = self.fresh_content_id();
    }
    fn fresh_content_id(&mut self) -> u64 {
        self.last_content_id += 1;
        self.last_content_id
    }
    fn bump_revision(&mut self) {
        self.project_revision = self.project_revision.wrapping_add(1);
    }
    /// A number naming the current content of the set. Every change takes a fresh one, except
    /// that an undo or redo restores the number the snapshot had, so a client can tell "the
    /// set matches the file" by comparing it with the number at the last save. Unlike
    /// `project_revision`, it does not only count up. A fold or an expand makes a fresh one
    /// too, since the saved file would differ.
    pub fn content_id(&self) -> u64 {
        self.content_id
    }
    /// Whether `Command::Undo` would do anything.
    pub fn can_undo(&self) -> bool {
        self.history.peek_undo().is_some()
    }
    /// Whether `Command::Redo` would do anything.
    pub fn can_redo(&self) -> bool {
        self.history.peek_redo().is_some()
    }
    /// The name of the step an undo would take back, like "Rename Clip".
    pub fn undo_label(&self) -> Option<&'static str> {
        self.history.peek_undo().map(|step| step.label)
    }
    /// The name of the step a redo would put back.
    pub fn redo_label(&self) -> Option<&'static str> {
        self.history.peek_redo().map(|step| step.label)
    }
    /// Counts successful project mutations (starting at 0), including loads.
    /// Clients key caches and dirty tracking on it instead of bumping their own.
    pub fn project_revision(&self) -> u64 {
        self.project_revision
    }
    /// What an edit would do to the current project, without doing it (`edit::preview`): its
    /// report, or why it would be refused. Nothing changes and no undo step is made.
    pub fn preview(&self, edit: ProjectEdit) -> Result<EditReport, EngineError> {
        crate::edit::preview(&self.project, edit).map_err(EngineError::Project)
    }

    /// The project currently owned by this engine.
    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn new(project: Project) -> Result<Self, EngineError> {
        Self::with_diagnostics(project, false)
    }

    /// Enable send-side timing events for loopback measurements.
    pub fn with_diagnostics(project: Project, diagnostics: bool) -> Result<Self, EngineError> {
        Self::configured(
            project,
            diagnostics,
            #[cfg(feature = "dev-hooks")]
            None,
        )
    }

    /// Start a scheduler thread; a measurement picks its phase-controlled variant.
    fn spawn_scheduler(
        project: Project,
        lookahead: Duration,
        diagnostics: bool,
        #[cfg(feature = "dev-hooks")] measured: Option<scheduler::Measured>,
    ) -> std::io::Result<scheduler::SchedulerHandle> {
        #[cfg(feature = "dev-hooks")]
        if let Some(measured) = measured {
            return scheduler::spawn_measured(project, lookahead, measured);
        }
        scheduler::spawn_with_diagnostics(project, lookahead, diagnostics)
    }

    /// Measurement host: use the scheduler's existing phase-controlled frame grid and
    /// command-application timestamps. Ordinary clients use `new`/`with_diagnostics`.
    /// Only with the `dev-hooks` feature, which release builds leave off.
    #[cfg(feature = "dev-hooks")]
    pub fn with_grid_lead(project: Project, lead: Duration) -> Result<Self, EngineError> {
        Self::with_measured(project, scheduler::Measured::lead(lead))
    }

    /// `with_grid_lead`, with arguments moved as modulators would move them.
    #[cfg(feature = "dev-hooks")]
    pub fn with_measured(
        project: Project,
        measured: scheduler::Measured,
    ) -> Result<Self, EngineError> {
        Self::configured(project, true, Some(measured))
    }

    fn configured(
        mut project: Project,
        diagnostics: bool,
        #[cfg(feature = "dev-hooks")] measured: Option<scheduler::Measured>,
    ) -> Result<Self, EngineError> {
        project.normalise_main();
        project.validate_stored().map_err(EngineError::Project)?;
        let lookahead = Duration::from_millis(12);
        let scheduler = Self::spawn_scheduler(
            project.clone(),
            lookahead,
            diagnostics,
            #[cfg(feature = "dev-hooks")]
            measured.clone(),
        )
        .map_err(EngineError::Scheduler)?;
        let published = Arc::clone(&scheduler.snapshot);
        let meter_moved = crate::meter::Moved::new(&project);
        Ok(Self {
            generation: Instant::now(),
            submission_identity: 0,
            project,
            scheduler,
            lookahead,
            diagnostics,
            #[cfg(feature = "dev-hooks")]
            measured,
            published,
            scene_changes_seen: 0,
            log: Mutex::new(StatusLog::default()),
            project_revision: 0,
            history: History::default(),
            content_id: 0,
            last_content_id: 0,
            last_gesture: AtomicU64::new(0),
            sent_watchers: Arc::default(),
            points_watchers: Arc::default(),
            points_session: AtomicU64::new(0),
            meter_moved,
            retiring: Vec::new(),
        })
    }

    /// Scheduler notifications, including optional send-side timing.
    pub fn scheduler_events(&self) -> &std::sync::mpsc::Receiver<scheduler::SchedulerEvent> {
        &self.scheduler.events
    }

    /// Drain queued scheduler events into the status digest. Clients call this
    /// each frame or prompt; events nobody drains are dropped once the queue fills.
    /// Tests that read `scheduler_events()` directly should not call it.
    pub fn poll_events(&self) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        while let Ok(event) = self.scheduler.events.try_recv() {
            log.record(event);
        }
        drop(log);
        // The tap follows the watchers within one poll, a new scheduler included.
        self.scheduler
            .tap_sent(self.sent_watchers.load(Ordering::Relaxed) > 0);
        self.scheduler.drain_sent();
        self.forget_silent_monitors();
        self.scheduler.watch_points(self.points_wanted());
    }

    /// What became of each Triggers row fired since the last call, by a clip, a hand, a note or a key. Each
    /// is told once, so one client asks.
    pub fn row_fires(&self) -> Vec<crate::activity::RowFire> {
        self.scheduler.row_fires()
    }

    /// The edits to clips' scripts that have come in since the last call: each clip, and its text, which
    /// plays from now if the clip does. Each is told once, so one client asks.
    pub fn scripts_begun(&self) -> Vec<(crate::model::ClipId, String)> {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.take_scripts_begun()
    }

    /// Have the scheduler note what `clip`'s script sends, for `script_hits`, and no other's: with None, or for
    /// any other clip, a hit costs it one load. A set just loaded starts with none, so a client says it again
    /// at each look.
    pub fn light_script(&self, clip: Option<crate::model::ClipId>) {
        self.scheduler.light_script(clip);
    }

    /// What the clip of `light_script` has sent since the last call, the oldest first. Each is told once, so one
    /// client asks; one that asks seldom is told of the newest.
    pub fn script_hits(&self) -> Vec<crate::activity::ScriptHit> {
        self.scheduler.script_hits()
    }

    /// Where the rows of `clip` stand at `now`, in step with the output that hears them first. None where the
    /// clip, or its script, isn't playing.
    pub fn script_place(
        &self,
        clip: crate::model::ClipId,
        now: Instant,
    ) -> Option<scheduler::ScriptPlace> {
        let delay = |track| {
            let outputs = self.project.sending_outputs(track);
            let first = outputs.map(|output| self.project.send_delay_ms(track, output.id));
            let first = first.reduce(f64::min);
            first.unwrap_or_else(|| self.project.effective_delay_ms(track))
        };
        lock_published(&self.published).script_place(clip, delay, now)
    }

    /// The session the generator thread should write views for: the current one while a
    /// `watch_points` is alive, else 0.
    fn points_wanted(&self) -> u64 {
        if self.points_watchers.load(Ordering::Relaxed) > 0 {
            self.points_session.load(Ordering::Relaxed)
        } else {
            0
        }
    }

    /// Ask the generator thread to keep each stream's view of its points (`Generator::view`)
    /// where `points_view` can read it, until the returned watch drops; the feed stops within one
    /// `poll_events` after the last one does. Off by default: with no watch the generator thread
    /// pays one atomic load a pass, and the scheduler thread nothing at all, watched or not.
    pub fn watch_points(&self) -> crate::points::PointsWatch {
        let (watch, first) = crate::points::PointsWatch::new(&self.points_watchers);
        if first {
            self.points_session.fetch_add(1, Ordering::Relaxed);
        }
        self.scheduler.watch_points(self.points_wanted());
        watch
    }

    /// A copy of the newest view of the points of the generator on `stream`, without waiting:
    /// `Missed` when the generator thread held the slot at that instant (keep what you had), and
    /// `Empty` while nothing watches or before the stream renders a tick in this watch.
    pub fn points_view(&self, stream: crate::generator::StreamId) -> crate::points::ViewRead {
        self.scheduler.points_view(stream)
    }

    /// What `device`, a processor, met and let go on in the last second; None while nothing has
    /// reached it. Its foot line.
    pub fn flow(&self, device: crate::model::DeviceId) -> Option<crate::sent::Flow> {
        self.scheduler
            .with_sent(|log| log.flow(device, Instant::now()))
    }

    /// Forget the records of the Monitors, Deliveries and Remaps that are off, as playback has their Device On
    /// (`device_on`), or gone from the set. The stage read Device On at each message's own beat, and
    /// what playback publishes trails it: a record newer than that is kept until it has caught up,
    /// so a Monitor its clip's lane turns on keeps the messages of that launch.
    fn forget_silent_monitors(&self) {
        if !self.scheduler.with_sent(|log| log.has_monitors()) {
            return;
        }
        let published = lock_published(&self.published);
        self.scheduler.keep_monitors(|device, newest| {
            self.project.device(device).is_some_and(|(track, device)| {
                let on = || crate::scheduler::device_on_in(&published.automation, track.id, device);
                let trails = || newest.is_some() && newest >= published.automation_at;
                let records = matches!(
                    device.kind,
                    crate::model::DeviceKind::Monitor(_)
                        | crate::model::DeviceKind::Delivery(_)
                        | crate::model::DeviceKind::Remap(_)
                );
                records && (on() || trails())
            })
        });
    }

    /// Whether `device` stands on now, as playback has it: the value an envelope or a hand gives
    /// its Device On in the published automation, else its stored switch. False for a device the
    /// set doesn't hold.
    pub fn device_on(&self, device: crate::model::DeviceId) -> bool {
        let Some((track, device)) = self.project.device(device) else {
            return false;
        };
        let published = lock_published(&self.published);
        crate::scheduler::device_on_in(&published.automation, track.id, device)
    }

    /// The value in force for `field` (`scheduler::in_force`): what an envelope drives or holds
    /// it at in the published automation, else its stored value. What the argument's control
    /// shows. None when the set doesn't hold the argument.
    pub fn value_in_force(&self, field: &crate::model::FieldRef) -> Option<f64> {
        let published = lock_published(&self.published);
        crate::scheduler::value_in_force(&self.project, &published.automation, field)
    }

    /// Stop each end of a span that `edit` sets at the other end where that stands now, so that every
    /// client's hand on one, whatever it sends, leaves the clip's or the set's other end alone.
    fn stop_ends(&self, edit: &mut ProjectEdit) {
        let stop = |target: &crate::model::ParameterRef, values: &mut [_]| {
            self.project
                .stop_ends(target, values, |field| self.value_in_force(field));
        };
        match edit {
            ProjectEdit::SetParameter { target, values } => stop(target, values),
            ProjectEdit::SetParameters(parameters) => {
                for (target, values) in parameters {
                    stop(target, values);
                }
            }
            _ => {}
        }
    }

    /// Ask the scheduler to copy every message it sends into the log, until the returned watch
    /// drops. Off by default: with no watch the scheduler's send path pays one atomic load.
    /// `poll_events` fills the log; `sent_table` and `sent_recent` read it.
    pub fn watch_sent(&self) -> crate::sent::SentWatch {
        let watch = crate::sent::SentWatch::new(&self.sent_watchers);
        self.scheduler.tap_sent(true);
        watch
    }

    /// Choose what the strips' meters gather (`crate::meter`): Peak and flow only counts, the
    /// other kinds also keep what they draw. A change starts the other kinds' tables afresh.
    pub fn set_meter_kind(&self, kind: crate::meter::MeterKind) {
        self.scheduler.set_meter_kind(kind);
    }

    pub fn meter_kind(&self) -> crate::meter::MeterKind {
        self.scheduler.meter_kind()
    }

    /// Keep an address table for `strip`'s meter whatever the kind, for its popup; `None` stops
    /// keeping it. Under Peak and flow each call starts the tables afresh; the other kinds keep
    /// theirs as they are. A group's lanes are its tracks now, so call again after
    /// the project changes; a project load starts with none.
    pub fn set_meter_focus(&self, strip: Option<crate::model::TrackId>) {
        let focus = strip.map_or_else(crate::meter::Focus::default, |strip| {
            crate::meter::Focus::of(&self.project, strip)
        });
        self.scheduler.set_meter_focus(focus);
    }

    /// Each strip's meter as of `now`, for the snapshot.
    pub(crate) fn meters_at(&self, now: Instant) -> crate::meter::Meters {
        self.scheduler.meters(&self.project, &self.meter_moved, now)
    }

    /// One row per output and address that `scope` admits, as of `now`.
    pub fn sent_table(
        &self,
        scope: &crate::sent::SentScope,
        now: Instant,
    ) -> Vec<crate::sent::AddressRow> {
        self.scheduler.with_sent(|log| log.table(scope, now))
    }

    /// The latest sent messages `scope` admits, newest first.
    pub fn sent_recent(
        &self,
        scope: &crate::sent::SentScope,
        limit: usize,
    ) -> Vec<crate::sent::SentMessage> {
        self.scheduler.with_sent(|log| log.recent(scope, limit))
    }

    /// `sent_recent`, keeping only messages whose address `wanted` accepts, so `limit` counts
    /// what is kept.
    pub fn sent_recent_matching(
        &self,
        scope: &crate::sent::SentScope,
        limit: usize,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<crate::sent::SentMessage> {
        self.scheduler
            .with_sent(|log| log.recent_matching(scope, limit, wanted))
    }

    /// What the Monitor `device` shows in its table: a row for each output and address that reached
    /// it at its place in the chain and passes its filter, as the scheduler's stage recorded them
    /// (decided 2026-12-29). None when `device` is not a Monitor. This and `monitor_recent` are the
    /// only reads a Monitor's face makes.
    pub fn monitor_table(
        &self,
        device: crate::model::DeviceId,
        now: Instant,
    ) -> Option<Vec<crate::sent::AddressRow>> {
        let (_, settings) = self.project.monitor(device)?;
        let mut rows = self
            .scheduler
            .with_sent(|log| log.monitor_table(device, now));
        rows.retain(|row| settings.admits(&row.address));
        Some(rows)
    }

    /// The latest messages that reached the Monitor `device` and pass its filter, newest first, at most `limit`. None
    /// when `device` is not a Monitor.
    pub fn monitor_recent(
        &self,
        device: crate::model::DeviceId,
        limit: usize,
    ) -> Option<Vec<crate::sent::SentMessage>> {
        let (_, settings) = self.project.monitor(device)?;
        let wanted = |address: &str| settings.admits(address);
        Some(
            self.scheduler
                .with_sent(|log| log.monitor_recent(device, limit, wanted)),
        )
    }

    /// Every address that has reached `device` at its place in the chain, with its latest arguments, the
    /// one that came last first: what the menu of a Messages field offers. Only a device whose messages
    /// the scheduler's stage records has any, from when it was last switched on.
    pub fn passing(&self, device: crate::model::DeviceId) -> Vec<crate::sent::Passing> {
        self.scheduler.with_sent(|log| log.passing(device))
    }

    /// Messages the tap had to drop because the log was not drained fast enough.
    pub fn sent_dropped(&self) -> u64 {
        self.scheduler.with_sent(|log| log.dropped())
    }

    /// A sent message's time as wall-clock time.
    pub fn sent_wall_time(&self, at: Instant) -> std::time::SystemTime {
        self.scheduler.with_sent(|log| log.wall_time(at))
    }

    pub fn track_id_by_name(&self, name: &str) -> Option<TrackId> {
        self.project
            .clip_tracks()
            .find(|track| track.name == name)
            .map(|track| track.id)
    }

    /// Commands enqueue scheduler changes; owned project data updates immediately.
    /// Playback snapshots catch up asynchronously, and scheduler failures surface
    /// in status. Loading starts the replacement scheduler before dropping the old
    /// one, so their threads can briefly overlap (neither owns an exclusive socket).
    /// Run one command. An edit's report says what it removed or converted beyond what it
    /// named; every other command reports nothing.
    pub fn execute(&mut self, command: Command) -> Result<EditReport, EngineError> {
        let context = self.command_context(Receipt {
            received_at: Instant::now(),
            sequence: None,
        });
        self.execute_with_context(command, context)
    }

    pub fn command_context(&self, receipt: Receipt) -> CommandContext {
        CommandContext {
            receipt,
            generation: self.generation,
            gesture: None,
        }
    }

    /// Preserve local receipt through client selection, parsing and validation work.
    /// Keep the set's tempo and signature in step with what launched scenes set on the
    /// transport, so a save keeps them, as Live saves the tempo a scene launch set. The change
    /// is no undo step: in Live a scene launch isn't an edit (decided 2026-12-10). Clients call
    /// this each frame or prompt, and every command calls it first. True when the set changed.
    pub fn follow_transport(&mut self) -> bool {
        let set = lock_published(&self.published).scene_set;
        if set.changes == self.scene_changes_seen {
            return false;
        }
        self.scene_changes_seen = set.changes;
        let mut project = self.project.clone();
        if let Some(tempo) = set.tempo {
            project.tempo = tempo;
        }
        if let Some(signature) = set.signature {
            project.time_signature = signature;
        }
        if project == self.project {
            return false;
        }
        self.commit(project, None, None, Vec::new());
        true
    }

    pub fn execute_with_context(
        &mut self,
        command: Command,
        context: CommandContext,
    ) -> Result<EditReport, EngineError> {
        // A command reads and edits the set as the transport has left it.
        self.follow_transport();
        let submitted_at = Instant::now();
        self.submission_identity = self.submission_identity.wrapping_add(1);
        let submission = Submission {
            context,
            submitted_at,
            identity: self.submission_identity,
            valid_generation: context.generation == self.generation
                && context.receipt.received_at >= self.generation,
        };
        match command {
            Command::ReEnableAutomation { fields } => {
                self.scheduler
                    .send(scheduler::SchedulerCommand::ReEnableAutomation(fields))
                    .map_err(EngineError::Scheduler)?;
            }
            Command::CaptureToClip {
                track,
                arguments,
                destination,
            } => {
                let arguments = crate::edit::whole_controls(self.project(), track, arguments);
                let values = arguments
                    .into_iter()
                    .map(|argument| {
                        let value = self.value_in_force(&argument.on(track)).ok_or_else(|| {
                            EngineError::Project(crate::model::ModelError(
                                "argument not found".into(),
                            ))
                        })?;
                        Ok((argument, value))
                    })
                    .collect::<Result<Vec<_>, EngineError>>()?;
                return self.execute_with_context(
                    Command::Edit(ProjectEdit::CaptureToClip {
                        track,
                        values,
                        destination,
                    }),
                    context,
                );
            }
            Command::Edit(mut edit) => {
                self.stop_ends(&mut edit);
                let fields = match &edit {
                    ProjectEdit::SetParameter { target, values } => values
                        .iter()
                        .map(|(field, _)| crate::model::FieldRef {
                            parameter: target.clone(),
                            field: field.clone(),
                        })
                        .collect(),
                    ProjectEdit::SetParameters(parameters) => parameters
                        .iter()
                        .flat_map(|(target, values)| {
                            values.iter().map(|(field, _)| crate::model::FieldRef {
                                parameter: target.clone(),
                                field: field.clone(),
                            })
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                let step = edit.makes_step().then(|| edit.label());
                let quiet = edit.silent();
                let speeds = match &edit {
                    ProjectEdit::ChangeClipSpeed {
                        track,
                        slot,
                        change,
                    } => self
                        .project
                        .clip(*track, *slot)
                        .map(|clip| ClipSpeed {
                            track: *track,
                            clip: clip.id,
                            doublings: change.doublings(),
                        })
                        .into_iter()
                        .collect(),
                    _ => Vec::new(),
                };
                let mut project = self.project.clone();
                let report =
                    crate::edit::apply(&mut project, edit).map_err(EngineError::Project)?;
                self.apply_parameter_edit(project, fields, step, context.gesture, quiet, speeds)?;
                return Ok(report);
            }
            Command::LoadProject(mut project) => {
                project.normalise_main();
                project.validate_stored().map_err(EngineError::Project)?;
                let scheduler = Self::spawn_scheduler(
                    project.clone(),
                    self.lookahead,
                    self.diagnostics,
                    #[cfg(feature = "dev-hooks")]
                    self.measured.clone(),
                )
                .map_err(EngineError::Scheduler)?;
                // The new scheduler's meter starts at the default kind; the choice is the
                // user's, not the project's, so it carries across.
                scheduler.set_meter_kind(self.scheduler.meter_kind());
                scheduler.watch_points(self.points_wanted());
                self.published = Arc::clone(&scheduler.snapshot);
                self.scene_changes_seen = 0;
                self.retiring.retain(|retiring| !retiring.is_finished());
                let old = std::mem::replace(&mut self.scheduler, scheduler);
                self.retiring.extend(retire(old));
                self.generation = Instant::now();
                *self.log.lock().unwrap_or_else(|e| e.into_inner()) = StatusLog::default();
                self.project = project;
                self.meter_moved = crate::meter::Moved::new(&self.project);
                self.history.clear();
                self.content_id = self.fresh_content_id();
                self.bump_revision();
            }
            Command::Undo => return self.step_history(restore::Direction::Undo),
            Command::Redo => return self.step_history(restore::Direction::Redo),
            Command::SetTempo(bpm) => {
                let tempo = Tempo::new(bpm).map_err(EngineError::InvalidTempo)?;
                self.scheduler
                    .send(scheduler::SchedulerCommand::SetTempo(tempo))
                    .map_err(EngineError::Scheduler)?;
                // Keep the owned project current so a save writes the new tempo.
                let mut project = self.project.clone();
                project.tempo = tempo;
                self.commit(project, Some(SET_TEMPO), context.gesture, Vec::new());
            }
            Command::SetTimeSignature(signature) => {
                signature
                    .check_transport_range()
                    .map_err(EngineError::Project)?;
                self.scheduler
                    .send(scheduler::SchedulerCommand::SetTimeSignature(signature))
                    .map_err(EngineError::Scheduler)?;
                let mut project = self.project.clone();
                project.time_signature = signature;
                let label = Some(SET_TIME_SIGNATURE);
                self.commit(project, label, context.gesture, Vec::new());
            }
            Command::SetFollowActionsEnabled(value) => {
                self.scheduler
                    .send(scheduler::SchedulerCommand::SetFollowActionsEnabled(value))
                    .map_err(EngineError::Scheduler)?;
                let mut project = self.project.clone();
                project.follow_actions_enabled = value;
                let label = Some("Set Follow Actions");
                self.commit(project, label, context.gesture, Vec::new());
            }
            Command::SetGlobalQuantisation(value) => {
                value.validate().map_err(EngineError::InvalidQuantisation)?;
                self.scheduler
                    .send(scheduler::SchedulerCommand::SetGlobalQuantisation(value))
                    .map_err(EngineError::Scheduler)?;
                let mut project = self.project.clone();
                project.global_quantisation = value;
                let label = Some("Set Global Quantisation");
                self.commit(project, label, context.gesture, Vec::new());
            }
            Command::FireEvent { track, event } => {
                if self.project.event(track, &event).is_none() {
                    return Err(EngineError::UnknownEvent { track, event });
                }
                self.scheduler
                    .send(scheduler::SchedulerCommand::FireEvent(track, event))
                    .map_err(EngineError::Scheduler)?;
            }
            Command::SendAll { device } => {
                let kind = self.project.device(device).map(|(_, device)| &device.kind);
                if !matches!(kind, Some(crate::model::DeviceKind::Delivery(_))) {
                    return Err(EngineError::Project(crate::model::ModelError(
                        "not a Delivery".into(),
                    )));
                }
                self.scheduler
                    .send(scheduler::SchedulerCommand::SendAll(device))
                    .map_err(EngineError::Scheduler)?;
            }
            Command::LaunchClip { track, slot } => {
                self.validate_slot_launch(track, slot)?;
                self.scheduler
                    .send_with_context(scheduler::SchedulerCommand::Launch(track, slot), submission)
                    .map_err(EngineError::Scheduler)?;
            }
            Command::LaunchGroupSlot { group, slot } => {
                let members = self
                    .project
                    .descendant_clip_track_ids(group)
                    .ok_or(EngineError::UnknownGroup(group))?;
                // Validate the complete batch before enqueuing any launch/stop.
                for track in members {
                    self.validate_slot_launch(track, slot)?;
                }
                self.scheduler
                    .send_with_context(
                        scheduler::SchedulerCommand::LaunchGroupSlot(group, slot),
                        submission,
                    )
                    .map_err(EngineError::Scheduler)?;
            }
            Command::LaunchScene { scene } => {
                if !self.project.scenes.iter().any(|s| s.id == scene) {
                    return Err(EngineError::UnknownScene(scene));
                }
                self.scheduler
                    .send_with_context(scheduler::SchedulerCommand::LaunchScene(scene), submission)
                    .map_err(EngineError::Scheduler)?;
            }
            Command::CancelSceneLaunch => self
                .scheduler
                .send(scheduler::SchedulerCommand::CancelSceneLaunch)
                .map_err(EngineError::Scheduler)?,
            Command::StopGroup { group } => {
                if self.project.descendant_clip_track_ids(group).is_none() {
                    return Err(EngineError::UnknownGroup(group));
                }
                self.scheduler
                    .send_with_context(scheduler::SchedulerCommand::StopGroup(group), submission)
                    .map_err(EngineError::Scheduler)?;
            }
            Command::StopTrack { track } => {
                if self.project.track(track).is_none() {
                    return Err(EngineError::UnknownTrack(track));
                }
                self.scheduler
                    .send_with_context(scheduler::SchedulerCommand::StopTrack(track), submission)
                    .map_err(EngineError::Scheduler)?;
            }
            Command::Play => self
                .scheduler
                .send(scheduler::SchedulerCommand::Play)
                .map_err(EngineError::Scheduler)?,
            Command::Stop => self
                .scheduler
                .send(scheduler::SchedulerCommand::Stop)
                .map_err(EngineError::Scheduler)?,
            Command::StopAll => self
                .scheduler
                .send_with_context(scheduler::SchedulerCommand::StopAll, submission)
                .map_err(EngineError::Scheduler)?,
        }
        Ok(EditReport::default())
    }

    fn validate_slot_launch(&self, track: TrackId, slot: usize) -> Result<(), EngineError> {
        let data = self
            .project
            .clip_tracks()
            .find(|t| t.id == track)
            .ok_or(EngineError::UnknownTrack(track))?;
        data.slots
            .get(slot)
            .ok_or_else(|| EngineError::UnknownSlot {
                track,
                track_name: data.name.clone(),
                slot,
            })?;
        Ok(())
    }

    /// The running scheduler's generator-thread token (`SchedulerHandle::generator_thread`).
    #[cfg(test)]
    pub(crate) fn generator_thread(&self) -> std::sync::Weak<()> {
        self.scheduler.generator_thread()
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = lock_published(&self.published).clone();
        let now = Instant::now();
        let ticks = if state.playing {
            let elapsed = now.saturating_duration_since(state.anchor).as_secs_f64();
            let advance = (elapsed * state.tempo.bpm() / 60.0 * TICKS_PER_BEAT as f64).floor();
            state
                .beat
                .ticks()
                .saturating_add(advance.max(0.0).min(u64::MAX as f64) as u64)
        } else {
            state.beat.ticks()
        };
        let current = BeatTime(ticks);
        let mut clip_positions = state.clip_positions.clone();
        let mut lane_positions = state.lane_positions.clone();
        for voice in state.tracks.iter().filter(|v| v.launch <= current) {
            let at = state
                .pending_stops
                .iter()
                .filter(|(id, _)| *id == voice.track)
                .fold(current, |at, (_, stop)| at.min(*stop));
            voice.remember_at(at, &mut clip_positions, &mut lane_positions);
        }
        let tracks = self
            .project
            .clip_tracks()
            .map(|track| {
                let voices: Vec<_> = state
                    .tracks
                    .iter()
                    .filter(|v| v.track == track.id)
                    .collect();
                let playing = voices
                    .iter()
                    .filter(|v| {
                        v.launch <= current
                            && v.cutoff.is_none_or(|end| end > current)
                            && !state
                                .pending_stops
                                .iter()
                                .any(|(id, beat)| *id == track.id && *beat <= current)
                    })
                    .max_by_key(|v| v.launch);
                let triggered = voices
                    .iter()
                    .filter(|v| v.launch > current)
                    .min_by_key(|v| v.launch)
                    .map(|v| TriggeredSlot {
                        slot: v.slot,
                        launch_beat: v.launch,
                    });
                let position =
                    playing.map(|v| v.position_at(current).ticks() as f64 / TICKS_PER_BEAT as f64);
                let pass_progress = playing.map(|v| v.pass_progress_at(current));
                TrackSnapshot {
                    empty_route: self.project.resolved_route(track.id).is_empty(),
                    id: track.id,
                    playing_slot: playing.map(|v| v.slot),
                    triggered,
                    play_position_beats: position,
                    pass_progress,
                    next_follow_beat: playing.and_then(|v| v.next_follow_beat),
                    queued_follow_slot: playing.and_then(|v| v.queued_follow_slot),
                }
            })
            .collect();
        Snapshot {
            playing: state.playing,
            tempo_bpm: state.tempo.bpm(),
            time_signature: state.meter.signature,
            meter: state.meter,
            current_beat: current,
            global_quantisation: state.global_quantisation,
            pending_stops: state.pending_stops,
            pending_stop_slots: state.pending_stop_slots,
            last_triggered_scene: state.last_triggered_scene,
            queued_follow_scene: state.queued_follow_scene,
            scene_follow: state
                .scene_follow
                .map(|span| SceneFollowProgress::at(span, current)),
            tracks,
            clip_positions,
            lane_positions,
            automation: state.automation,
            modulated: state.modulated,
            waves: state.waves,
            generators: state.generators,
            unresolved_outputs: self.scheduler.unresolved_outputs(),
            active_outputs: self.scheduler.active_outputs(),
            active_tracks: self.scheduler.active_tracks(),
            output_throughput: self.scheduler.output_throughput(now),
            meters: self.meters_at(now),
            status: self
                .log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .status(state.failure),
        }
    }
}

mod restore;

/// Stop a replaced scheduler on a thread of its own, returning the thread to join. Its shutdown
/// sends each generator's End messages at their delayed times through the routes as they stood,
/// about 1.2 s on a +1000 ms route, and the GUI loads a set from its update loop, so waiting for
/// it here would freeze the window. If no thread can be spawned, it stops here, as before.
fn retire(scheduler: SchedulerHandle) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("qtable-retire".into())
        .spawn(move || drop(scheduler))
        .ok()
}

#[cfg(test)]
mod clip_speed_tests;
#[cfg(test)]
mod generator_tests;
#[cfg(test)]
mod override_tests;
#[cfg(test)]
mod tests {
    use super::*;
    /// An undo is checked and its send controls built on the engine's thread, as an edit's are:
    /// the scheduler only merges. The engine's control cache then matches the restored set, so
    /// the next edit builds only its own track's controls again.
    #[test]
    fn an_undo_builds_its_controls_here_and_keeps_the_cache_in_step() {
        use crate::edit::ProjectEdit;
        use crate::model::*;
        use crate::scheduler::built_controls as built;
        use qtable_test_support::TestReceiver;
        let receiver = TestReceiver::bind().unwrap();
        let mut project = Project {
            outputs: vec![Track::new_output(
                TrackId(201),
                "test",
                "127.0.0.1",
                receiver.addr().port(),
            )],
            ..Project::default()
        };
        for id in 1..=2 {
            let mut track = Track::new(TrackId(id), format!("t{id}"), 0).with_probe();
            track.set_probe_on(true);
            track.route = Route::single(TrackId(201));
            project.tracks.push(track);
        }
        let mut engine = Engine::new(project).unwrap();
        let rename = |track: u64, name: &str| {
            Command::Edit(ProjectEdit::RenameTrack {
                track: TrackId(track),
                name: name.into(),
            })
        };
        built::reset();
        engine.execute(rename(1, "renamed")).unwrap();
        let one = built::controls();
        assert!(one > 0, "track 1 sends something");
        built::reset();
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project.tracks[0].name, "t1");
        assert_eq!(built::controls(), one, "track 1's controls, built here");
        built::reset();
        engine.execute(rename(2, "renamed")).unwrap();
        assert_eq!(
            built::controls(),
            one,
            "track 2's controls alone: the cache already holds track 1 as restored"
        );
    }
    #[test]
    fn measurement_host_exposes_application_timestamps_after_project_reload() {
        use crate::scheduler::SchedulerEvent;
        let mut engine =
            Engine::with_grid_lead(Project::default(), Duration::from_micros(50)).unwrap();
        engine
            .execute(Command::LoadProject(Project::default()))
            .unwrap();
        let before = Instant::now();
        engine.execute(Command::SetTempo(121.0)).unwrap();
        let until = before + Duration::from_secs(2);
        loop {
            match engine
                .scheduler_events()
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap()
            {
                SchedulerEvent::CommandApplied { arrived, applied } => {
                    assert!(before <= arrived && arrived <= applied);
                    break;
                }
                SchedulerEvent::Error(error) => panic!("{error}"),
                _ => {}
            }
        }
    }
    #[test]
    fn parameter_commands_mark_the_narrow_path_without_a_full_sync() {
        parameter_command_marks(false);
    }
    #[test]
    fn parameter_batches_use_one_narrow_command_without_a_full_sync() {
        parameter_command_marks(true);
    }
    fn parameter_command_marks(batch: bool) {
        use crate::edit::ProjectEdit;
        use crate::model::*;
        use crate::scheduler::SchedulerEvent;
        use qtable_test_support::TestReceiver;
        let receiver = TestReceiver::bind().unwrap();
        let project = Project {
            tracks: vec![
                Track::new(TrackId(1), "track", 0).with_probe(),
                Track::new(TrackId(2), "other", 0).with_probe(),
            ],
            outputs: vec![Track::new_output(
                TrackId(201),
                "test",
                "127.0.0.1",
                receiver.addr().port(),
            )],
            ..Project::default()
        };
        let field = FieldRef::probe_level(TrackId(1));
        let mut engine = Engine::new(project).unwrap();
        engine.scheduler =
            scheduler::spawn_with_marks(engine.project.clone(), Duration::from_millis(5)).unwrap();
        engine.published = Arc::clone(&engine.scheduler.snapshot);
        let edit = if batch {
            ProjectEdit::SetParameters(vec![
                (field.parameter, vec![(field.field, 0.4)]),
                (
                    ParameterRef::probe_level(TrackId(2)),
                    vec![(FieldKey("value".into()), 0.6)],
                ),
            ])
        } else {
            ProjectEdit::SetParameter {
                target: field.parameter,
                values: vec![(field.field, 0.4)],
            }
        };
        engine.execute(Command::Edit(edit)).unwrap();
        let until = Instant::now() + Duration::from_secs(1);
        let mut labels = Vec::new();
        while !labels.contains(&"command.end") {
            match engine
                .scheduler_events()
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap()
            {
                SchedulerEvent::Marks(batch) => {
                    labels.extend(batch.into_iter().map(|(label, _)| label))
                }
                SchedulerEvent::Error(error) => panic!("{error}"),
                _ => {}
            }
        }
        let start = labels
            .iter()
            .position(|label| *label == "command.begin")
            .unwrap();
        let labels = &labels[start..];
        let begin = labels
            .iter()
            .position(|label| *label == "parameters.begin")
            .unwrap();
        let end = labels
            .iter()
            .position(|label| *label == "parameters.end")
            .unwrap();
        assert!(begin < end);
        assert_eq!(
            labels
                .iter()
                .filter(|label| **label == "parameters.begin")
                .count(),
            1
        );
        assert_eq!(
            labels
                .iter()
                .filter(|label| **label == "command.begin")
                .count(),
            1
        );
        assert!(!labels.contains(&"sync.begin"), "{labels:?}");
    }
}
