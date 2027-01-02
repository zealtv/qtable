//! Every send to a receiver passes through its output stage (the output stage design, 2026-10-15).
//! Clip events go out at once and are counted. Parameter values land in a slot per
//! `(ParameterRef, output)` and go out on frames, on a wall-clock grid at the output's Frame Rate
//! shared by every output from one anchor. With nothing to send, a stage has no deadline.
//! An optional Budget (messages per second) defers parameter changes and skips repeats but never
//! holds back an event; Refresh resends every value round-robin; Bundle packs messages into
//! datagrams of at most one Ethernet MTU.

pub(super) mod budget;
pub(super) mod bundle;
pub(super) mod cluster;
pub(super) mod frame;
mod merge;
mod send;
pub(super) mod slot;
mod stage;
pub(crate) mod throughput;

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;
#[cfg(feature = "dev-hooks")]
use std::time::Duration;
use std::time::Instant;

use rosc::OscPacket;

use super::events::EventSink;
use super::parameter_controls::{Control, Controls};
use super::stage::{Leaving, Mark, Memories, Passage};
use super::{SchedulerEvent, delay, marks};
use crate::activity::Activity;
use crate::generator::StreamId;
#[cfg(test)]
use crate::model::ParameterRef;
use crate::model::{Project, Track, TrackId};
use crate::sender::OscSender;
use crate::sent::{MessageKind, PlaceTap};
use crate::source::Source;
use cluster::Chain;
use frame::FrameGrid;
use send::Out;
use slot::Run;
use stage::Stage;

#[cfg(test)]
use throughput::Counts;

/// One stage per destination: every output track, and Main while it has a host.
pub(super) struct OutputStages {
    /// The scheduler thread's start, or the transport start less `grid_lead`: every output's
    /// frame grid counts from it.
    anchor: Instant,
    /// Every parameter value the stages sample, published to each stage by `Arc`.
    values: Arc<super::values::Values>,
    stages: Vec<Stage>,
    /// The controls the slots were last merged from; an update merges again only the strips whose
    /// controls aren't these.
    controls: Controls,
    /// Strips a value edit has written to since the last merge: their slots no longer hold what
    /// their controls say, so the next update merges them again whatever their controls are.
    /// Without this, an update whose project shares a strip's handle from before the value edit
    /// (an undo snapshot, a client's copy) would find the strip clean and leave the edited value
    /// in its slot.
    edited: HashSet<TrackId>,
    /// Transport runs whose Every Frame sends may still be due, oldest first.
    runs: Vec<Run>,
    membership_changed: bool,
    warned_oversize: HashSet<TrackId>,
    /// Where the Monitors in the chains record what reaches them; None in a rig without a reader.
    places: Option<PlaceTap>,
    /// See `take_forgotten`.
    forgotten: Vec<Memories>,
    /// Emit `FrameSent` for every frame, for measurements.
    pub diagnostics: bool,
    /// The worker samples actual send timing; deterministic test rigs use their supplied clock.
    #[cfg(test)]
    pub live_timing: bool,
    /// Frames leave a packet at a time through `send_next`, so the worker can send other outputs'
    /// due hits between them; otherwise each frame goes whole as it is built.
    #[cfg(test)]
    pub resumable: bool,
    /// Measurements only: at transport start, re-anchor every output's frame grid so that a tick
    /// falls this long before the start. None keeps the scheduler thread's anchor.
    #[cfg(feature = "dev-hooks")]
    pub grid_lead: Option<Duration>,
}

/// Test only: one slot's parameter, address and settings, as `layout` lists them.
#[cfg(test)]
pub(super) type SlotLayout = (ParameterRef, String, slot::Settings);

impl OutputStages {
    /// Stages that know every current value but owe no sends, as a set opens silently.
    pub fn new(project: &Project, controls: Controls, anchor: Instant) -> Self {
        let mut stages = Self {
            anchor,
            values: Default::default(),
            stages: Vec::new(),
            controls: Controls::default(),
            edited: HashSet::new(),
            runs: Vec::new(),
            membership_changed: true,
            warned_oversize: HashSet::new(),
            places: None,
            forgotten: Vec::new(),
            diagnostics: false,
            #[cfg(test)]
            live_timing: false,
            #[cfg(test)]
            resumable: false,
            #[cfg(feature = "dev-hooks")]
            grid_lead: None,
        };
        stages.apply(project, controls, anchor, true);
        stages
    }

    /// Playback always samples the live clock and yields between frame packets. Only the
    /// deterministic test rigs can select a synthetic clock or whole-frame dispatch.
    pub fn for_playback(project: &Project, controls: Controls, anchor: Instant) -> Self {
        let stages = Self::new(project, controls, anchor);
        #[cfg(test)]
        let stages = Self {
            live_timing: true,
            resumable: true,
            ..stages
        };
        stages
    }

    /// Have the Monitors in the chains record what reaches them to `places`.
    pub fn record_places(&mut self, places: PlaceTap) {
        for passage in self.stages.iter_mut().filter_map(|s| s.passage.as_mut()) {
            passage.record_to(places.clone());
        }
        self.places = Some(places);
    }

    fn live_timing(&self) -> bool {
        #[cfg(test)]
        {
            self.live_timing
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    fn resumable(&self) -> bool {
        #[cfg(test)]
        {
            self.resumable
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    pub fn sync_automation(
        &mut self,
        planner: &super::Planner,
        clock: &crate::clock::InternalClock,
        now: Instant,
    ) -> Arc<super::values::Values> {
        self.sync_automation_control(planner, clock, now, &[], None)
    }

    pub fn sync_automation_control(
        &mut self,
        planner: &super::Planner,
        clock: &crate::clock::InternalClock,
        now: Instant,
        manual: &[crate::model::FieldRef],
        reenable: Option<&Option<Vec<crate::model::FieldRef>>>,
    ) -> Arc<super::values::Values> {
        marks::mark("sync.begin");
        let previous = Arc::clone(&self.values);
        let values = Arc::make_mut(&mut self.values);
        let kept = values.sync(planner, clock, now) && manual.is_empty() && reenable.is_none();
        marks::mark("sync.automation");
        values.control(now, manual, reenable);
        for stage in &mut self.stages {
            stage.values = Arc::clone(&self.values);
            // With no value changed, a sample stands if it is as new as the last send, as an older one
            // could miss what moved in between, and if no earlier change has come to this output since:
            // a late one may have an edit's still ahead of it.
            let from = stage.sampled_to().filter(|_| kept);
            for (target, slot) in &mut stage.slots {
                let delay_ms = slot.settings.delay_ms;
                if let (Some(from), Some(at)) = (from, slot.sampled_at())
                    && at >= from
                    && self.values.same_state(at, now, delay_ms)
                {
                    continue;
                }
                slot.forget_sample();
                if let Some(value) = self.values.sample(target, now, slot.settings.delay_ms) {
                    slot.sample(value, now);
                }
            }
            stage.plan(&self.runs);
        }
        marks::mark("sync.end");
        previous
    }

    /// What moves the set's parameters beside its own modulators, for tests and measurements; the next sync
    /// indexes and samples them.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub fn set_offsets(&mut self, offsets: impl Into<Arc<[Arc<dyn super::values::Offset>]>>) {
        Arc::make_mut(&mut self.values).set_offsets(offsets);
    }

    /// Whether a consumed event at `at` changed what drives automation from `at` on.
    pub fn automation_changes(
        &self,
        planner: &super::Planner,
        clock: &crate::clock::InternalClock,
        at: Instant,
    ) -> bool {
        self.values.changes(planner, clock, at)
    }

    /// The value snapshot the stages sample, as last synced.
    pub fn values(&self) -> &Arc<super::values::Values> {
        &self.values
    }

    pub fn automation_values(&self, now: Instant) -> Vec<super::AutomationValue> {
        self.values.values(now)
    }

    pub fn modulated_values(&self, now: Instant) -> super::ModulatedValues {
        self.values.modulated(now)
    }

    pub fn wave_places(&self, now: Instant) -> Vec<super::WavePlace> {
        self.values.wave_places(now)
    }

    /// Accept an edited project: a changed value is stamped now; a new or re-addressed slot,
    /// or one whose receiver moved, sends its value again. Only the strips whose controls changed
    /// are merged again; the others' slots stay as they are. Returns the controls replaced, for
    /// the caller to free off this thread. A `quiet` update (an import or a preset's load, its
    /// undo and its redo) brings its new slots in owing nothing, as a set opens.
    pub fn update(
        &mut self,
        project: &Project,
        controls: Controls,
        now: Instant,
        quiet: bool,
    ) -> Controls {
        self.apply(project, controls, now, quiet)
    }

    /// `update`, building the project's controls from the ones the stages hold.
    #[cfg(test)]
    pub fn update_project(&mut self, project: &Project, now: Instant) -> Controls {
        let controls = self.controls.rebuild(project);
        self.update(project, controls, now, false)
    }

    /// What Deliveries remembered that nothing needs any more, for the reaper: it can be thousands
    /// of messages. None where there is nothing, as nearly always.
    pub fn take_forgotten(&mut self) -> Option<Vec<Memories>> {
        (!self.forgotten.is_empty()).then(|| std::mem::take(&mut self.forgotten))
    }

    /// The controls the slots were last merged from.
    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Value-only edit: membership, routing and all unrelated prepared samples stay intact.
    pub fn update_parameters(
        &mut self,
        project: &Arc<Project>,
        fields: &[crate::model::FieldRef],
        now: Instant,
    ) -> Arc<super::values::Values> {
        marks::mark("parameters.begin");
        let previous = Arc::clone(&self.values);
        Arc::make_mut(&mut self.values).update_parameters(project, now, fields);
        let targets: HashSet<_> = fields.iter().map(|field| &field.parameter).collect();
        self.edited
            .extend(targets.iter().map(|target| target.track));
        for stage in &mut self.stages {
            stage.values = Arc::clone(&self.values);
            for target in &targets {
                let Some(&index) = stage.slot_index.get(*target) else {
                    // Muted/soloed-away or unrouted fields still get their runtime override.
                    continue;
                };
                let (_, slot) = &mut stage.slots[index];
                if let Some(value) = project
                    .parameter(target)
                    .and_then(|parameter| super::parameter_controls::send_values(&parameter))
                {
                    slot.edit(value, now);
                }
                slot.forget_sample();
                if let Some(value) = self.values.sample(target, now, slot.settings.delay_ms) {
                    slot.sample(value, now);
                }
            }
            stage.plan(&self.runs);
        }
        marks::mark("parameters.end");
        previous
    }

    fn apply(
        &mut self,
        project: &Project,
        controls: Controls,
        now: Instant,
        quiet: bool,
    ) -> Controls {
        let mut moved = Vec::new();
        let mut stages = Vec::new();
        for output in project.configured_destinations() {
            let Some(destination) = output.destination() else {
                continue;
            };
            let settings = output.output_stage().cloned().unwrap_or_default();
            let rate = settings.frame_rate;
            let stage = match self.stages.iter().position(|s| s.output == output.id) {
                Some(index) => {
                    let mut stage = self.stages.swap_remove(index);
                    if stage.destination != *destination {
                        stage.destination = destination.clone();
                        moved.push(output.id);
                    }
                    if stage.grid.rate() != rate {
                        stage.grid = FrameGrid::new(self.anchor, rate);
                    }
                    stage
                }
                None => Stage::new(output.id, destination.clone(), self.anchor, rate),
            };
            let mut stage = stage;
            stage.configure(&settings, now);
            let old = stage.passage.take();
            stage.passage = Passage::of(controls.chains(), output.id, self.places.as_ref());
            if let Some(mut old) = old {
                // Another receiver has been told nothing: its Deliveries start again.
                let told = moved.last() != Some(&output.id);
                let gone = match &mut stage.passage {
                    Some(passage) if told => passage.keep(old),
                    _ => old.take_memories(),
                };
                if !gone.is_empty() {
                    self.forgotten.push(gone);
                }
            }
            stages.push(stage);
        }
        let gone = std::mem::replace(&mut self.stages, stages);
        let passages = gone.into_iter().filter_map(|stage| stage.passage);
        self.forgotten.extend(
            passages
                .map(|mut passage| passage.take_memories())
                .filter(|memories| !memories.is_empty()),
        );
        self.membership_changed = true;
        let previous = std::mem::replace(&mut self.controls, controls);
        if previous.targets() != self.controls.targets() {
            Arc::make_mut(&mut self.values).set_targets(self.controls.targets());
        }
        // A strip whose controls are the very ones its slots were merged from keeps its slots,
        // unless a value edit has written to them since.
        let edited = std::mem::take(&mut self.edited);
        let kept: HashMap<TrackId, &Arc<[Control]>> = previous
            .sources()
            .iter()
            .map(|source| (source.track, &source.controls))
            .collect();
        let clean: HashSet<TrackId> = self
            .controls
            .sources()
            .iter()
            .filter(|source| {
                !edited.contains(&source.track)
                    && kept
                        .get(&source.track)
                        .is_some_and(|old| Arc::ptr_eq(old, &source.controls))
            })
            .map(|source| source.track)
            .collect();
        for stage in &mut self.stages {
            stage.merge(&self.controls, &clean, now, quiet);
            if moved.contains(&stage.output) {
                for (_, slot) in &mut stage.slots {
                    slot.resend(now);
                }
            }
            let index = &stage.slot_index;
            stage
                .deferred_slots
                .retain(|target| index.contains_key(target));
            stage.deferring = !stage.deferred_slots.is_empty();
            stage.plan(&self.runs);
        }
        previous
    }

    /// Something sent to `output` never left: its Deliveries can't tell now what the receiver holds.
    /// Cheap enough for a send that fails each time.
    pub fn doubt(&mut self, output: TrackId) {
        if let Some(stage) = self.stages.iter_mut().find(|stage| stage.output == output) {
            stage.doubt();
        }
    }

    /// The host of `output` stands for another machine now, which has been told nothing.
    pub fn another_receiver(&mut self, output: TrackId) {
        let stage = self.stages.iter_mut().find(|stage| stage.output == output);
        if let Some(passage) = stage.and_then(|stage| stage.passage.as_mut()) {
            passage.forget();
        }
    }

    /// Say every value the Delivery `device` remembers once more, to each Output it remembers them of,
    /// in the frames to come.
    pub fn send_all(&mut self, device: crate::model::DeviceId, now: Instant) {
        for stage in &mut self.stages {
            if let Some(passage) = &mut stage.passage {
                passage.owe_all(device, now, &stage.values);
                stage.plan_own();
            }
        }
    }

    /// Where every output's frame grid counts from.
    pub fn frames_from(&self) -> Instant {
        self.anchor
    }

    /// Transport start: every value goes again, and Every Frame runs until Stop.
    pub fn start(&mut self, now: Instant) {
        self.stop(now);
        #[cfg(feature = "dev-hooks")]
        if let Some(anchor) = self.grid_lead.and_then(|lead| now.checked_sub(lead)) {
            self.anchor = anchor;
            for stage in &mut self.stages {
                stage.grid = FrameGrid::new(anchor, stage.grid.rate());
            }
        }
        self.runs.push(Run {
            start: now,
            stop: None,
        });
        for stage in &mut self.stages {
            for (_, slot) in &mut stage.slots {
                slot.start(now);
            }
            stage.plan(&self.runs);
        }
    }

    /// Every Frame stops at the first frame whose shifted musical time passes `now`, so a
    /// positive delay still delivers the tail. Stop sends no final message.
    pub fn stop(&mut self, now: Instant) {
        if let Some(run) = self.runs.last_mut().filter(|run| run.stop.is_none()) {
            run.stop = Some(now);
            for stage in &mut self.stages {
                stage.plan(&self.runs);
            }
        }
    }

    pub fn jump(&mut self, output: TrackId, fields: &[crate::model::FieldRef], at: Instant) {
        let began = self.diagnostics.then(Instant::now);
        let Some(stage) = self.stages.iter_mut().find(|stage| stage.output == output) else {
            return;
        };
        let mut jumped = HashSet::new();
        for field in fields {
            let Some(&index) = stage.slot_index.get(&field.parameter) else {
                continue;
            };
            if jumped.contains(&index) {
                continue;
            }
            let (target, slot) = &mut stage.slots[index];
            if !self.values.follows(field, at, slot.settings.delay_ms) {
                continue;
            }
            // A launch's own sync already sampled every slot at this instant.
            let value = if slot.sampled(at) {
                Some(slot.value_at(at))
            } else {
                self.values.sample(target, at, slot.settings.delay_ms)
            };
            if let Some(value) = value {
                slot.jump(value, at, &self.values);
                stage.jump_due(at);
                jumped.insert(index);
            }
        }
        stage.jump_timing = began.map(|began| (began, Instant::now()));
    }

    /// Run the setter lines of one hit at its musical instant `at`: `lines` writes through the
    /// values it is given, each line reading what the ones above it wrote. The shared values are
    /// replaced once, however many lines there are; the old ones come back, for the caller to
    /// free off this thread. Each written parameter then sends its value once on every output it
    /// reaches, that output's delay after the hit, or now where the output sends early.
    pub fn write(
        &mut self,
        at: Instant,
        lines: impl FnOnce(&mut super::values::Values, Instant),
    ) -> Arc<super::values::Values> {
        let previous = Arc::clone(&self.values);
        let values = Arc::make_mut(&mut self.values);
        let mark = values.write_mark();
        lines(values, at);
        for stage in &mut self.stages {
            stage.values = Arc::clone(&self.values);
            for (field, written) in self.values.written_since(mark) {
                stage.write(&field.parameter, at, written);
            }
        }
        previous
    }

    /// Send a clip event at once, counting it against its output's Budget. With Bundle on, events
    /// due at one instant leave together as a bundle; `flush_events` sends them as soon as the
    /// next event is due later. With diagnostics, every event reports `Sent` once, its lateness
    /// taken just before the send call of the datagram that carries it, whether that's now or
    /// at the flush; an event whose send fails reports only the error. `source` names what
    /// played the event (a clip, or a control pressed by hand); it is asked for every send, for
    /// the tap's copy and the meters.
    ///
    /// A processor on the way may have dropped the message, or put several in its place, each then
    /// sent as an event of its own. None where nothing was left to send, which is no fault: the
    /// caller then has nothing to show for the send.
    #[allow(clippy::too_many_arguments)]
    pub fn event(
        &mut self,
        sender: &mut OscSender,
        tx: &mut EventSink,
        output: &Track,
        packet: &OscPacket,
        at: Instant,
        now: Instant,
        source: &dyn Fn() -> Option<Source>,
    ) -> io::Result<Option<usize>> {
        let diagnostics = self.diagnostics;
        let Some(stage) = self.stages.iter_mut().find(|s| s.output == output.id) else {
            return send_now(sender, tx, output, packet, at, diagnostics, source).map(Some);
        };
        if let Some((_, bucket)) = &mut stage.budget {
            bucket.event(now);
        }
        let resolved = sender.is_resolved(output);
        if let (Some(passage), OscPacket::Message(message)) = (&mut stage.passage, packet)
            && output.mixer.active
            && resolved
        {
            let from = source().unwrap_or(Source::Output(output.id));
            let mark = Mark {
                source: from,
                kind: MessageKind::Event,
                again: false,
                ends: false,
            };
            let beat = passage.beat(from, at);
            let mut passed = std::mem::take(&mut stage.passed);
            passage.pass(
                message.clone(),
                mark,
                None,
                beat,
                now,
                &stage.values,
                &mut passed,
            );
            if let Some((_, bucket)) = &mut stage.budget {
                for _ in 1..passed.len() {
                    bucket.event(now);
                }
            }
            let mut sent = None;
            for (part, message) in passed.drain(..).enumerate() {
                if stage.bundle {
                    stage.hold(
                        (message, part > 0),
                        source(),
                        at,
                        sender,
                        output,
                        tx,
                        diagnostics,
                    );
                    sent = Some(sent.unwrap_or(0));
                    continue;
                }
                let packet = OscPacket::Message(message);
                let bytes = send_now(sender, tx, output, &packet, at, diagnostics, source)
                    .inspect_err(|_| stage.doubt())?;
                stage.count_datagram(bytes);
                sent = Some(sent.unwrap_or(0) + bytes);
            }
            stage.passed = passed;
            return Ok(sent);
        }
        if let (true, true, OscPacket::Message(message)) = (stage.bundle, resolved, packet) {
            let message = message.clone();
            stage.hold(
                (message, false),
                source(),
                at,
                sender,
                output,
                tx,
                diagnostics,
            );
            return Ok(Some(0));
        }
        let bytes = send_now(sender, tx, output, packet, at, diagnostics, source)?;
        stage.count_datagram(bytes);
        Ok(Some(bytes))
    }

    /// Send one packet of a generator's stream, counting it in the output's
    /// throughput. `kind` is the class of every message it carries (a stream packet bundles only
    /// one class), and `sources` names each message's generator output. Budget was settled per
    /// message as the packet was built (`stream_budget`); Bundle too (`bundles`).
    pub fn stream(
        &mut self,
        sender: &mut OscSender,
        output: &Track,
        packet: &OscPacket,
        kind: MessageKind,
        sources: &[Source],
    ) -> io::Result<usize> {
        let bytes = sender.send_from(output, packet, kind, None, &mut |index| {
            sources.get(index).copied()
        })?;
        if bytes > 0
            && let Some(stage) = self.stages.iter_mut().find(|s| s.output == output.id)
        {
            stage.counts.messages += sources.len() as u64;
            stage.counts.packets += 1;
            stage.counts.bytes += bytes as u64;
        }
        Ok(bytes)
    }

    /// The way out as it stands, for the streams an edit about to apply at `at` sends off.
    pub fn leaving(&self, at: Instant) -> Leaving {
        Leaving {
            chains: self.controls.chains().cloned(),
            values: Arc::clone(&self.values),
            at,
        }
    }

    /// Whether a generator's stream meets a processor on its way to `output`: on the way it had when
    /// it went, for one that is `leaving`. Where none does, its messages go as they are.
    pub fn stream_passes(&self, output: TrackId, leaving: Option<&Leaving>) -> bool {
        match leaving {
            Some(left) => left.chains.is_some(),
            None => self
                .stages
                .iter()
                .any(|stage| stage.output == output && stage.passage.is_some()),
        }
    }

    /// Take one message of a generator's stream, of the beat `beat`, past the processors on its way
    /// to `output`: those it had when its stream went, for one that is `leaving`. What comes out is
    /// added to `out`; what a processor added takes Budget tokens as a hit does.
    #[allow(clippy::too_many_arguments)]
    pub fn pass_stream(
        &mut self,
        output: TrackId,
        message: rosc::OscMessage,
        mark: Mark,
        beat: Instant,
        now: Instant,
        leaving: Option<&Leaving>,
        out: &mut Vec<rosc::OscMessage>,
    ) {
        let before = out.len();
        if let Some(left) = leaving {
            let chains = left.chains.as_ref();
            match Passage::of(chains, output, self.places.as_ref()) {
                Some(mut passage) => {
                    // It goes the old way to the same receiver, so what the Deliveries there now
                    // remember of it counts, and must hear of this message.
                    let stage = self.stages.iter_mut().find(|s| s.output == output);
                    let mut standing = stage.and_then(|stage| stage.passage.as_mut());
                    if let Some(standing) = &mut standing {
                        passage.set_memories(standing.take_memories());
                    }
                    passage.pass(
                        message,
                        mark,
                        None,
                        beat.min(left.at),
                        now,
                        &left.values,
                        out,
                    );
                    if let Some(standing) = standing {
                        standing.set_memories(passage.take_memories());
                    }
                    self.plan_own(output);
                }
                None => out.push(message),
            }
        } else {
            let stage = self.stages.iter_mut().find(|s| s.output == output);
            match stage.and_then(|stage| Some((stage.passage.as_mut()?, &stage.values))) {
                Some((passage, values)) => {
                    passage.pass(message, mark, None, beat, now, values, out);
                    self.plan_own(output);
                }
                None => out.push(message),
            }
        }
        let stage = self.stages.iter_mut().find(|s| s.output == output);
        if let Some((_, bucket)) = stage.and_then(|stage| stage.budget.as_mut()) {
            for _ in before + 1..out.len() {
                bucket.event(now);
            }
        }
    }

    /// See `Stage::plan_own`.
    fn plan_own(&mut self, output: TrackId) {
        if let Some(stage) = self.stages.iter_mut().find(|stage| stage.output == output) {
            stage.plan_own();
        }
    }

    /// The output's Budget as the generator's stream `stream` meets it; None while its Budget is Off.
    pub fn stream_budget(&mut self, output: TrackId, stream: StreamId) -> Option<StreamBudget<'_>> {
        let stage = self.stages.iter_mut().find(|s| s.output == output)?;
        let deferring = stage.deferring;
        let (_, bucket) = stage.budget.as_mut()?;
        Some(StreamBudget {
            bucket,
            deferring,
            ticks: Some((&mut stage.stream_ticks, stream)),
        })
    }

    /// Whether the output packs messages into bundles.
    pub fn bundles(&self, output: TrackId) -> bool {
        self.stages
            .iter()
            .any(|stage| stage.output == output && stage.bundle)
    }

    /// Count stream values the output's Budget skipped, and messages too large for a bundle.
    pub fn count_stream(&mut self, output: TrackId, skipped: u64, oversize: u64) {
        if let Some(stage) = self.stages.iter_mut().find(|s| s.output == output) {
            stage.counts.skipped += skipped;
            stage.counts.oversize += oversize;
        }
    }

    /// Send held events, except those due at `keep`: the next event may join their bundle.
    pub fn flush_events(
        &mut self,
        project: &Project,
        sender: &mut OscSender,
        tx: &mut EventSink,
        keep: Option<Instant>,
    ) {
        let diagnostics = self.diagnostics;
        for stage in &mut self.stages {
            if stage.held.is_empty() || stage.held_at == keep {
                continue;
            }
            match project.destination(stage.output) {
                Some(output) => stage.flush(sender, output, tx, diagnostics),
                None => {
                    stage.held.clear();
                    stage.held_sources.clear();
                }
            }
        }
    }

    /// The nearest frame or start send among outputs that can send now.
    pub fn deadline(&self, project: &Project, sender: &OscSender) -> Option<Instant> {
        self.stages
            .iter()
            .filter_map(|stage| Some((stage.output, stage.due()?)))
            .filter(|(output, _)| {
                project
                    .destination(*output)
                    .is_some_and(|o| sender.is_resolved(o))
            })
            .map(|(_, due)| due)
            .min()
    }

    /// Send the frames and start sends due by `now`; a grid frame waits for the remaining clip
    /// events in `chain` (taken at `now`) while `cluster::release` holds it back.
    pub fn dispatch(
        &mut self,
        project: &Project,
        sender: &mut OscSender,
        activity: &Activity,
        tx: &mut EventSink,
        chain: &Chain,
    ) {
        let now = chain.now;
        let mut dispatched = false;
        let live_timing = self.live_timing();
        let resumable = self.resumable();
        for stage in &mut self.stages {
            if !stage.due().is_some_and(|due| due <= now) {
                continue;
            }
            let Some(output) = project
                .destination(stage.output)
                .filter(|o| o.destination().is_some() && sender.is_resolved(o))
            else {
                continue;
            };
            let mut out = Out {
                output,
                sender,
                activity,
                tx,
                diagnostics: self.diagnostics,
                live_timing,
                now,
                due: stage.due().unwrap(),
                jump: None,
                withheld: None,
                resumable,
            };
            dispatched |= stage.dispatch(&self.runs, &mut out, chain);
        }
        if dispatched {
            self.forget_runs(now);
        }
    }

    /// The one rule for a hit and its output's controls, asked before every hit goes: a value a
    /// setter line wrote, or Play sends again, goes before a hit due at the same instant or later
    /// (decided 2026-12-22). True where that output still owed one: it has been built, to leave
    /// before other outputs' frames, and the hit waits. False where nothing is owed, or the
    /// output can't send. A pass's own look at the frames can't promise this, since the hit may
    /// fall due after it, and while another output's frame is part-way out there is none.
    #[allow(clippy::too_many_arguments)]
    pub fn start_ahead(
        &mut self,
        project: &Project,
        sender: &mut OscSender,
        activity: &Activity,
        tx: &mut EventSink,
        (output, hit): (TrackId, Instant),
        now: Instant,
    ) -> bool {
        let (live_timing, resumable) = (self.live_timing(), self.resumable());
        // Most hits are owed nothing, and look no further than this.
        let Some(stage) = self
            .stages
            .iter_mut()
            .find(|stage| stage.output == output)
            .filter(|stage| stage.start_before(hit).is_some())
        else {
            return false;
        };
        let Some(output) = project
            .destination(output)
            .filter(|o| o.destination().is_some() && sender.is_resolved(o))
        else {
            return false;
        };
        let mut out = Out {
            output,
            sender,
            activity,
            tx,
            diagnostics: self.diagnostics,
            live_timing,
            now,
            due: hit,
            jump: None,
            withheld: None,
            resumable,
        };
        stage.start_ahead(hit, &self.runs, &mut out)
    }

    /// Whether an ordinary frame for a tick before `before` is part-way out, or owed on an output
    /// it can reach, so a command arriving then waits for it (`commands::Hold`). Frames to
    /// unresolved destinations don't go, so they don't hold commands.
    pub fn earlier_frame(
        &mut self,
        project: &Project,
        sender: &OscSender,
        before: Instant,
    ) -> bool {
        let mut owed = self.sending();
        for stage in &mut self.stages {
            let reachable = project
                .destination(stage.output)
                .is_some_and(|o| o.destination().is_some() && sender.is_resolved(o));
            owed |= reachable && stage.earlier_frame(&self.runs, before);
        }
        owed
    }

    /// Whether a grid frame was held back since the last call because the plan behind `pending`
    /// couldn't see `cluster::CLEARANCE` ahead; the worker then plans again at once.
    pub fn take_replan(&mut self) -> bool {
        self.stages
            .iter_mut()
            .fold(false, |any, stage| std::mem::take(&mut stage.replan) | any)
    }

    /// Whether any output holds Bundle On events back. The worker flushes them before taking a
    /// command, or holds the command while an event due at their instant remains, so a command
    /// (a closing track valve included) never applies under a held bundle.
    pub fn holds_events(&self) -> bool {
        self.stages.iter().any(|stage| !stage.held.is_empty())
    }

    /// Whether any frame still has packets to send.
    pub fn sending(&self) -> bool {
        self.stages.iter().any(Stage::sending)
    }

    /// The outputs whose frame's last packet went since the last call; the caller stamps the
    /// completion with its own clock (`turns::Backlogs`).
    pub fn take_completed(&mut self) -> Vec<TrackId> {
        self.stages
            .iter_mut()
            .filter_map(|stage| std::mem::take(&mut stage.completed).then_some(stage.output))
            .collect()
    }

    /// Whether `output` still has frame packets to send; its hits must wait for them.
    pub fn sending_to(&self, output: TrackId) -> bool {
        self.stages
            .iter()
            .any(|stage| stage.output == output && stage.sending())
    }

    /// Send the next packet of the frame a due hit waits for (`start_ahead`), else of whichever
    /// sending frame is due earliest.
    pub fn send_next(
        &mut self,
        project: &Project,
        sender: &mut OscSender,
        activity: &Activity,
        tx: &mut EventSink,
    ) {
        let live_timing = self.live_timing();
        let Some(stage) = self
            .stages
            .iter_mut()
            .filter(|stage| stage.sending())
            .min_by_key(|stage| (!stage.awaited(), stage.sending_due()))
        else {
            return;
        };
        match project
            .destination(stage.output)
            .filter(|o| o.destination().is_some() && sender.is_resolved(o))
        {
            Some(output) => {
                stage.send_next(sender, output, activity, tx, self.diagnostics, live_timing)
            }
            None => stage.abandon(),
        }
    }

    /// Rebuild expensive frame deadlines after the packets already due at this instant leave.
    pub fn replan_dirty(&mut self) {
        for stage in &mut self.stages {
            if stage.needs_plan {
                stage.plan(&self.runs);
            }
        }
    }

    /// Drop stopped runs whose tails have passed for every slot.
    fn forget_runs(&mut self, now: Instant) {
        if self.runs.iter().all(|run| run.stop.is_none()) {
            return;
        }
        let latest = self
            .stages
            .iter()
            .flat_map(|stage| &stage.slots)
            .map(|(_, slot)| slot.settings.delay_ms)
            .fold(0.0, f64::max);
        self.runs.retain(|run| {
            run.stop
                .is_none_or(|stop| delay::shift(stop, latest).is_none_or(|end| end > now))
        });
    }

    /// Publish counters without ever waiting for a snapshot reader.
    pub fn publish(
        &mut self,
        shared: &throughput::Published,
        project: &Project,
        tx: &mut EventSink,
        now: Instant,
    ) {
        if !self.membership_changed
            && self
                .stages
                .iter()
                .all(|stage| stage.published == Some((stage.counts, stage.deferring)))
        {
            return;
        }
        for stage in &self.stages {
            if stage.counts.oversize > 0 && self.warned_oversize.insert(stage.output) {
                let name = project
                    .track(stage.output)
                    .map_or("?", |track| track.name.as_str());
                tx.send(SchedulerEvent::OutputOversize {
                    output: stage.output,
                    name: name.to_owned(),
                });
            }
        }
        if shared.record(
            self.stages
                .iter()
                .map(|stage| (stage.output, stage.counts, stage.deferring)),
            now,
        ) {
            self.membership_changed = false;
            for stage in &mut self.stages {
                stage.published = Some((stage.counts, stage.deferring));
            }
        }
    }

    /// The parameters whose slots have a value waiting to be sent, on any output, in slot order.
    #[cfg(test)]
    pub(super) fn owed(&self) -> Vec<ParameterRef> {
        let mut owed = Vec::new();
        for stage in &self.stages {
            for (target, slot) in &stage.slots {
                let mut wants = false;
                slot.wants(stage.grid.period(), &self.runs, |_| wants = true);
                if wants {
                    owed.push(target.clone());
                }
            }
        }
        owed
    }

    /// Each stage's output and its slots' parameters, addresses and settings, in slot order;
    /// panics where the slot index doesn't name each slot's place.
    #[cfg(test)]
    pub(super) fn layout(&self) -> Vec<(TrackId, Vec<SlotLayout>)> {
        self.stages
            .iter()
            .map(|stage| {
                assert_eq!(stage.slot_index.len(), stage.slots.len());
                for (index, (target, _)) in stage.slots.iter().enumerate() {
                    assert_eq!(stage.slot_index.get(target), Some(&index), "{target:?}");
                }
                let slots = stage
                    .slots
                    .iter()
                    .map(|(target, slot)| {
                        (target.clone(), slot.address.clone(), slot.settings.clone())
                    })
                    .collect();
                (stage.output, slots)
            })
            .collect()
    }

    /// The value each stage's slot for `target` holds, in stage order.
    #[cfg(test)]
    pub(super) fn value_of(
        &self,
        target: &ParameterRef,
    ) -> Vec<super::parameter_controls::SendValues> {
        self.stages
            .iter()
            .filter_map(|stage| {
                stage
                    .slot_index
                    .get(target)
                    .map(|&i| stage.slots[i].1.value())
            })
            .collect()
    }

    /// Every slot's address on `output`, in slot order.
    #[cfg(test)]
    pub(super) fn addresses(&self, output: TrackId) -> Vec<String> {
        self.stages
            .iter()
            .filter(|stage| stage.output == output)
            .flat_map(|stage| stage.slots.iter().map(|(_, slot)| slot.address.clone()))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn counts(&self, output: TrackId) -> Option<Counts> {
        self.stages
            .iter()
            .find(|stage| stage.output == output)
            .map(|stage| stage.counts)
    }
}

/// An output's Budget as a generator's stream meets it (decided 2026-12-03). A
/// stream tick's values are a repeat the next tick supersedes, so they rank below the output's
/// parameter changes, as `budget::select` ranks repeats: they go only if the bucket holds a token
/// for each, never into debt, and not at all while a change waits for room. Its events take tokens
/// as clip events do, and always go.
pub(crate) struct StreamBudget<'a> {
    bucket: &'a mut budget::TokenBucket,
    /// The output has parameter changes waiting for room in the Budget.
    deferring: bool,
    /// Where the stream's ticks are noted, and its id.
    ticks: Option<(&'a mut budget::StreamTicks, StreamId)>,
}

impl<'a> StreamBudget<'a> {
    #[cfg(test)]
    pub(crate) fn new(bucket: &'a mut budget::TokenBucket, deferring: bool) -> Self {
        Self {
            bucket,
            deferring,
            ticks: None,
        }
    }

    /// Whether a tick's `count` values may go at `now`: all or none.
    pub(crate) fn take(&mut self, count: u32, now: Instant) -> bool {
        if let Some((ticks, stream)) = &mut self.ticks {
            ticks.asked(*stream, count, now);
        }
        !self.deferring && self.bucket.try_take(count, now)
    }

    /// An event sent at `now` takes a token, as a clip event does.
    pub(crate) fn event(&mut self, now: Instant) {
        if let Some((ticks, stream)) = &mut self.ticks {
            ticks.hit(*stream, now);
        }
        self.bucket.event(now);
    }
}

/// Send a clip event's packet now. With `diagnostics`, report it `Sent` once the sender accepts
/// it, its lateness taken just before the send call.
fn send_now(
    sender: &mut OscSender,
    tx: &mut EventSink,
    output: &Track,
    packet: &OscPacket,
    due: Instant,
    diagnostics: bool,
    source: &dyn Fn() -> Option<Source>,
) -> io::Result<usize> {
    let before = Instant::now();
    let bytes = sender.send_from(output, packet, MessageKind::Event, None, &mut |_| source())?;
    if diagnostics {
        tx.send(SchedulerEvent::Sent {
            due,
            lateness: before.saturating_duration_since(due),
        });
    }
    Ok(bytes)
}

/// Test-only count of the controls merged into slots on this thread, so a test can show which
/// slots an update touched.
#[cfg(test)]
pub(super) mod merged {
    use std::cell::Cell;
    thread_local! {
        static SLOTS: Cell<usize> = const { Cell::new(0) };
    }
    pub(in crate::scheduler) fn reset() {
        SLOTS.set(0);
    }
    pub(in crate::scheduler) fn slots() -> usize {
        SLOTS.get()
    }
    pub(super) fn slot() {
        SLOTS.set(SLOTS.get() + 1);
    }
}

#[cfg(test)]
mod tests;
