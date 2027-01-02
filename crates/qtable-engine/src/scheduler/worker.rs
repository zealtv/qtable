//! Playback thread, command handling and scheduler diagnostics.
use super::*;

#[derive(Clone, Debug)]
pub enum SchedulerCommand {
    Launch(TrackId, usize),
    FireEvent(TrackId, crate::model::EventRef),
    LaunchScene(SceneId),
    CancelSceneLaunch,
    LaunchGroupSlot(TrackId, usize),
    StopTrack(TrackId),
    StopGroup(TrackId),
    StopAll,
    Play,
    Stop,
    SetTempo(Tempo),
    SetTimeSignature(crate::model::TimeSignature),
    SetGlobalQuantisation(GlobalQuantisation),
    SetFollowActionsEnabled(bool),
    /// Raw snapshots are checked on the scheduler thread.
    UpdateProject(Project),
    /// Already checked by the engine, with its send controls built on the engine's thread; the
    /// opaque payload prevents bypass by clients.
    UpdateValidatedProject(parameter_controls::PreparedProject),
    /// Engine-validated snapshot differing only in the named stored values. Structural,
    /// routing, definition and output-setting edits must use UpdateProject instead.
    UpdateParameters(crate::ingress::ValueEdit),
    ReEnableAutomation(Option<Vec<crate::model::FieldRef>>),
    /// Send All of a Delivery: every value it remembers, once more.
    SendAll(crate::model::DeviceId),
    /// From the resolver thread: an output's endpoint is now known.
    Resolved(crate::model::Track, SocketAddr),
    Shutdown,
}

// Boxing `FrameSent`'s profile would allocate on the scheduler thread for every diagnosed frame,
// and change what measurements compare; the events only pass through a bounded channel.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum SchedulerEvent {
    TrackSilent(TrackId),
    /// Bounded by the ordinary event queue; loss is counted by EventsDropped.
    LaunchAdmission {
        received: Instant,
        enqueued: Instant,
        dequeued: Instant,
        effective: Instant,
        submission: Option<u64>,
        sequence: Option<u64>,
        outcome: AdmissionOutcome,
    },
    /// First message too large for a bundle from this output in this session.
    OutputOversize {
        output: TrackId,
        name: String,
    },
    /// Optional timing for one parameter frame (including off-grid transport start).
    FrameSent {
        output: TrackId,
        due: Instant,
        lateness: Duration,
        /// Time spent before this output stage began dispatching the frame.
        entry_lateness: Duration,
        messages: usize,
        profile: FrameProfile,
    },
    /// A generator's stream fell silent for over a second with its gate open
    /// (decided 2026-12-03). Once per stall; a block arriving clears it. `name` is "track · device".
    StreamStalled {
        track: TrackId,
        device: crate::model::DeviceId,
        name: String,
    },
    /// A generator had a fault of this kind for the first time this session (decided
    /// 2026-12-03): it panicked (and stopped), fell behind, or emitted what it may not and was cut; or the
    /// queue to the scheduler was full. Counts go in the snapshot. `name` is "track · device".
    GeneratorFault {
        track: TrackId,
        device: crate::model::DeviceId,
        name: String,
        fault: crate::generator::Fault,
    },
    /// A clip hit was skipped because its message reads a Surface value its track doesn't have
    /// (decided 2026-12-20): sent once per launch of the clip, the report built when planned.
    SkippedSend(std::sync::Arc<super::SkippedSend>),
    /// What went wrong with a clip's script as it played: sent once per launch of the clip.
    Script(super::ScriptNote),
    /// An edit to a clip's script has come in: `text`, as the set has it, is what plays from now if the clip
    /// does. Sent once for each edit that can be read, but where one replaces another that still waited.
    ScriptBegan {
        clip: crate::model::ClipId,
        text: String,
    },
    /// Transport anchor, also useful for measuring intended deadlines in tests.
    Playing(Instant),
    Error(io::Error),
    /// Events the full queue had to drop since the previous report of this kind.
    EventsDropped {
        count: u64,
    },
    /// Aggregated count of stale OSC packets discarded during catch-up.
    DroppedLateSends {
        count: u64,
    },
    /// Optional send-side timing, captured immediately before calling the sender.
    Sent {
        due: Instant,
        lateness: Duration,
    },
    /// Diagnostics (`dev-hooks` feature): named instants on the scheduler thread (command
    /// handling, automation sync, planning), oldest first. Drained while no send is due within 1 ms.
    #[cfg(feature = "dev-hooks")]
    Marks(Vec<(&'static str, Instant)>),
    /// Measurements only (`dev-hooks` feature; `spawn_with_grid_lead`, `spawn_with_marks`): a
    /// command taken off the channel at `arrived` began to apply at `applied`.
    #[cfg(feature = "dev-hooks")]
    CommandApplied {
        arrived: Instant,
        applied: Instant,
    },
    /// Measurements only: one structural command, from handler entry through completion.
    #[cfg(feature = "dev-hooks")]
    ProjectApplied {
        started: Instant,
        completed: Instant,
        cpu: Option<Duration>,
    },
    /// Measurements only (`dev-hooks` feature, with packet diagnostics): one generator tick sent on
    /// one route, reported once its last message has gone. `due` is the tick's stamp plus the
    /// route's offset; `first` is the instant just before its first packet's send call (the clip
    /// `Sent` endpoint), `last` the instant its last packet's send call returned (the `FrameSent`
    /// endpoint), and `longest` the longest single send call among its packets. They are instants,
    /// not lateness, so that a send before `due` shows as one.
    #[cfg(feature = "dev-hooks")]
    StreamTickSent {
        output: TrackId,
        tick: u64,
        due: Instant,
        first: Instant,
        last: Instant,
        longest: Duration,
        packets: u32,
        messages: u32,
    },
}

/// Phase boundaries of one diagnosed frame, as offsets after its due time. Completion is
/// the frame's `lateness`; dispatch entry is its `entry_lateness`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameProfile {
    /// The exact jump that made this send due: slot lookup's start and end.
    pub jump: Option<(Duration, Duration)>,
    /// The pass that let the frame go (observed; a busy worker can reach it after the cap).
    pub released: Duration,
    /// The last pass that held a grid frame back for a cluster (the cap: under 4 ms).
    pub withheld_last: Option<Duration>,
    pub began: Duration,
    /// Every considered slot sampled and prepared.
    pub prepared: Duration,
    /// Budget selection done and messages built, just before transmission.
    pub built: Duration,
    pub send: crate::sender::SendTiming,
    pub slots: usize,
    /// Slots the frame considered and sampled; an exact jump considers only its own.
    pub considered: usize,
    pub sampled: usize,
    /// Values the frame found overwritten before any frame sent them.
    pub merged: u64,
}

/// Capacity of the scheduler's event queue; events beyond it are dropped.
const EVENT_QUEUE: usize = 4096;
/// With phase marks: a worker pass this long after the last is recorded as a gap.
const GAP: Duration = Duration::from_micros(20);
/// With phase marks: housekeeping between deadlines is recorded when it takes this long.
const HOUSEKEEPING: Duration = Duration::from_micros(10);

pub(super) fn next_send(pending: &VecDeque<DueEvent>) -> Option<Instant> {
    pending
        .iter()
        .find(|event| {
            matches!(
                event.action,
                PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. }
            )
        })
        .map(|event| event.at)
}

/// The remaining clip events at `now` (planned `Send`s, `Automate`s and `Run`s, then queued manual hits),
/// as `cluster::release` judges a due grid frame against them, with the horizon of the plan
/// behind `pending`.
pub(super) fn chain(
    pending: &VecDeque<DueEvent>,
    oneshots: &oneshots::Queue,
    horizon: Instant,
    now: Instant,
    held: &commands::Hold,
) -> output_stage::cluster::Chain {
    let planned = pending
        .iter()
        .filter(|event| {
            matches!(
                event.action,
                PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. }
            )
        })
        .map(|event| event.at);
    output_stage::cluster::Chain::summarise(planned, oneshots.due_times(), horizon, now)
        .yielding(held.yield_from())
}

pub struct SchedulerHandle {
    commands: CommandSender,
    pub events: Receiver<SchedulerEvent>,
    worker: Option<JoinHandle<()>>,
    pub snapshot: Arc<Mutex<PublishedState>>,
    unresolved: crate::resolver::Status,
    activity: Arc<crate::activity::Activity>,
    throughput: Arc<output_stage::throughput::Published>,
    sent: Mutex<crate::sent::SentLog>,
    sent_switch: Arc<crate::sent::Switch>,
    /// The generators' views of their points, written by the generator thread (`crate::points`).
    views: Arc<crate::points::Views>,
    meter: crate::meter::MeterReader,
    /// Another send end of the block queue the generator thread sends by: the tests' way to
    /// hand-feed blocks.
    #[cfg_attr(not(test), allow(dead_code))]
    blocks: mpsc::SyncSender<crate::generator::Block>,
    /// Held by the generator thread while it runs.
    #[cfg(test)]
    generator_thread: std::sync::Weak<()>,
    /// The send controls last handed to the scheduler, which the next prepared project's are
    /// built from: each strip's are built again only where what they read changed.
    controls: parameter_controls::Controls,
    /// Where the scripts' thread is left for the scheduler, and whether it was.
    scripts: ScriptsSlot,
    scripts_hosted: bool,
}

impl SchedulerHandle {
    /// An engine-checked project for `UpdateValidatedProject`, with its send controls built here,
    /// on the caller's thread, so the scheduler only merges the changed strips' slots. A `quiet`
    /// update's new slots owe no send (an import or a preset's load, its undo and its redo).
    pub(crate) fn prepare(
        &mut self,
        project: crate::ingress::ValidatedProject,
        quiet: bool,
    ) -> SchedulerCommand {
        let prepared = self.controls.prepare(project);
        if !self.scripts_hosted && !self.controls.programs().is_empty() {
            // Where it can't be started the scheduler tries again, and says why not.
            let scripts = super::scripts::Scripts::spawn().ok();
            *self.scripts.lock().unwrap_or_else(|e| e.into_inner()) = scripts;
            self.scripts_hosted = true;
        }
        SchedulerCommand::UpdateValidatedProject(if quiet { prepared.quiet() } else { prepared })
    }

    /// Outputs the scheduler cannot send to yet, with the reason.
    pub fn unresolved_outputs(&self) -> Vec<crate::resolver::UnresolvedOutput> {
        crate::resolver::list(&self.unresolved)
    }
}

impl SchedulerHandle {
    pub fn output_throughput(&self, now: Instant) -> Vec<(TrackId, super::Throughput)> {
        self.throughput.read(now)
    }

    /// Switch the copy of each sent message on or off (see `crate::sent`). `Engine` does this
    /// from its watchers; direct scheduler clients, such as a measurement harness, do it here.
    pub fn tap_sent(&self, on: bool) {
        self.sent_switch.set(on);
    }

    /// Have the generator thread write its streams' views for watch `session` (0: stop). `Engine`
    /// does this from its point watches (`Engine::watch_points`).
    pub fn watch_points(&self, session: u64) {
        self.views.set_session(session);
    }

    /// A copy of a stream's newest view, without waiting (`crate::points`).
    pub fn points_view(&self, stream: crate::generator::StreamId) -> crate::points::ViewRead {
        self.views.read(stream)
    }

    /// The view slots, as the generator thread writes them.
    #[cfg(test)]
    pub(crate) fn views(&self) -> &crate::points::Views {
        &self.views
    }

    /// Move the queued copies into the log. `Engine::poll_events` does this; a direct client
    /// calls it as often as it wants to read.
    pub fn drain_sent(&self) {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).drain();
    }

    /// Forget what these devices sent (`SentLog::forget`).
    pub(crate) fn forget_sent(&self, devices: &[crate::model::DeviceId]) {
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget(devices);
    }

    /// Forget the records of the Monitors `keep` refuses (`SentLog::keep_monitors`).
    pub(crate) fn keep_monitors(
        &self,
        keep: impl Fn(crate::model::DeviceId, Option<Instant>) -> bool,
    ) {
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keep_monitors(keep);
    }

    /// Read the log of what was sent.
    pub fn with_sent<R>(&self, read: impl FnOnce(&crate::sent::SentLog) -> R) -> R {
        read(&self.sent.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Choose what the meter feed gathers from now on (`crate::meter`).
    pub fn set_meter_kind(&self, kind: crate::meter::MeterKind) {
        self.meter.set_kind(kind);
    }

    pub fn meter_kind(&self) -> crate::meter::MeterKind {
        self.meter.kind()
    }

    /// Keep an address table for these lanes under any kind (`crate::meter`, "Focus").
    pub fn set_meter_focus(&self, focus: crate::meter::Focus) {
        self.meter.set_focus(focus);
    }

    /// Each strip's meter, as of `now`.
    pub(crate) fn meters(
        &self,
        project: &Project,
        moved: &crate::meter::Moved,
        now: Instant,
    ) -> crate::meter::Meters {
        self.meter.read(project, moved, now)
    }

    /// Outputs that sent a packet recently.
    pub fn active_outputs(&self) -> Vec<crate::model::TrackId> {
        self.activity.active(Instant::now())
    }

    /// Tracks that sent a packet recently.
    pub fn active_tracks(&self) -> Vec<crate::model::TrackId> {
        self.activity.active_tracks(Instant::now())
    }

    /// The Triggers rows fired since the last call.
    pub fn row_fires(&self) -> Vec<crate::activity::RowFire> {
        self.activity.row_fires()
    }

    /// Have the hits of this clip's script set down for `script_hits`, and no other's.
    pub fn light_script(&self, clip: Option<crate::model::ClipId>) {
        self.activity.lights.watch(clip);
    }

    /// What the watched clip's script has sent since the last call.
    pub fn script_hits(&self) -> Vec<crate::activity::ScriptHit> {
        self.activity.lights.hits()
    }

    /// A token this scheduler's generator thread holds while it runs: it can't be upgraded once
    /// the thread has ended.
    #[cfg(test)]
    pub(crate) fn generator_thread(&self) -> std::sync::Weak<()> {
        self.generator_thread.clone()
    }

    /// The send end of the queue that carries generator blocks to the scheduler.
    #[cfg(test)]
    pub(crate) fn blocks(&self) -> mpsc::SyncSender<crate::generator::Block> {
        self.blocks.clone()
    }

    pub(crate) fn send_with_context(
        &self,
        command: SchedulerCommand,
        context: crate::ingress::Submission,
    ) -> io::Result<()> {
        self.commands.send_with_context(command, Some(context))
    }

    pub fn send(&self, command: SchedulerCommand) -> io::Result<()> {
        self.commands.send(command)
    }
}
impl Drop for SchedulerHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(SchedulerCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Create the playback thread and request asynchronous endpoint resolution.
/// Coarse waits use recv_timeout (commands interrupt them); the last 6 ms
/// before a clip send and the last 1 ms before an output frame spin while
/// polling commands. Clip events due soon go before a frame or a command
/// that would delay them. Planned candidates are cached until dispatch
/// or a command invalidates them. macOS uses USER_INTERACTIVE thread QoS.
/// This is best-effort timing, not a realtime OS.
pub fn spawn(project: Project, lookahead: Duration) -> io::Result<SchedulerHandle> {
    spawn_with_diagnostics(project, lookahead, false)
}

/// Enable per-packet send timing for measurements; ordinary playback emits no diagnostics.
pub fn spawn_with_diagnostics(
    project: Project,
    lookahead: Duration,
    diagnostics: bool,
) -> io::Result<SchedulerHandle> {
    spawn_configured(
        project,
        lookahead,
        measurements::Diagnostics::packets(diagnostics),
    )
}

#[cfg(test)]
mod aside_tests;
mod control;
mod dispatch;
#[cfg(test)]
mod held_beat_turn_tests;
#[cfg(test)]
mod housekeeping_tests;
#[cfg(test)]
mod late_event_tests;
#[cfg(test)]
mod on_stop_tests;
mod playback;
#[cfg(test)]
mod script_control_tests;
#[cfg(test)]
mod script_read_tests;
pub(super) mod script_rows;
#[cfg(test)]
mod script_tests;
mod scripts;
#[cfg(test)]
mod setter_tests;
mod setters;
#[cfg(test)]
pub(super) use playback::{housekeeps, plans, stream_clear};

/// State owned exclusively by the playback thread. Clients communicate through WorkerIo.
struct Worker {
    planner: Planner,
    sender: OscSender,
    clock: InternalClock,
    io: WorkerIo,
    #[cfg(feature = "dev-hooks")]
    diagnostics: measurements::Diagnostics,
    pending: VecDeque<DueEvent>,
    backlogs: turns::Backlogs,
    /// What the beats that wrote read, for the sends still to go.
    carries: carry::Carries,
    held: commands::Hold,
    /// The Send Alls that let everything else pass.
    aside: commands::aside::Aside,
    effective_floor: commands::EffectiveFloor,
    oneshots: oneshots::Queue,
    on_stop: on_stop::Watch,
    streams: streams::Streams,
    /// The generator thread, and what it is owed.
    generators: generators::Generators,
    /// The thread the clips' scripts run on; None until the set has one.
    scripts: Option<super::scripts::Scripts>,
    /// Where that thread is left for the worker, started off this one.
    scripts_slot: ScriptsSlot,
    report_gate: ReportGate,
    late_sends: late::LateSends,
    publisher: publish::Publisher,
    stages: output_stage::OutputStages,
    automation_published: Instant,
    /// Horizon of the latest empty plan, until a command invalidates it.
    quiet_until: Option<Instant>,
    /// Every event since the last command has been dispatched when pending empties.
    plan_consumed: bool,
    /// E: all unconsumed clip events due by this horizon are in pending.
    horizon: Instant,
}

/// The scripts' thread, started where a set's first script is read and not yet taken by the worker.
type ScriptsSlot = Arc<Mutex<Option<super::scripts::Scripts>>>;

/// The scheduler's ends of the generator thread: its block queue, the thread's control, and the
/// queue spent blocks go back by.
struct Hosting {
    blocks: Receiver<crate::generator::Block>,
    generators: generators::Generators,
    returns: mpsc::SyncSender<streams::Spent>,
    scripts: ScriptsSlot,
}

struct WorkerIo {
    rx: Receiver<Envelope>,
    resolver: Resolver,
    reaper: reaper::Reaper,
    tx: EventSink,
    snapshot: Arc<Mutex<PublishedState>>,
    activity: Arc<crate::activity::Activity>,
    throughput: Arc<output_stage::throughput::Published>,
    places: crate::sent::PlaceTap,
}

impl Worker {
    fn new(
        mut planner: Planner,
        controls: parameter_controls::Controls,
        sender: OscSender,
        clock: InternalClock,
        io: WorkerIo,
        hosting: Hosting,
        diagnostics: measurements::Diagnostics,
    ) -> Self {
        let Hosting {
            blocks,
            mut generators,
            returns,
            scripts,
        } = hosting;
        #[cfg(feature = "dev-hooks")]
        diagnostics.start();
        let mut stages =
            output_stage::OutputStages::for_playback(&planner.project, controls, Instant::now());
        planner.frames_from = stages.frames_from();
        stages.record_places(io.places.clone());
        diagnostics.configure(&mut stages);
        io.reaper
            .retire(stages.sync_automation(&planner, &clock, Instant::now()));
        let automation_published = Instant::now();
        let late_sends = late::LateSends::new(&planner.project);
        let mut streams = streams::Streams::new(blocks);
        streams.recycle_to(returns);
        streams.update(&planner.project, Instant::now());
        generators.sync(
            &mut streams,
            &planner.project,
            stages.values(),
            true,
            &io.reaper,
        );
        let mut worker = Self {
            planner,
            sender,
            clock,
            io,
            #[cfg(feature = "dev-hooks")]
            diagnostics,
            stages,
            late_sends,
            automation_published,
            pending: VecDeque::new(),
            backlogs: turns::Backlogs::default(),
            carries: carry::Carries::default(),
            held: commands::Hold::default(),
            aside: commands::aside::Aside::default(),
            effective_floor: commands::EffectiveFloor::default(),
            oneshots: oneshots::Queue::default(),
            on_stop: on_stop::Watch::default(),
            streams,
            generators,
            scripts: None,
            scripts_slot: scripts,
            report_gate: ReportGate::default(),
            publisher: publish::Publisher::default(),
            quiet_until: None,
            plan_consumed: true,
            horizon: Instant::now(),
        };
        worker.host_scripts();
        worker
    }
}

pub(super) fn spawn_configured(
    project: Project,
    lookahead: Duration,
    diagnostics: measurements::Diagnostics,
) -> io::Result<SchedulerHandle> {
    spawn_hosting(project, lookahead, diagnostics, crate::generator::build)
}

/// `spawn_configured`, with the generator thread building generators by `factory`: the tests'
/// way to host a generator that panics, stalls or overruns.
pub(super) fn spawn_hosting(
    project: Project,
    lookahead: Duration,
    diagnostics: measurements::Diagnostics,
    factory: generators::Factory,
) -> io::Result<SchedulerHandle> {
    spawn_running(project, lookahead, diagnostics, factory, Worker::run)
}

/// `spawn_hosting`, with the scheduler thread handing its worker to `run`: `Worker::run`, or a
/// test's own steps through one worker's pass on the thread that owns it.
fn spawn_running(
    project: Project,
    lookahead: Duration,
    diagnostics: measurements::Diagnostics,
    factory: generators::Factory,
    run: impl FnOnce(Worker) + Send + 'static,
) -> io::Result<SchedulerHandle> {
    let mut planner = Planner::new(project, lookahead.max(Duration::from_millis(12)))?;
    // Built here, off the scheduler thread; the handle keeps the same ones to build the next from.
    let controls = parameter_controls::controls(&planner.project);
    let worker_controls = controls.clone();
    planner.programs = controls.programs().clone();
    let scripts = ScriptsSlot::default();
    if !planner.programs.is_empty() {
        *scripts.lock().unwrap() = Some(super::scripts::Scripts::spawn()?);
    }
    let scripts_hosted = !planner.programs.is_empty();
    let worker_scripts = Arc::clone(&scripts);
    let mut sender = OscSender::new()?;
    let (tap, mut sent) = crate::sent::channel(crate::sent::QUEUE);
    let places = sent.places(crate::sent::QUEUE);
    sender.set_tap(tap);
    let (meter_tap, meter) = crate::meter::channel();
    sender.set_meter(meter_tap);
    let sent_switch = sent.switch();
    let (commands, rx) = CommandSender::channel();
    let resolver = Resolver::spawn(commands.clone())?;
    let reaper = reaper::Reaper::spawn()?;
    let unresolved = resolver.status();
    let activity = Arc::new(crate::activity::Activity::default());
    let worker_activity = Arc::clone(&activity);
    let throughput = Arc::new(output_stage::throughput::Published::default());
    let worker_throughput = Arc::clone(&throughput);
    resolver.request(&mut sender, planner.project.configured_destinations());
    let clock = InternalClock::new(planner.project.tempo, planner.project.time_signature);
    let (queue, events) = mpsc::sync_channel(EVENT_QUEUE);
    let tx = events::EventSink::new(queue);
    let snapshot = Arc::new(Mutex::new(PublishedState::at_rest(&planner.project)));
    let worker_snapshot = Arc::clone(&snapshot);
    let (blocks, block_queue) = streams::channel();
    let (returns, returned) = generators::returns();
    let views = Arc::new(crate::points::Views::default());
    let generators = generators::Generators::spawn(
        generators::Queues {
            blocks: blocks.clone(),
            returns: returned,
            views: Arc::clone(&views),
        },
        factory,
    )?;
    #[cfg(test)]
    let generator_thread = generators.alive();
    let worker = thread::Builder::new()
        .name("qtable-scheduler".into())
        .spawn(move || {
            let mut failure_events = tx.share();
            let failure_state = Arc::clone(&worker_snapshot);
            let outcome = catch_unwind(AssertUnwindSafe(move || {
                #[cfg(target_os = "macos")]
                realtime::configure();
                run(Worker::new(
                    planner,
                    worker_controls,
                    sender,
                    clock,
                    WorkerIo {
                        rx,
                        resolver,
                        reaper,
                        tx,
                        snapshot: worker_snapshot,
                        activity: worker_activity,
                        throughput: worker_throughput,
                        places,
                    },
                    Hosting {
                        blocks: block_queue,
                        generators,
                        returns,
                        scripts: worker_scripts,
                    },
                    diagnostics,
                ));
            }));
            if let Err(payload) = outcome {
                report_panic(payload.as_ref(), &mut failure_events, &failure_state);
            }
        })?;
    Ok(SchedulerHandle {
        commands,
        unresolved,
        activity,
        throughput,
        sent: Mutex::new(sent),
        sent_switch,
        views,
        meter,
        events,
        worker: Some(worker),
        snapshot,
        blocks,
        #[cfg(test)]
        generator_thread,
        controls,
        scripts,
        scripts_hosted,
    })
}
