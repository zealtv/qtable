//! One destination's frame planning, parameter selection, Budget and Refresh.
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use rosc::OscMessage;

use super::budget::{self, Candidate, StreamTicks, TokenBucket};
use super::cluster::{self, Chain, Release};
use super::frame::FrameGrid;
use super::send::{InFlight, Out, Phases, transmit};
use super::slot::{Run, Slot, Want};
use super::throughput::Counts;
use crate::model::{Destination, DeviceRef, OutputStage, ParameterRef, Track, TrackId};
use crate::scheduler::SchedulerEvent;
use crate::scheduler::delay;
use crate::scheduler::events::EventSink;
use crate::scheduler::marks;
use crate::scheduler::stage::{Mark, OWED_EVERY, Passage, SAID_A_FRAME};
use crate::sender::OscSender;
use crate::sent::MessageKind;
use crate::source::Source;

/// Round-robin keep-alive: over each interval every slot is offered once, a few per frame.
struct Refresh {
    seconds: f64,
    /// Slots owed a repeat, accrued from elapsed time and capped at one pass.
    owed: f64,
    accrued_to: Instant,
    cursor: usize,
}

pub(super) struct Stage {
    pub(super) output: TrackId,
    pub(super) values: std::sync::Arc<crate::scheduler::values::Values>,
    pub(super) destination: Destination,
    pub(super) grid: FrameGrid,
    /// In the order the project lists its parameters.
    pub(super) slots: Vec<(ParameterRef, Slot)>,
    /// Slot lookup for boundary jumps; rebuilt whenever controls are applied.
    pub(super) slot_index: HashMap<ParameterRef, usize>,
    last_frame: Option<Instant>,
    last_jump: Option<Instant>,
    pub(super) needs_plan: bool,
    /// The next grid frame any slot needs.
    frame_due: Option<Instant>,
    /// The next off-grid start send.
    start_due: Option<Instant>,
    pub(super) counts: Counts,
    pub(super) deferring: bool,
    pub(super) deferred_slots: HashSet<ParameterRef>,
    pub(super) published: Option<(Counts, bool)>,
    /// Messages per second, with its bucket; None while the Budget is Off.
    pub(super) budget: Option<(u32, TokenBucket)>,
    /// What the streams ask of that bucket.
    pub(super) stream_ticks: StreamTicks,
    pub(super) bundle: bool,
    refresh: Option<Refresh>,
    /// Hits due from the first instant on follow the start sends due up to the second: a setter
    /// line's write stamped later than its hit (`Values::write_instant`) is due that much later
    /// than the hit's own lines. It says nothing once the second instant has passed.
    behind: Option<(Instant, Instant)>,
    /// How many frames, from the oldest still sending, a due hit waits for: they go before other
    /// outputs' frames, and any built after them take their turn.
    awaited: usize,
    /// The processors this output's messages pass on their way out; None while no chain has one.
    pub(super) passage: Option<Passage>,
    /// Room for what comes out of the passage, kept between hits so that one allocates nothing.
    pub(super) passed: Vec<OscMessage>,
    /// Clip events due at `held_at`, waiting to leave as one bundle.
    pub(super) held: Vec<OscMessage>,
    /// The source behind each held message, in step with `held`.
    pub(super) held_sources: Vec<Option<Source>>,
    /// Which held messages a processor made of the same hit as the one before them (`bundle::pack`);
    /// false past its end, so it stays empty while none is.
    held_joined: Vec<bool>,
    pub(super) held_at: Option<Instant>,
    /// Diagnostics: the latest exact jump's slot lookup, until its send reports it.
    pub(super) jump_timing: Option<(Instant, Instant)>,
    /// Built frames whose packets haven't all left yet, oldest first.
    in_flight: VecDeque<InFlight>,
    /// A frame's last packet went since `take_completed` last looked (`turns::Backlogs`).
    pub(super) completed: bool,
    /// The last pass that held the due grid frame back for a cluster, until the frame goes.
    withheld: Option<Instant>,
    /// A pass held the grid frame back because the plan couldn't see far enough ahead.
    pub(super) replan: bool,
}

impl Stage {
    pub(super) fn new(
        output: TrackId,
        destination: Destination,
        anchor: Instant,
        rate: f64,
    ) -> Self {
        Self {
            output,
            values: Default::default(),
            destination,
            grid: FrameGrid::new(anchor, rate),
            slots: Vec::new(),
            slot_index: HashMap::new(),
            last_frame: None,
            last_jump: None,
            needs_plan: false,
            frame_due: None,
            start_due: None,
            counts: Counts::default(),
            deferring: false,
            deferred_slots: HashSet::new(),
            published: None,
            budget: None,
            stream_ticks: StreamTicks::default(),
            bundle: false,
            refresh: None,
            behind: None,
            awaited: 0,
            passage: None,
            passed: Vec::new(),
            held: Vec::new(),
            held_sources: Vec::new(),
            held_joined: Vec::new(),
            held_at: None,
            jump_timing: None,
            in_flight: VecDeque::new(),
            completed: false,
            withheld: None,
            replan: false,
        }
    }

    /// Whether a built frame still has packets to send.
    pub(super) fn sending(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// Whether a due hit waits for the frame being sent.
    pub(super) fn awaited(&self) -> bool {
        self.awaited > 0
    }

    /// The due instant of the oldest frame still sending.
    pub(super) fn sending_due(&self) -> Option<Instant> {
        self.in_flight.front().map(InFlight::due)
    }

    /// Drop frames that can no longer be sent (their output went away).
    pub(super) fn abandon(&mut self) {
        self.doubt();
        self.in_flight.clear();
        self.awaited = 0;
    }

    /// Send one packet of the oldest frame still sending, reporting the frame once it has all gone.
    pub(super) fn send_next(
        &mut self,
        sender: &mut OscSender,
        output: &Track,
        activity: &crate::activity::Activity,
        tx: &mut EventSink,
        diagnostics: bool,
        live_timing: bool,
    ) {
        let Some(frame) = self.in_flight.front_mut() else {
            return;
        };
        let whole = frame.send_next(
            sender,
            output,
            activity,
            tx,
            &mut self.counts,
            diagnostics,
            live_timing,
        );
        let failed = std::mem::take(&mut frame.failed);
        if whole {
            self.in_flight.pop_front();
            self.completed = true;
            self.awaited = self.awaited.saturating_sub(1);
        }
        if failed {
            self.doubt();
        }
    }

    /// Something that passed the processors here never left (`Passage::doubt`).
    pub(super) fn doubt(&mut self) {
        if let Some(passage) = &mut self.passage {
            passage.doubt();
        }
    }

    pub(super) fn due(&self) -> Option<Instant> {
        match (self.frame_due, self.start_due) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    pub(super) fn jump_due(&mut self, at: Instant) {
        self.start_due = Some(self.start_due.map_or(at, |due| due.min(at)));
    }

    /// A setter line of the hit at the musical instant `hit` wrote an argument of `parameter`,
    /// stamped `written`, at the hit or later.
    pub(super) fn write(&mut self, parameter: &ParameterRef, hit: Instant, written: Instant) {
        let Some(&index) = self.slot_index.get(parameter) else {
            // Muted, soloed away or unrouted: the write stands and nothing sends. Or it was a
            // path variable, which sends nothing itself: the strip's next sends resolve it.
            for (target, slot) in &mut self.slots {
                if target.track == parameter.track {
                    slot.forget_sample();
                }
            }
            return;
        };
        let (target, slot) = &mut self.slots[index];
        let delay_ms = slot.settings.delay_ms;
        let due = |at: Instant| delay::shift(at, delay_ms).map_or(at, |due| due.max(at));
        let eligible = due(written);
        if let Some(value) = self.values.sample(target, eligible, delay_ms)
            && slot.write(value, eligible, written)
        {
            self.jump_due(eligible);
            let lines = due(hit);
            if lines < eligible {
                self.behind = Some(match self.behind.filter(|(_, until)| *until >= lines) {
                    Some((from, until)) => (from.min(lines), until.max(eligible)),
                    None => (lines, eligible),
                });
            }
        }
    }

    /// The earliest start send a hit due at `hit` must follow, if one is still owed.
    pub(super) fn start_before(&self, hit: Instant) -> Option<Instant> {
        let behind = self.behind.filter(|(from, _)| *from <= hit);
        let until = behind.map_or(hit, |(_, until)| until.max(hit));
        self.start_due.filter(|due| *due <= until)
    }

    /// The last instant this stage sent for. None before its first frame.
    pub(super) fn sampled_to(&self) -> Option<Instant> {
        self.last_frame
            .map(|frame| self.last_jump.map_or(frame, |jump| frame.max(jump)))
    }

    /// Cache the deadlines; only edits, transport changes and frames move them.
    pub(super) fn plan(&mut self, runs: &[Run]) {
        let period = self.grid.period();
        let after = self.last_frame.map(|frame| frame + Duration::from_nanos(1));
        let (mut frame_due, mut start_due) = (None::<Instant>, None::<Instant>);
        for (target, slot) in &self.slots {
            // A slot the last jump asked has nothing to say until after it. The clock rounds
            // nanoseconds at exact beat boundaries: move past that tolerance, so that the slot is
            // not woken again on a frame. Any other slot has still to say what moved it since the
            // last frame, a ramp's end among it, however the jump fell.
            let jumped = self.last_jump.filter(|&at| slot.asked_since(at));
            let jumped = jumped.map(|at| at + Duration::from_nanos(10));
            if let Some(from) = after
                .max(jumped)
                .or(self.values.anchor())
                .map(|from| from.max(slot.reached))
                && let Some(at) = self.values.next_frame(target, from, slot.settings.delay_ms)
                && let Some(tick) = self.grid.tick_at_or_after(at)
            {
                frame_due = Some(frame_due.map_or(tick, |due| due.min(tick)));
            }
            slot.wants(period, runs, |want| match want {
                Want::At(at) => start_due = Some(start_due.map_or(at, |due| due.min(at))),
                Want::Frame { from, until } => {
                    let from = after.map_or(from, |after| from.max(after));
                    if let Some(tick) = self.grid.tick_at_or_after(from)
                        && until.is_none_or(|until| tick < until)
                    {
                        frame_due = Some(frame_due.map_or(tick, |due| due.min(tick)));
                    }
                }
            });
        }
        if let Some(refresh) = &self.refresh
            && !self.slots.is_empty()
        {
            let wait = (1.0 - refresh.owed).max(0.0) * refresh.seconds / self.slots.len() as f64;
            let due = refresh.accrued_to + Duration::from_secs_f64(wait);
            let from = after.map_or(due, |after| due.max(after));
            if let Some(tick) = self.grid.tick_at_or_after(from) {
                frame_due = Some(frame_due.map_or(tick, |due| due.min(tick)));
            }
        }
        self.frame_due = frame_due;
        self.plan_own();
        self.start_due = start_due;
        self.needs_plan = false;
    }

    /// Have a frame for what a processor says of its own, no later than that is due. A message that
    /// passes calls this for the copies to come of it, so it looks at no slot.
    pub(super) fn plan_own(&mut self) {
        let Some(due) = self.passage.as_ref().and_then(Passage::says_from) else {
            return;
        };
        let after = self.last_frame.map(|frame| frame + Duration::from_nanos(1));
        let from = after.map_or(due, |after| due.max(after));
        if let Some(tick) = self.grid.tick_at_or_after(from) {
            self.frame_due = Some(self.frame_due.map_or(tick, |due| due.min(tick)));
        }
    }

    /// Take the budget and refresh settings from the output's stage; unchanged ones keep their
    /// state, and a changed Budget or Frame Rate starts a full bucket.
    pub(super) fn configure(&mut self, settings: &OutputStage, now: Instant) {
        let rate = self.grid.rate();
        self.bundle = settings.bundle;
        self.budget = match (settings.budget(), self.budget.take()) {
            (Some(budget), Some((held, bucket)))
                if budget == held && rate == bucket.frame_rate() =>
            {
                Some((held, bucket))
            }
            (Some(budget), _) => Some((budget, TokenBucket::new(budget, rate, now))),
            (None, _) => None,
        };
        self.refresh = match (settings.refresh(), self.refresh.take()) {
            (Some(seconds), Some(refresh)) if refresh.seconds == seconds => Some(refresh),
            (Some(seconds), _) => Some(Refresh {
                seconds,
                owed: 0.0,
                accrued_to: now,
                cursor: 0,
            }),
            (None, _) => None,
        };
    }

    /// The slots a refresh step offers at `at`, as a start and a count, wrapping round the slots.
    fn refresh_step(&mut self, at: Instant) -> Option<(usize, usize)> {
        let len = self.slots.len();
        let refresh = self.refresh.as_mut()?;
        let elapsed = at.saturating_duration_since(refresh.accrued_to);
        refresh.accrued_to = refresh.accrued_to.max(at);
        if len == 0 {
            return None;
        }
        refresh.owed =
            (refresh.owed + len as f64 * elapsed.as_secs_f64() / refresh.seconds).min(len as f64);
        // The small allowance keeps a step that rounding left a hair short from waiting a frame.
        let count = ((refresh.owed + 1e-9).floor() as usize).min(len);
        if count == 0 {
            return None;
        }
        refresh.owed = (refresh.owed - count as f64).max(0.0);
        let start = refresh.cursor % len;
        refresh.cursor = (start + count) % len;
        Some((start, count))
    }

    /// Count a hit's own datagram of `bytes`; an inactive output's took none.
    pub(super) fn count_datagram(&mut self, bytes: usize) {
        if bytes > 0 {
            self.counts.messages += 1;
            self.counts.packets += 1;
            self.counts.bytes += bytes as u64;
        }
    }

    /// Hold one of a hit's messages, due at `at`, for its bundle, sending first what is held for
    /// another instant. The meter wants the source of every send, so every held message gets an
    /// entry, kept in step with `held`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hold(
        &mut self,
        (message, joined): (OscMessage, bool),
        source: Option<Source>,
        at: Instant,
        sender: &mut OscSender,
        output: &Track,
        tx: &mut EventSink,
        diagnostics: bool,
    ) {
        if self.held_at.is_some_and(|held| held != at) {
            self.flush(sender, output, tx, diagnostics);
        }
        self.held_at = Some(at);
        if joined {
            self.held_joined.resize(self.held.len(), false);
            self.held_joined.push(true);
        }
        self.held_sources.push(source);
        self.held.push(message);
    }

    /// Send the held events as bundles under the MTU rule. With `diagnostics`, each event reports
    /// `Sent` once, its lateness taken just before its own datagram's send call.
    pub(super) fn flush(
        &mut self,
        sender: &mut OscSender,
        output: &Track,
        tx: &mut EventSink,
        diagnostics: bool,
    ) {
        let messages = std::mem::take(&mut self.held);
        let mut sources = std::mem::take(&mut self.held_sources);
        let mut joined = std::mem::take(&mut self.held_joined);
        let held_at = self.held_at.take();
        let mut departures = Vec::new();
        marks::mark("flush.begin");
        let all_left = transmit(
            sender,
            output,
            tx,
            &mut self.counts,
            messages,
            (&sources, &joined),
            true,
            None,
            |_, before| {
                if diagnostics {
                    departures.push(before);
                }
            },
        );
        marks::mark("flush.end");
        if !all_left {
            self.doubt();
        }
        // Keep the list's room, so holding events allocates nothing once it has grown.
        sources.clear();
        self.held_sources = sources;
        joined.clear();
        self.held_joined = joined;
        if let Some(due) = held_at {
            for before in departures {
                tx.send(SchedulerEvent::Sent {
                    due,
                    lateness: before.saturating_duration_since(due),
                });
            }
        }
    }

    /// Whether this stage owes an ordinary frame for a tick before `before`. A dirty stage (after
    /// a frame under live timing) shows no deadline until planned, so it plans first when its grid
    /// has a tick after its last frame and before `before`.
    pub(super) fn earlier_frame(&mut self, runs: &[Run], before: Instant) -> bool {
        let unplanned = self.needs_plan
            && before
                .checked_sub(Duration::from_nanos(1))
                .and_then(|at| self.grid.latest_tick(at))
                .is_some_and(|tick| self.last_frame.is_none_or(|last| tick > last));
        if unplanned {
            self.plan(runs);
        }
        self.frame_due.is_some_and(|due| due < before)
    }

    /// The grid frame, if one is due and `cluster::release` lets it go before the remaining clip
    /// events in `chain`, then any start sends due off the grid; false if nothing was due yet.
    pub(super) fn dispatch(&mut self, runs: &[Run], out: &mut Out, chain: &Chain) -> bool {
        let period = self.grid.period();
        let frame_due = self.frame_due.filter(|&due| due <= out.now);
        // A frame for a tick at or after a waiting command's arrival goes after it, from the
        // state it leaves.
        let frame_due = frame_due.filter(|&due| chain.yield_from.is_none_or(|from| due < from));
        let frame_due = frame_due.filter(|&due| match cluster::release(due, period, chain) {
            Release::Go => true,
            held => {
                self.withheld = Some(out.now);
                self.replan |= held == Release::Replan;
                false
            }
        });
        // Start sends still win ties with clip events, so a parameter value precedes its launch.
        if frame_due.is_none() && !self.start_due.is_some_and(|due| due <= out.now) {
            return false;
        }
        let immediate = self.start_due.filter(|due| *due <= out.now);
        let jump = self.jump_timing.take();
        if let Some(at) = immediate {
            self.send_start(at, jump, runs, out);
        }
        // A late frame goes once, as the latest tick, without a burst of the missed ones.
        if let Some(due) = frame_due
            && let Some(tick) = self.grid.latest_tick(out.now)
        {
            if out.now.saturating_duration_since(due) > self.grid.period() {
                self.counts.frames_late += 1;
            }
            out.due = due;
            out.jump = None;
            // Only a pass since this tick held this frame back.
            out.withheld = self.withheld.take().filter(|&at| at >= due);
            self.last_frame = Some(tick);
            let refresh = self.refresh_step(tick);
            // A late immediate send already served this dispatch; do not burst a
            // redundant grid repeat behind it. Nor may a frame held back past a start send
            // follow it with the slot's value from its own, earlier tick, which would stand at
            // the receiver. Other slots still receive the frame.
            let after = tick + Duration::from_nanos(1);
            let served = immediate.map_or(after, |at| at.min(after));
            self.frame(tick, runs, out, (refresh, true), |slot| {
                !slot.sent_since(served)
            });
        }
        self.dispatched(runs, out.live_timing);
        true
    }

    /// Build the start sends a hit due at `hit` must follow, if any are owed: false once nothing
    /// is, and the hit may go. A caller that asks again until then ends, since a value sent, held
    /// back by Threshold or the Budget, or dropped with its device off is no start send any more.
    pub(super) fn start_ahead(&mut self, hit: Instant, runs: &[Run], out: &mut Out) -> bool {
        let Some(at) = self.start_before(hit) else {
            return false;
        };
        let jump = self.jump_timing.take();
        let built = self.send_start(at, jump, runs, out);
        self.dispatched(runs, out.live_timing);
        self.awaited = self.in_flight.len();
        built
    }

    /// The start sends due by `at`, off the grid; false if there were none.
    fn send_start(
        &mut self,
        at: Instant,
        jump: Option<(Instant, Instant)>,
        runs: &[Run],
        out: &mut Out,
    ) -> bool {
        if !self.slots.iter().any(|(_, slot)| slot.starts_by(at)) {
            return false;
        }
        out.due = at;
        out.jump = jump;
        self.frame(at, runs, out, (None, false), |slot| slot.starts_by(at));
        self.last_jump = Some(at);
        true
    }

    /// Something was built: find the next deadlines, all at once or (live) as the worker can.
    fn dispatched(&mut self, runs: &[Run], live_timing: bool) {
        if live_timing {
            self.frame_due = None;
            // Keep future off-grid starts visible while the full frame replan waits
            // for adjacent clip packets. They must still win their own ties.
            self.start_due = self
                .slots
                .iter()
                .filter_map(|(_, slot)| slot.next_start())
                .min();
            self.needs_plan = true;
        } else {
            self.plan(runs);
        }
    }

    /// One frame: transport start values go first and take tokens like events; changes then
    /// repeats follow in priority order while the Budget lasts. With `says_owed`, what processors
    /// owe comes last, for the tokens that are left.
    fn frame(
        &mut self,
        at: Instant,
        runs: &[Run],
        out: &mut Out,
        (refresh, says_owed): (Option<(usize, usize)>, bool),
        only: impl Fn(&Slot) -> bool,
    ) {
        let began = out.diagnostics.then(Instant::now);
        let (mut considered, mut sampled, mut merged) = (0, 0, 0);
        let period = self.grid.period();
        let len = self.slots.len();
        let mut forced = Vec::new();
        let mut candidates = Vec::new();
        let mut values = Vec::new();
        for (index, (target, slot)) in self.slots.iter_mut().enumerate() {
            if !only(slot) {
                continue;
            }
            considered += 1;
            // An exact jump sampled this slot at `at` just before its send.
            if !slot.sampled(at)
                && let Some(value) = self.values.sample(target, at, slot.settings.delay_ms)
            {
                sampled += 1;
                slot.sample(value, at);
            }
            let refreshed =
                refresh.is_some_and(|(start, count)| (index + len - start) % len < count);
            let mut outcome = slot.prepare(at, period, runs, refreshed, &self.values);
            // Device On, sampled at this send's beat: a device that is off then sends nothing,
            // and what it would have sent counts as gone, so turning it back on resends nothing
            // (decided 2026-12-10). Asked only of a slot that would send.
            let DeviceRef::Chain(device) = target.device;
            if outcome.pick.is_some()
                && !self
                    .values
                    .device_on(target.track, device, at, slot.settings.delay_ms)
            {
                slot.drop_value();
                outcome.pick = None;
            }
            self.counts.merged += outcome.merged;
            merged += outcome.merged;
            match outcome.pick {
                Some(pick) if pick.forced => forced.push((index, pick.value, pick.again)),
                Some(pick) => {
                    candidates.push(Candidate {
                        key: index,
                        class: pick.class,
                        accumulator: slot.accumulator,
                    });
                    values.push((index, pick.value, pick.again));
                }
                None => {
                    self.deferred_slots.remove(target);
                }
            }
        }
        let prepared = began.map(|_| Instant::now());
        if let Some((_, bucket)) = &mut self.budget {
            bucket.refill(at);
            for _ in &forced {
                bucket.event(at);
            }
        }
        let selection = budget::select(&mut candidates, self.budget.as_mut().map(|(_, b)| b));
        for (candidate, (index, ..)) in candidates.iter().zip(&values) {
            self.slots[*index].1.accumulator = candidate.accumulator;
        }
        for &index in &selection.deferred {
            self.deferred_slots
                .insert(self.slots[values[index].0].0.clone());
        }
        for &index in &selection.skipped {
            self.deferred_slots.remove(&self.slots[values[index].0].0);
        }
        self.counts.deferred += selection.deferred.len() as u64;
        self.counts.skipped += selection.skipped.len() as u64;
        let sending: Vec<_> = forced
            .into_iter()
            .chain(selection.chosen.iter().map(|&i| values[i].clone()))
            .collect();
        let mut sources = Vec::with_capacity(sending.len());
        let mut messages = Vec::with_capacity(sending.len());
        // For `bundle::pack`; empty until a processor makes several messages of one.
        let mut joined = Vec::new();
        let mut join = |before: usize, after: usize| {
            if after > before + 1 {
                joined.resize(before + 1, false);
                joined.resize(after, true);
            }
        };
        for (index, value, again) in sending {
            let (target, slot) = &mut self.slots[index];
            // Under a variable path, the address at this send's beat (resolved already unless
            // only a repeat sends).
            slot.route(at, &self.values);
            slot.sent_at(value.clone(), at);
            self.deferred_slots.remove(target);
            let source = slot.source.unwrap_or(Source::Output(out.output.id));
            let message = OscMessage {
                addr: slot.address_now().to_owned(),
                args: slot.arguments_now(&value),
            };
            match &mut self.passage {
                Some(passage) => {
                    let mark = Mark {
                        source,
                        kind: MessageKind::Parameter,
                        again,
                        ends: false,
                    };
                    let beat = delay::shift(at, -slot.settings.delay_ms).unwrap_or(at);
                    let before = messages.len();
                    let route = slot.routed();
                    passage.pass(
                        message,
                        mark,
                        route,
                        beat,
                        out.now,
                        &self.values,
                        &mut messages,
                    );
                    if let Some((_, bucket)) = &mut self.budget {
                        for _ in before + 1..messages.len() {
                            bucket.event(at);
                        }
                    }
                    join(before, messages.len());
                }
                None => messages.push(message),
            }
            // Everything a message became is its source's.
            sources.resize(messages.len(), source);
        }
        if says_owed && let Some(passage) = &mut self.passage {
            passage.begin_frame();
            // Under a Budget, the tokens that no stream's next tick will miss.
            let mut spare = match &mut self.budget {
                Some((_, bucket)) => self.stream_ticks.spare(bucket, at),
                None => f64::INFINITY,
            };
            // What is owed waits for the next frame's tokens once it finds none.
            let mut waits = false;
            for said in 1..=SAID_A_FRAME {
                let owes = !waits && passage.owes();
                let copy = if owes && said % OWED_EVERY == 0 {
                    None
                } else {
                    passage.take_copy(at, out.now, &self.values)
                };
                if copy.is_none() && !owes {
                    break;
                }
                if let Some((_, bucket)) = &mut self.budget
                    && (spare < 1.0 || !bucket.try_take(1, at))
                {
                    // A copy is a repeat, and a refused repeat is skipped.
                    match copy {
                        Some(_) => self.counts.skipped += 1,
                        None => waits = true,
                    }
                    continue;
                }
                spare -= 1.0;
                let before = messages.len();
                let said = match copy {
                    Some(copy) => passage.say(copy, at, out.now, &self.values, &mut messages),
                    None => passage.say_owed(at, out.now, &self.values, &mut messages),
                };
                let Some(source) = said else {
                    continue;
                };
                if let Some((_, bucket)) = &mut self.budget {
                    for _ in before + 1..messages.len() {
                        bucket.event(at);
                        spare -= 1.0;
                    }
                }
                join(before, messages.len());
                sources.resize(messages.len(), source);
            }
        }
        self.deferring = !self.deferred_slots.is_empty();
        let withheld = out.withheld.take();
        let phases = began.zip(prepared).map(|(began, prepared)| Phases {
            released: out.now,
            withheld,
            began,
            prepared,
            built: Instant::now(),
            slots: len,
            considered,
            sampled,
            merged,
        });
        if let Some(frame) = InFlight::new(
            out,
            &mut self.counts,
            messages,
            self.bundle,
            (&sources, &joined),
            phases,
        ) {
            self.in_flight.push_back(frame);
        } else {
            self.doubt();
        }
        if !out.resumable {
            while self.sending() {
                self.send_next(
                    out.sender,
                    out.output,
                    out.activity,
                    out.tx,
                    out.diagnostics,
                    out.live_timing,
                );
            }
        }
    }
}
