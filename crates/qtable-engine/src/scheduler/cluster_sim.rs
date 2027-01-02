//! Cluster completion before frames, gate 1: the worker's main path at synthetic instants, with a
//! real `Planner`, real output stages (frames go whole, as built) and the worker's own `chain`.
//! Hits are recorded, not sent, unless a test asks for everything on the wire (`Sim::on_the_wire`).
//! Costs are fixed, from the 2026-10-20 harness measurements on
//! the maintainer's Mac (Bundle Off): a datagram ~18 µs, a plan ~50–120 µs.
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::net::UdpSocket;

use super::commands::{Hold, Io, apply};
use super::output_stage::{OutputStages, cluster::CLEARANCE};
use super::*;
use crate::model::*;
use crate::source::Source;

mod scripts;

pub(super) const US: fn(u64) -> Duration = Duration::from_micros;
pub(super) const MS: fn(u64) -> Duration = Duration::from_millis;
pub(super) const A: TrackId = TrackId(1001);
pub(super) const B: TrackId = TrackId(1002);
/// The cap at 60 Hz: 4 ms, under half a period.
pub(super) const CAP: Duration = Duration::from_millis(4);
/// 60 Hz.
pub(super) const PERIOD: Duration = Duration::from_nanos(16_666_667);
/// One sixteenth at 120 BPM.
pub(super) const SIXTEENTH: Duration = Duration::from_millis(125);

pub(super) const NS: fn(u64) -> Duration = Duration::from_nanos;

/// The grid lead that puts a tick at `tick` after the transport's start.
pub(super) fn lead_for(tick: Duration) -> Duration {
    let period = PERIOD.as_nanos() as u64;
    let tick = tick.as_nanos() as u64 % period;
    NS((period - tick) % period)
}

/// Whether `a` and `b` agree within the grid's rounding (ticks come from float seconds).
pub(super) fn near(a: Instant, b: Instant) -> bool {
    within(a, b, US(1))
}

pub(super) fn within(a: Instant, b: Instant, tolerance: Duration) -> bool {
    a.max(b) - a.min(b) < tolerance
}

pub(super) const DATAGRAM: Duration = Duration::from_micros(18);
/// What a pass of `streams::LOOKED_AT_A_PASS` messages, all dropped, takes at the slow speed of a Mac at
/// rest, as measured on 2026-12-29.
const LOOK: Duration = Duration::from_micros(180);
pub(super) const PLAN: Duration = Duration::from_micros(80);
/// A worker pass with nothing to do.
pub(super) const PASS: Duration = Duration::from_micros(2);
/// A pass while a frame or a command is held back and nothing else is due: the worker spins.
pub(super) const SPIN: Duration = Duration::from_micros(10);

/// The measurement harness's clip delays (ms): four tracks on A; arm j adds four on B.
pub(super) const CLIP_DELAYS_MS: [f64; 4] = [0.137, 0.251, 0.373, 0.419];
pub(super) const B_CLIP_DELAYS_MS: [f64; 4] = [0.2, 0.3, 0.4, 0.5];

thread_local! {
    /// The definitions of the Surfaces this module's track builders made on this thread, by id
    /// (each the id of its device). Built tracks stand alone until a project holds them, so
    /// `project` and `Sim::new` adopt the definitions their Surfaces use from here.
    static BUILT: RefCell<BTreeMap<u64, DefinitionData>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// A Surface numbered `id` on `track`, using `definition` (registered under the same id).
fn add_surface(track: &mut Track, id: u64, mut definition: DefinitionData) {
    definition.id = DefinitionId(id);
    BUILT.with(|built| built.borrow_mut().insert(id, definition));
    let device = Device::new(
        DeviceId(id),
        DeviceKind::Surface(SurfaceDevice::new(DefinitionId(id))),
    );
    let index = track.default_index(DeviceRole::Source);
    track.devices.insert(index, device);
}

/// Edit the definition a built Surface uses, before a project adopts it.
pub(super) fn edit_built(id: u64, edit: impl FnOnce(&mut DefinitionData)) {
    BUILT.with(|built| edit(built.borrow_mut().get_mut(&id).expect("a built Surface")));
}

/// Give `project` the definitions its built Surfaces use and it lacks, then seed their values.
pub(super) fn adopt_built(project: &mut Project) {
    let missing: Vec<DefinitionData> = BUILT.with(|built| {
        let built = built.borrow();
        project
            .tracks
            .iter()
            .chain(&project.outputs)
            .chain([&project.main])
            .flat_map(|track| &track.devices)
            .filter_map(Device::definition_id)
            .filter(|id| project.definitions.get(*id).is_none())
            .map(|id| id.0)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter_map(|id| built.get(&id).cloned())
            .collect()
    });
    if missing.is_empty() {
        return;
    }
    let mut all: Vec<DefinitionData> = project
        .definitions
        .iter()
        .map(|d| DefinitionData::clone(d))
        .chain(missing)
        .collect();
    all.sort_by_key(|d| d.id.0);
    project.definitions = Definitions::kept(all);
    project.seed_values();
}

/// A clip track on `output`, delayed `delay_ms`, with a looping clip `length` ticks long and a
/// hit at each of `positions`.
pub(super) fn clip_track(
    id: u64,
    output: TrackId,
    delay_ms: f64,
    length: u64,
    positions: &[u64],
) -> Track {
    let mut track = Track::new(TrackId(id), "clips", 1);
    track.route = Route::single(output);
    track.delay_ms = delay_ms;
    let key = EntryKey(format!("t{id}"));
    add_surface(
        &mut track,
        id,
        DefinitionData {
            events: vec![EventDef {
                key: key.clone(),
                name: String::new(),
                path: OscAddress::Relative(format!("/clip/t{id}")),
                fields: vec![],
                description: String::new(),
                source: None,
                trigger_encoding: Default::default(),
            }],
            ..DefinitionData::new(DefinitionId(id), "Target")
        },
    );
    let definition = EventRef {
        device: DeviceId(id),
        key,
    };
    let mut clip = Clip::new(ClipId(id), "hits", BeatTime(length), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = positions
        .iter()
        .map(|&position| Event {
            position: BeatTime(position),
            definition: definition.clone().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    track.slots[0].clip = Some(clip);
    track
}

/// Sixteenths over a bar.
pub(super) fn sixteenths() -> Vec<u64> {
    (0..16).map(|step| step * 240).collect()
}

/// A Surface track on A whose `length`-tick clip ramps 16 continuous parameters from 0 to 1, so
/// every frame carries 16 changes and the clip's wrap is an exact jump.
pub(super) fn ramp_track(length: u64) -> Track {
    ramp_track_on(A, 500, length)
}

/// `ramp_track` on `output`, its track, device and clip numbered `id`.
pub(super) fn ramp_track_on(output: TrackId, id: u64, length: u64) -> Track {
    let mut track = Track::new(TrackId(id), "envelopes", 1);
    track.route = Route::single(output);
    let mut surface = DefinitionData::new(DefinitionId(id), "Target");
    let mut clip = Clip::new(
        ClipId(id),
        "automation",
        BeatTime(length),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    for index in 0..16 {
        let key = format!("p{index}");
        surface.parameters.push(ParameterDef {
            key: EntryKey(key.clone()),
            name: String::new(),
            path: OscAddress::Relative(format!("/parameter/{key}")),
            fields: vec![FieldDef::new(
                FieldKey("value".into()),
                FieldType::Float,
                true,
            )],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: ArgumentRef {
                device: DeviceRef::Chain(DeviceId(id)),
                parameter: ParameterKey(key),
                field: FieldKey("value".into()),
            },
            points: vec![
                Breakpoint::new(BeatTime(0), 0.0),
                Breakpoint::new(BeatTime(length), 1.0),
            ],
        }));
    }
    add_surface(&mut track, id, surface);
    track.slots[0].clip = Some(clip);
    track
}

/// Tracks 11–26 on A, each sending its Probe Level Every Frame while the transport runs.
pub(super) fn every_frame_levels() -> impl Iterator<Item = Track> {
    (0..16).map(|i| {
        let mut track = Track::new(TrackId(i + 11), "parameter", 1).with_probe();
        track.set_probe_on(true);
        track.route = Route::single(A);
        let output = &mut track.probe_mut().level_output;
        output.address = format!("/parameter/v{i}");
        output.send_mode = SendMode::EveryFrame;
        track
    })
}

/// A project of `outputs` at 60 Hz, Bundle Off, holding `tracks`, with one scene.
pub(super) fn project(bpm: f64, outputs: &[TrackId], tracks: Vec<Track>) -> Project {
    let mut project = Project {
        tempo: Tempo::new(bpm).unwrap(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        outputs: outputs
            .iter()
            .map(|&id| {
                let mut output = Track::new_output(id, "rx", "127.0.0.1", 9);
                output.output.as_mut().unwrap().stage.frame_rate = 60.0;
                output
            })
            .collect(),
        tracks,
        ..Project::default()
    };
    adopt_built(&mut project);
    project
}

/// The harness's arms (envelope jumps and override, harness, 2026-10-20) at `bpm`.
#[derive(Clone, Copy, Debug)]
pub(super) enum Arm {
    /// Four clip tracks and 16 Every Frame levels on A.
    C,
    /// Four clip tracks and a 16-parameter ramp on A.
    G,
    /// G on A, and four more clip tracks on B.
    J,
}

impl Arm {
    pub(super) fn project(self, bpm: f64) -> Project {
        let mut tracks: Vec<_> = CLIP_DELAYS_MS
            .iter()
            .enumerate()
            .map(|(i, &delay)| clip_track(i as u64 + 1, A, delay, 3840, &sixteenths()))
            .collect();
        if let Arm::J = self {
            tracks.extend(
                B_CLIP_DELAYS_MS
                    .iter()
                    .enumerate()
                    .map(|(i, &delay)| clip_track(i as u64 + 5, B, delay, 3840, &sixteenths())),
            );
        }
        match self {
            Arm::C => tracks.extend(every_frame_levels()),
            Arm::G | Arm::J => tracks.push(ramp_track(3840)),
        }
        let outputs: &[TrackId] = match self {
            Arm::J => &[A, B],
            _ => &[A],
        };
        project(bpm, outputs, tracks)
    }
}

/// A clip event the simulated worker sent.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sent {
    pub(super) output: TrackId,
    pub(super) due: Instant,
    pub(super) at: Instant,
    pub(super) manual: bool,
}

/// One line a clip hit sent: its output, its send's due time and the message.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Heard {
    pub(super) output: TrackId,
    pub(super) due: Instant,
    pub(super) message: rosc::OscMessage,
}

/// One datagram on the wire: when the simulated worker sent it (after the transport's start, or
/// before it), its output and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Datagram {
    pub(super) at: i128,
    pub(super) output: TrackId,
    pub(super) bytes: Vec<u8>,
}

/// A frame the stages built, from its `FrameSent` report.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub(super) output: TrackId,
    pub(super) tick: Instant,
    pub(super) start: Instant,
    /// When its last packet went.
    pub(super) end: Instant,
    /// An exact jump or transport start values (a start send), not a grid frame.
    pub(super) start_send: bool,
    pub(super) profile: FrameProfile,
}

/// A posted command: posting, arrival (taken by the worker) and application.
#[derive(Clone, Copy, Debug)]
pub(super) struct Applied {
    pub(super) fire: bool,
    pub(super) posted: Instant,
    pub(super) arrived: Instant,
    pub(super) applied: Instant,
    pub(super) effective: Instant,
    pub(super) admission: Option<commands::admission::AdmissionOutcome>,
}

pub(super) struct Sim {
    pub(super) planner: Planner,
    pub(super) clock: InternalClock,
    pub(super) stages: OutputStages,
    pub(super) sender: OscSender,
    /// One receiver per output, so each output's frames pair with their own datagrams.
    receivers: Vec<(TrackId, UdpSocket)>,
    /// Messages received and not yet paired with a frame, per output.
    received: HashMap<TrackId, VecDeque<(String, f32)>>,
    pub(super) activity: crate::activity::Activity,
    pub(super) tx: EventSink,
    events: Receiver<SchedulerEvent>,
    resolver: Resolver,
    reaper: reaper::Reaper,
    pub(super) oneshots: oneshots::Queue,
    /// Commands posted and not yet taken, with their postings, in posting order; the worker takes
    /// one only once `hold` is empty and its posting has come, and stamps its arrival then, as
    /// `worker.rs` does.
    inbox: VecDeque<Envelope>,
    hold: Hold,
    /// The Send Alls that let everything else pass, as the worker keeps them.
    aside: commands::aside::Aside,
    effective_floor: commands::EffectiveFloor,
    /// The posting of the command in `hold`.
    held_posted: Option<Instant>,
    /// When each command was applied.
    pub(super) applied: Vec<Instant>,
    /// Every command applied after being posted (`send`), in order.
    pub(super) log: Vec<Applied>,
    /// Frames leave a packet per pass through the worker's turn path (`worker.rs`), with due
    /// clip events on other outputs between packets; otherwise each goes whole as built.
    pub(super) resumable: bool,
    /// What one frame packet costs on the turn path (a Bundle On frame is one datagram, which can
    /// take far longer than a hit's).
    pub(super) frame_packet: Duration,
    /// The stages run with live timing, as in the worker: after a frame a stage is dirty until
    /// replanned, which the worker does only when no clip event is due within 1 ms.
    pub(super) live_timing: bool,
    pub(super) pending: VecDeque<DueEvent>,
    /// Hits completed frames released (`turns::Backlogs`), as the worker keeps them.
    pub(super) backlogs: turns::Backlogs,
    /// Take turns through backlogs, as the worker does; off reproduces the order before
    /// the backlog turns work, for comparison.
    pub(super) backlog_turns: bool,
    /// E, the horizon of the plan behind `pending`.
    pub(super) horizon: Instant,
    pub(super) now: Instant,
    /// The transport's start.
    pub(super) start: Instant,
    /// Check at every pass that every unconsumed clip event due by E is in `pending`.
    pub(super) check_visibility: bool,
    pub(super) sent: Vec<Sent>,
    pub(super) frames: Vec<Frame>,
    /// Decode every frame's datagrams into `values` (off: they're drained unread).
    pub(super) record_values: bool,
    /// With `record_values`, each frame's messages as (address, first number), parallel
    /// to `frames`.
    pub(super) values: Vec<Vec<(String, f32)>>,
    /// Passes that held back a due grid frame: (its tick, the pass).
    pub(super) withheld: Vec<(Instant, Instant)>,
    /// Every plan: when, and whether a visibility replan.
    pub(super) plans: Vec<(Instant, bool)>,
    /// Generator streams, fed by hand through `blocks`; the worker's last-in-line step.
    pub(super) streams: streams::Streams,
    pub(super) blocks: mpsc::SyncSender<crate::generator::Block>,
    /// The horizon of the latest empty plan, until a command clears it, as the worker keeps it.
    quiet_until: Option<Instant>,
    /// What the beats that wrote read, for their sends, as the worker holds it.
    pub(super) carries: carry::Carries,
    /// Work out what each clip hit sends, through the worker's own `Planner::sent_line`, into
    /// `heard`.
    pub(super) record_sends: bool,
    pub(super) heard: Vec<Heard>,
    /// What each output's receiver gets, in order: each line a hit sends (with `record_sends`)
    /// and each message of a frame (with `record_values`), by address and first argument.
    pub(super) wire: Vec<(TrackId, String, f32)>,
    /// How far the clock moves inside a pass, between its look at the controls' messages and its
    /// look at the hits, as the worker's does. A pass that waits for a deadline then starts half
    /// of this before it, as one of the worker's spinning passes may, so the deadline falls
    /// between the two looks. Zero: one reading serves the whole pass.
    pub(super) drift: Duration,
    /// What a Send All holds the thread for; any other command takes a pass.
    pub(super) send_all_takes: Duration,
    /// Every beat that ran, by voice.
    pub(super) ran: Vec<(u64, BeatTime)>,
    /// Hits that read, on a beat that ran, and found nothing carried.
    pub(super) uncarried: Vec<(u64, BeatTime)>,
    /// Every stream packet sent: when it began, its output and how many messages it carried.
    pub(super) stream_sent: Vec<(Instant, TrackId, usize)>,
    /// With `on_the_wire`, every datagram the sender took, in order.
    pub(super) datagrams: Vec<Datagram>,
    /// What plays the clips' scripts, from the first there is.
    scripts: Option<super::scripts::Scripts>,
}

impl Sim {
    /// `project` with every output's frame grid placed so that a tick falls `lead` before the
    /// transport's start (and so before every even sixteenth at 120 BPM). Stopped, at 50 ms before
    /// the start.
    pub(super) fn new(mut project: Project, lookahead: Duration, lead: Duration) -> Self {
        adopt_built(&mut project);
        let mut receivers = Vec::new();
        let main = project
            .main
            .destination()
            .is_some()
            .then_some(&mut project.main);
        for output in project.outputs.iter_mut().chain(main) {
            let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
            receiver.set_nonblocking(true).unwrap();
            output.destination_mut().unwrap().port = receiver.local_addr().unwrap().port();
            receivers.push((output.id, receiver));
        }
        let start = Instant::now() + Duration::from_secs(1);
        let mut planner = Planner::new(project, lookahead).unwrap();
        let clock = InternalClock::new(planner.project.tempo, planner.project.time_signature);
        let controls = parameter_controls::controls(&planner.project);
        planner.programs = controls.programs().clone();
        planner.frames_from = start - lead;
        let mut stages = OutputStages::new(&planner.project, controls, start - lead);
        stages.diagnostics = true;
        let (queue, events) = mpsc::sync_channel(1 << 16);
        let (commands, _) = CommandSender::channel();
        let resolver = Resolver::spawn(commands).unwrap();
        let mut sender = OscSender::new().unwrap();
        resolver.request(&mut sender, planner.project.configured_destinations());
        let now = start - MS(50);
        stages.sync_automation(&planner, &clock, now);
        let reaper = reaper::Reaper::spawn().unwrap();
        let (blocks, block_queue) = streams::channel();
        let mut streams = streams::Streams::new(block_queue);
        streams.update(&planner.project, now);
        Self {
            planner,
            clock,
            stages,
            sender,
            receivers,
            received: HashMap::new(),
            activity: Default::default(),
            tx: EventSink::new(queue),
            events,
            resolver,
            reaper,
            oneshots: Default::default(),
            inbox: VecDeque::new(),
            hold: Hold::default(),
            aside: commands::aside::Aside::default(),
            effective_floor: commands::EffectiveFloor::default(),
            held_posted: None,
            applied: Vec::new(),
            log: Vec::new(),
            resumable: false,
            frame_packet: DATAGRAM,
            live_timing: false,
            pending: VecDeque::new(),
            backlogs: Default::default(),
            backlog_turns: true,
            horizon: now,
            now,
            start,
            check_visibility: false,
            sent: Vec::new(),
            frames: Vec::new(),
            record_values: false,
            values: Vec::new(),
            withheld: Vec::new(),
            plans: Vec::new(),
            streams,
            blocks,
            quiet_until: None,
            stream_sent: Vec::new(),
            carries: Default::default(),
            record_sends: false,
            heard: Vec::new(),
            wire: Vec::new(),
            drift: Duration::ZERO,
            send_all_takes: PASS,
            ran: Vec::new(),
            uncarried: Vec::new(),
            datagrams: Vec::new(),
            scripts: None,
        }
    }

    /// Send the clip hits and manual hits too, through the output stages as the worker does, and
    /// keep every datagram with its instant in `datagrams`.
    pub(super) fn on_the_wire(mut self) -> Self {
        self.sender.wire = Some(Vec::new());
        self
    }

    /// Stamp what the sender took since the last call with the instant that now stands.
    fn stamp_wire(&mut self) {
        let (now, start) = (self.now, self.start);
        let at = match now.checked_duration_since(start) {
            Some(after) => after.as_nanos() as i128,
            None => -(start.duration_since(now).as_nanos() as i128),
        };
        let sent = self.sender.wire.iter_mut().flat_map(std::mem::take);
        self.datagrams
            .extend(sent.map(|(output, bytes)| Datagram { at, output, bytes }));
    }

    /// Send one hit's `packet`, due at `due`, as the worker's `send_hit` does.
    fn send_hit(&mut self, output: TrackId, packet: &OscPacket, due: Instant, source: Source) {
        let Some(output) = self.planner.project.destination(output) else {
            return;
        };
        if !output.accepts_sends() {
            return;
        }
        let sent = self.stages.event(
            &mut self.sender,
            &mut self.tx,
            output,
            packet,
            due,
            self.now,
            &|| Some(source),
        );
        sent.unwrap();
        self.stamp_wire();
    }

    /// With `on_the_wire`, send each line of a due clip hit whose device is on.
    fn send_event(&mut self, event: &DueEvent) {
        let PlannedAction::Send { output, switch, .. } = event.action else {
            return;
        };
        if self.sender.wire.is_none() {
            return;
        }
        let on = switch.is_none_or(|(track, device)| {
            let delay_ms = self.planner.project.send_delay_ms(track, output);
            let values = self.stages.values();
            values.device_on(track, device, event.at, delay_ms)
        });
        let voice = self.planner.voices.iter().find(|v| v.id == event.voice);
        let (true, Some(voice)) = (on, voice) else {
            return;
        };
        let device = switch.map(|(_, device)| device);
        let source = Source::hit(voice.track, voice.clip, voice.slot, device);
        for message in self.lines(event) {
            self.send_hit(output, &OscPacket::Message(message), event.at, source);
        }
    }

    /// Bundled hits leave once no hit is due at their instant any more, as the worker flushes them.
    fn flush(&mut self, keep: Option<Instant>) {
        self.stages
            .flush_events(&self.planner.project, &mut self.sender, &mut self.tx, keep);
        self.stamp_wire();
    }

    /// Run until `start`, launch scene 1 there (the transport starts with it), and run on.
    pub(super) fn launched(mut self) -> Self {
        let start = self.start;
        self.run_until(start);
        self.now = start;
        self.command(SchedulerCommand::LaunchScene(SceneId(1)));
        self
    }

    /// A command posted now. The worker takes it once nothing is held, stamping its arrival, and
    /// holds it while a clip event is due within `COMMAND_WAIT` of its arrival or an earlier
    /// ordinary frame is owed. Values use max(posting, command floor); manual commands
    /// use first-dequeue admission, and other commands use dequeue time.
    pub(super) fn send(&mut self, command: SchedulerCommand) {
        self.post_at(command, self.now);
    }

    /// A command posted at `at`, now or later (after any posted before it), as a client posts it
    /// whatever the worker is doing then: the pass running at `at` takes it once its posting has
    /// come, and its arrival ends a wait, as one on the channel ends the worker's `recv_timeout`.
    /// (Posting between `run_until` calls instead let a whole frame or a plan carry the posting
    /// past its instant, so a wait measured from it came out short.)
    pub(super) fn post_at(&mut self, command: SchedulerCommand, at: Instant) {
        debug_assert!(self.inbox.back().is_none_or(|last| last.enqueued_at <= at));
        self.inbox.push_back(command.enqueued(at));
    }

    /// Synthetic engine submission with an earlier client receipt, through the
    /// same envelope/dequeue/hold/application path as ordinary posted commands.
    pub(super) fn send_received(&mut self, command: SchedulerCommand, received_at: Instant) {
        self.send(command);
        self.inbox.back_mut().unwrap().submission = Some(crate::ingress::Submission {
            context: crate::ingress::CommandContext {
                receipt: crate::ingress::Receipt {
                    received_at,
                    sequence: None,
                },
                generation: self.start,
                gesture: None,
            },
            submitted_at: self.now,
            identity: 1,
            valid_generation: true,
        });
    }

    /// The worker's command path, applied at once: `pending` clears, and the next pass plans.
    pub(super) fn command(&mut self, command: SchedulerCommand) {
        let mut envelope = command.enqueued(self.now);
        self.effective_floor
            .admit(&mut envelope, self.now, &self.planner, &self.clock);
        self.apply(envelope, self.now);
    }

    fn apply(&mut self, envelope: Envelope, arrived: Instant) {
        let effective = self.effective_floor.advance(&envelope, arrived);
        let admission = envelope.admitted.map(|decision| decision.outcome);
        let command = envelope.command;
        let values_only = commands::policy(&command) == commands::Policy::Values;
        let takes = match command {
            SchedulerCommand::SendAll(_) => self.send_all_takes,
            _ => PASS,
        };
        if !values_only {
            self.pending.clear();
            self.backlogs.clear();
            self.quiet_until = None;
        }
        assert!(
            !self.stages.holds_events(),
            "a command applied under a held bundle"
        );
        self.applied.push(self.now);
        if let Some(posted) = self.held_posted.take() {
            self.log.push(Applied {
                fire: matches!(command, SchedulerCommand::FireEvent(..)),
                posted,
                arrived,
                applied: self.now,
                effective,
                admission,
            });
        }
        let io = Io {
            sender: &mut self.sender,
            tx: &mut self.tx,
            resolver: &self.resolver,
            reaper: &self.reaper,
            oneshots: &mut self.oneshots,
            streams: &mut self.streams,
            activity: &self.activity,
        };
        assert!(apply(
            command,
            effective,
            &mut self.planner,
            &mut self.clock,
            &mut self.stages,
            io,
        ));
        if !values_only {
            self.carries.release(&self.planner);
        }
        self.carries.forget_rehearsals();
        if let Some(scripts) = &mut self.scripts {
            scripts.forget_rehearsals();
        }
        self.now += takes;
    }

    pub(super) fn run_until(&mut self, until: Instant) {
        while self.now < until {
            self.pass();
        }
    }

    pub(super) fn plan(&mut self, visibility: bool) {
        let (planned, until) = self.planner.plan_until(&self.clock, self.now);
        self.pending = planned.into();
        self.horizon = until;
        self.quiet_until = self
            .pending
            .is_empty()
            .then(|| self.now + self.planner.lookahead);
        self.plans.push((self.now, visibility));
        self.now += PLAN;
    }

    /// One pass of the worker's main path, as of `worker.rs` after this change.
    pub(super) fn pass(&mut self) {
        self.stages.resumable = self.resumable;
        self.stages.live_timing = self.live_timing;
        for output in self.stages.take_completed() {
            if self.backlog_turns {
                self.backlogs.completed(output, self.now, &self.pending);
            }
        }
        self.backlogs.close_drained(&self.pending);
        self.streams.receive(self.now);
        let visibility = self.stages.take_replan();
        // The worker's rule, with stream packets in flight only: the rig has always planned
        // whenever `pending` is empty while a frame is part-way out, and keeps doing so.
        if worker::plans(
            visibility,
            self.pending.is_empty(),
            self.streams.ready(self.now),
            self.quiet_until,
            self.now,
        ) {
            self.plan(visibility);
        }
        self.ask_scripts();
        if self.check_visibility {
            self.assert_visible();
        }
        if self.resumable && self.stages.sending() {
            self.turn();
            return;
        }
        let next_send = worker::next_send(&self.pending)
            .into_iter()
            .chain(self.oneshots.deadline())
            .min();
        if self.live_timing && next_send.is_none_or(|due| due > self.now + MS(1)) {
            self.stages.replan_dirty();
        }
        self.flush(next_send);
        let now = self.now;
        let next_frame = self.stages.deadline(&self.planner.project, &self.sender);
        if !self.hold.holds()
            && self.aside.overdue(now)
            && let Some(send_all) = self.aside.next(now, next_send, next_frame)
        {
            self.held_posted = Some(send_all.enqueued_at);
            self.apply(send_all, now);
            return;
        }
        let mut idle = false;
        let (inbox, posted) = (&mut self.inbox, &mut self.held_posted);
        let receive = || {
            let received = inbox.pop_front_if(|e| e.enqueued_at <= now);
            idle = received.is_none();
            Ok(received.and_then(|envelope| {
                let mut envelope = self.aside.sort(envelope)?;
                *posted = Some(envelope.enqueued_at);
                self.effective_floor
                    .admit(&mut envelope, now, &self.planner, &self.clock);
                Some((envelope, now))
            }))
        };
        let (stages, project, sender) = (&mut self.stages, &self.planner.project, &self.sender);
        let earlier_frame = |arrived| stages.earlier_frame(project, sender, arrived);
        if let Ok(Some((command, arrived))) = self.hold.next(next_send, earlier_frame, receive) {
            self.apply(command, arrived);
            return;
        }
        if idle && let Some(send_all) = self.aside.next(now, next_send, next_frame) {
            self.held_posted = Some(send_all.enqueued_at);
            self.apply(send_all, now);
            return;
        }
        let mut jump_applied = false;
        if let Some(event) = self.pending.front().filter(|e| e.at <= self.now)
            && let PlannedAction::Automate { output, fields } = &event.action
        {
            self.stages.jump(*output, fields, event.at);
            jump_applied = true;
        }
        self.dispatch();
        if self.resumable && self.stages.sending() {
            if jump_applied && let Some(event) = self.pending.pop_front() {
                self.planner.consume_with_error(&event);
            }
            return;
        }
        self.now += self.drift;
        let clip_at = self.pending.front().map(|e| e.at);
        let shot = self.oneshots.due(self.now, clip_at);
        if let Some((output, at)) = shot.map(|shot| (shot.output, shot.at))
            && self.start_ahead(output, at)
        {
            return;
        }
        if let Some(shot) = self.oneshots.pop_due(self.now, clip_at) {
            if self.record_sends {
                self.note(shot.output, shot.packet.clone());
            }
            if self.sender.wire.is_some() {
                let source = Source::control(shot.track, &shot.event);
                self.send_hit(shot.output, &shot.packet, shot.at, source);
            }
            self.sent.push(Sent {
                output: shot.output,
                due: shot.at,
                at: self.now,
                manual: true,
            });
            self.now += DATAGRAM;
            return;
        }
        if self.pending.front().is_some_and(|e| e.at <= self.now) {
            let index = self.backlogs.index(&self.pending, self.now).unwrap_or(0);
            if self.follows_start(index) {
                return;
            }
            let event = self.pending.remove(index).unwrap();
            match &event.action {
                PlannedAction::Send { packet, output, .. } => {
                    self.backlogs.served(*output);
                    self.send_event(&event);
                    if packet.is_some() {
                        self.sent.push(Sent {
                            output: output_of(&event.action),
                            due: event.at,
                            at: self.now,
                            manual: false,
                        });
                        self.now += DATAGRAM;
                    }
                    if self.record_sends {
                        self.hear(&event);
                    }
                }
                PlannedAction::Automate { output, fields } => {
                    self.sent.push(Sent {
                        output: output_of(&event.action),
                        due: event.at,
                        at: self.now,
                        manual: false,
                    });
                    if !jump_applied {
                        self.stages.jump(*output, fields, event.at);
                        self.dispatch();
                    }
                }
                _ => {
                    self.run(&event);
                }
            }
            let lifecycle = !matches!(
                event.action,
                PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. }
                    | PlannedAction::Script { .. }
            );
            self.planner.consume_with_error(&event);
            if lifecycle {
                self.carries.release(&self.planner);
            }
            if lifecycle
                && self
                    .stages
                    .automation_changes(&self.planner, &self.clock, event.at)
            {
                self.stages
                    .sync_automation(&self.planner, &self.clock, event.at);
            }
            return;
        }
        // Last in line: one stream packet, while nothing else is due within the clearance.
        let deadline = self.stages.deadline(&self.planner.project, &self.sender);
        if self.streams.ready(self.now)
            && worker::stream_clear(
                self.stages.sending(),
                self.pending
                    .front()
                    .map(|e| e.at)
                    .into_iter()
                    .chain(self.oneshots.deadline())
                    .min(),
                deadline,
                self.now,
            )
        {
            let sender = &self.sender;
            let resolved = |output: &Track| sender.is_resolved(output);
            let packet = self.streams.next_packet(
                self.now,
                &self.planner.project,
                &mut self.stages,
                &resolved,
            );
            if let Some(packet) = packet {
                let output = self.planner.project.destination(packet.output).unwrap();
                self.stages
                    .stream(
                        &mut self.sender,
                        output,
                        &packet.packet,
                        packet.kind,
                        &packet.sources,
                    )
                    .unwrap();
                self.stamp_wire();
                self.stream_sent
                    .push((self.now, packet.output, packet.sources.len()));
                self.now += DATAGRAM;
                return;
            }
            // A pass that stopped short of a packet is over, and the next goes on.
            if self.streams.unfinished {
                self.now += LOOK;
                return;
            }
        }
        // Wait for the next deadline, at most 1 ms; spin while a due frame or a command is held
        // back. The worker never blocks while it holds a command: `Hold::next` calls no `receive`
        // then, so there is no `recv_timeout`, and the next pass looks at the command again.
        // (Waiting up to 1 ms here put a command held behind a frame that went whole up to 1 ms
        // late.) Otherwise the next command's posting ends a wait, as its arrival ends the
        // worker's `recv_timeout`; one posted during this pass is taken at the next.
        let held = deadline.is_some_and(|due| due <= self.now);
        let holding = self.held_posted.is_some();
        let next = [
            self.pending.front().map(|e| e.at),
            self.oneshots.deadline(),
            deadline.filter(|_| !held),
            self.streams.deadline(),
            self.inbox
                .front()
                .filter(|_| !holding)
                .map(|e| e.enqueued_at),
        ]
        .into_iter()
        .flatten()
        .min();
        let most = if held || holding { SPIN } else { MS(1) };
        let early = self.now + self.drift / 2;
        let step = next.map_or(most, |at| at.saturating_duration_since(early).min(most));
        self.now += step.max(PASS);
    }

    /// The worker's gate before a hit (`Worker::follows_start`).
    fn follows_start(&mut self, index: usize) -> bool {
        let event = &self.pending[index];
        match event.action {
            PlannedAction::Send { output, .. } => self.start_ahead(output, event.at),
            _ => false,
        }
    }

    fn start_ahead(&mut self, output: TrackId, hit: Instant) -> bool {
        let owed = self.stages.start_ahead(
            &self.planner.project,
            &mut self.sender,
            &self.activity,
            &mut self.tx,
            (output, hit),
            self.now,
        );
        if owed {
            self.collect();
        }
        owed
    }

    /// The worker's turn path while a frame is part-way out: a due clip event on an output not
    /// sending goes between its packets; otherwise the next packet goes.
    fn turn(&mut self) {
        let index = loop {
            let stages = &self.stages;
            let index =
                turns::turn_index(&self.pending, self.now, |output| stages.sending_to(output));
            if !index.is_some_and(|index| self.follows_start(index)) {
                break index;
            }
        };
        match index.and_then(|index| self.pending.remove(index)) {
            Some(event) => {
                match &event.action {
                    PlannedAction::Send { packet, output, .. } => {
                        self.backlogs.served(*output);
                        self.send_event(&event);
                        if packet.is_some() {
                            self.sent.push(Sent {
                                output: output_of(&event.action),
                                due: event.at,
                                at: self.now,
                                manual: false,
                            });
                            self.now += DATAGRAM;
                        }
                        if self.record_sends {
                            self.hear(&event);
                        }
                    }
                    PlannedAction::Automate { output, fields } => {
                        self.sent.push(Sent {
                            output: output_of(&event.action),
                            due: event.at,
                            at: self.now,
                            manual: false,
                        });
                        self.stages.jump(*output, fields, event.at);
                        self.dispatch();
                    }
                    _ => {
                        self.run(&event);
                    }
                }
                self.planner.consume_with_error(&event);
            }
            None => {
                self.stages.send_next(
                    &self.planner.project,
                    &mut self.sender,
                    &self.activity,
                    &mut self.tx,
                );
                self.stamp_wire();
                self.now += self.frame_packet;
                self.collect();
            }
        }
        self.flush(worker::next_send(&self.pending));
        self.now += PASS;
    }

    /// Carry out a run as the worker does; false for any other event.
    fn run(&mut self, event: &DueEvent) -> bool {
        if let PlannedAction::Script { output, ramp } = event.action {
            self.play_script(event, (output, ramp));
            return true;
        }
        let PlannedAction::Run { hits } = &event.action else {
            return false;
        };
        if !hits.is_empty() {
            self.ran.push((event.voice, BeatTime(event.cursor)));
            carry::run(
                &self.planner,
                &mut self.stages,
                &mut self.carries,
                event,
                hits,
            );
            for (voice, beat) in self.carries.beats() {
                assert!(
                    self.planner.awaits_sends(voice, beat),
                    "a beat held past its sends"
                );
            }
        }
        true
    }

    /// Record what each line of a due hit sends.
    fn hear(&mut self, event: &DueEvent) {
        let PlannedAction::Send { output, .. } = event.action else {
            return;
        };
        for message in self.lines(event) {
            self.note(output, rosc::OscPacket::Message(message.clone()));
            self.heard.push(Heard {
                output,
                due: event.at,
                message,
            });
        }
    }

    /// What each line of a due hit sends, through the worker's own `Planner::sent_line`.
    fn lines(&mut self, event: &DueEvent) -> Vec<rosc::OscMessage> {
        let mut sends = Vec::new();
        let PlannedAction::Send {
            output,
            packet: Some(packet),
            follows,
            refers,
            rehearsed,
            ..
        } = &event.action
        else {
            return sends;
        };
        if *rehearsed {
            let (values, carries) = (self.stages.values(), &mut self.carries);
            carry::rehearse(&self.planner, &self.clock, values, carries, event);
        }
        let (one, none) = (std::slice::from_ref(packet), [refers.clone()]);
        let (lines, refers) = match (packet, refers) {
            (rosc::OscPacket::Bundle(bundle), Some(Refers::Block(refers))) => {
                (&bundle.content[..], &refers[..])
            }
            _ => (one, &none[..]),
        };
        let reads = follows.is_some() || refers.iter().any(Option::is_some);
        if reads
            && let Some(beat) = self.planner.planned_hit(event).map(|hit| hit.place.beat)
            && self.ran.contains(&(event.voice, beat))
            && self.carries.of(&self.planner, event).is_none()
        {
            self.uncarried.push((event.voice, beat));
        }
        for (planned, refers) in lines.iter().zip(refers) {
            if matches!(refers, Some(Refers::Dangling(_))) {
                continue;
            }
            let from = (&**self.stages.values(), &self.carries);
            let line = (follows.as_ref(), refers.as_ref());
            let Ok(sent) = self.planner.sent_line(from, event, *output, planned, line) else {
                continue;
            };
            let rosc::OscPacket::Message(message) = sent.unwrap_or_else(|| planned.clone()) else {
                unreachable!("a line sends one message");
            };
            sends.push(message);
        }
        sends
    }

    /// Put a hit's `packet` on `output`'s wire.
    fn note(&mut self, output: TrackId, packet: rosc::OscPacket) {
        let mut messages = VecDeque::new();
        messages_of(packet, &mut messages);
        let sent = messages.into_iter();
        self.wire
            .extend(sent.map(|(to, value)| (output, to, value)));
    }

    /// The stages' dispatch with the worker's chain, then each frame's cost.
    pub(super) fn dispatch(&mut self) {
        let now = self.now;
        let chain = worker::chain(&self.pending, &self.oneshots, self.horizon, now, &self.hold);
        self.stages.dispatch(
            &self.planner.project,
            &mut self.sender,
            &self.activity,
            &mut self.tx,
            &chain,
        );
        if let Some(due) = self
            .stages
            .deadline(&self.planner.project, &self.sender)
            .filter(|&due| due <= now)
        {
            self.withheld.push((due, now));
        }
        self.collect();
    }

    /// Frames finished since the last call, with their datagrams. A whole frame's packets cost
    /// their datagrams here; a resumable one's cost one each as they went.
    fn collect(&mut self) {
        self.stamp_wire();
        let mut buffer = [0; 65536];
        for (output, receiver) in &self.receivers {
            while let Ok(n) = receiver.recv(&mut buffer) {
                if self.record_values {
                    let (_, packet) = rosc::decoder::decode_udp(&buffer[..n]).unwrap();
                    messages_of(packet, self.received.entry(*output).or_default());
                }
            }
        }
        let events: Vec<_> = self.events.try_iter().collect();
        for event in events {
            if let SchedulerEvent::FrameSent {
                output,
                due,
                entry_lateness,
                messages,
                profile,
                ..
            } = event
            {
                if self.record_values {
                    let receiver = &self
                        .receivers
                        .iter()
                        .find(|(id, _)| *id == output)
                        .unwrap()
                        .1;
                    let received = self.received.entry(output).or_default();
                    // Loopback delivery can trail the send under load: wait up to 1 s.
                    let waited = std::time::Instant::now();
                    while received.len() < messages && waited.elapsed() < MS(1000) {
                        if let Ok(n) = receiver.recv(&mut buffer) {
                            let (_, packet) = rosc::decoder::decode_udp(&buffer[..n]).unwrap();
                            messages_of(packet, received);
                        }
                    }
                    assert!(
                        received.len() >= messages,
                        "{} of a frame's {messages} messages arrived (due {:?})",
                        received.len(),
                        due.saturating_duration_since(self.start)
                    );
                    let values: Vec<_> = received.drain(..messages).collect();
                    let sent = values.iter().cloned();
                    self.wire
                        .extend(sent.map(|(to, value)| (output, to, value)));
                    self.values.push(values);
                }
                if !self.resumable {
                    self.now += DATAGRAM * messages as u32;
                }
                self.frames.push(Frame {
                    output,
                    tick: due,
                    start: due + entry_lateness,
                    end: self.now,
                    start_send: profile.jump.is_some() || due == self.start,
                    profile,
                });
            }
        }
    }

    /// The values the grid frame on `output` at `tick` (after the start) sent, by address.
    pub(super) fn sent_values(&self, output: TrackId, tick: Duration) -> Option<&[(String, f32)]> {
        self.frames
            .iter()
            .zip(&self.values)
            .find(|(f, _)| {
                f.output == output && !f.start_send && (f.tick - self.start).abs_diff(tick) < US(1)
            })
            .map(|(_, values)| values.as_slice())
    }

    /// Every unconsumed clip event due by E is in `pending`, as a fresh plan finds them.
    fn assert_visible(&self) {
        let clip = |e: &&DueEvent| {
            e.at <= self.horizon
                && matches!(
                    e.action,
                    PlannedAction::Send { .. } | PlannedAction::Automate { .. }
                )
        };
        let key = |e: &DueEvent| (e.at, e.voice, e.cursor);
        let (fresh, _) = self.planner.plan_until(&self.clock, self.now);
        let known: Vec<_> = self.pending.iter().filter(clip).map(key).collect();
        let truth: Vec<_> = fresh.iter().filter(clip).map(key).collect();
        assert_eq!(known, truth, "pending at {:?}", self.now - self.start);
    }

    /// Clip events sent, grouped into clusters: in due order, each next one due within
    /// `CLEARANCE` of the one before.
    pub(super) fn clusters(&self) -> Vec<Vec<Sent>> {
        let mut sent = self.sent.clone();
        sent.sort_by_key(|s| s.due);
        let mut clusters: Vec<Vec<Sent>> = Vec::new();
        for s in sent {
            match clusters.last_mut() {
                Some(cluster) if s.due <= cluster.last().unwrap().due + CLEARANCE => {
                    cluster.push(s)
                }
                _ => clusters.push(vec![s]),
            }
        }
        clusters
    }

    /// Grid frames that started between two clip events of one cluster, both sent at or after the
    /// frame's tick (the parts of a cluster sent before the tick don't count), as offsets from
    /// the transport's start.
    pub(super) fn splits(&self) -> Vec<String> {
        let clusters = self.clusters();
        let mut splits = Vec::new();
        for frame in self.frames.iter().filter(|f| !f.start_send) {
            for cluster in &clusters {
                let remaining = cluster.iter().filter(|s| s.at >= frame.tick);
                let before = remaining.clone().any(|s| s.at < frame.start);
                let after = remaining.clone().any(|s| s.at >= frame.start);
                if before && after {
                    splits.push(format!(
                        "frame due {:?} began {:?}, cluster sent {:?}",
                        frame.tick - self.start,
                        frame.start - self.start,
                        cluster
                            .iter()
                            .map(|s| s.at.saturating_duration_since(self.start))
                            .collect::<Vec<_>>()
                    ));
                }
            }
        }
        splits
    }

    /// Passes at or after a held frame's cap that still held it back.
    pub(super) fn overheld(&self) -> Vec<(Duration, Duration)> {
        self.withheld
            .iter()
            .filter(|(tick, at)| *at >= *tick + CAP)
            .map(|(tick, at)| (*tick - self.start, *at - *tick))
            .collect()
    }

    /// Grid frames by tick, after the start.
    pub(super) fn grid_frames(&self, output: TrackId) -> Vec<Frame> {
        self.frames
            .iter()
            .filter(|f| f.output == output && !f.start_send && f.tick > self.start)
            .copied()
            .collect()
    }
}

/// Each message in `packet`, in order, with its first float argument (NaN if none).
fn messages_of(packet: rosc::OscPacket, into: &mut VecDeque<(String, f32)>) {
    match packet {
        rosc::OscPacket::Message(message) => {
            let value = match message.args.first() {
                Some(rosc::OscType::Float(v)) => *v,
                Some(rosc::OscType::Double(v)) => *v as f32,
                Some(rosc::OscType::Int(v)) => *v as f32,
                _ => f32::NAN,
            };
            into.push_back((message.addr, value));
        }
        rosc::OscPacket::Bundle(bundle) => {
            for packet in bundle.content {
                messages_of(packet, into);
            }
        }
    }
}

/// The output a `Send` or `Automate` goes to.
fn output_of(action: &PlannedAction) -> TrackId {
    match action {
        PlannedAction::Send { output, .. } | PlannedAction::Automate { output, .. } => *output,
        _ => unreachable!("only sends and jumps are recorded"),
    }
}
