//! Due hits, exact jumps, lifecycle events and packet turns.
use super::*;
use crate::model::ParameterRef;
use crate::scheduler::carry::{self, Carries};
use crate::scheduler::references::{Refers, Unreads};
use crate::source::Source;

/// Where a clip hit goes and what it reports.
pub(super) struct Hit<'a> {
    pub(super) sender: &'a mut OscSender,
    pub(super) tx: &'a mut EventSink,
    pub(super) activity: &'a crate::activity::Activity,
    pub(super) report_gate: &'a mut ReportGate,
}

/// Send one due clip hit. An output deleted (or Main unset) since planning has nothing to send to,
/// and the caller passes no packet for a hit whose device is off at its beat (`hit_switched_on`);
/// it still consumes the event. The output stage reports it `Sent` (with diagnostics) when its
/// datagram goes. A line whose reference reads nothing at the hit's beat sends nothing and is noted
/// in `unread`, for the caller to report. Whether any line went to its output.
fn send_clip_hit(
    event: &DueEvent,
    output: TrackId,
    (packet, follows, refers): (Option<&OscPacket>, Option<&ParameterRef>, Option<&Refers>),
    device: Option<crate::model::DeviceId>,
    planner: &Planner,
    (stages, carries): (&mut output_stage::OutputStages, &Carries),
    (hit, unread): (Hit, &mut Unreads),
) -> bool {
    if matches!(refers, Some(Refers::Dangling(_))) {
        return false;
    }
    if let Some(OscPacket::Bundle(bundle)) = packet {
        let reads = match refers {
            Some(Refers::Block(reads)) => Some(reads),
            _ => None,
        };
        let mut went = false;
        for (index, packet) in bundle.content.iter().enumerate() {
            went |= send_clip_hit(
                event,
                output,
                (
                    Some(packet),
                    None,
                    reads.and_then(|r| r.get(index)).and_then(Option::as_ref),
                ),
                device,
                planner,
                (&mut *stages, carries),
                (
                    Hit {
                        sender: &mut *hit.sender,
                        tx: &mut *hit.tx,
                        activity: hit.activity,
                        report_gate: &mut *hit.report_gate,
                    },
                    unread,
                ),
            );
        }
        return went;
    }
    let Some(planned) = packet else {
        return false;
    };
    // A hit that takes a path variable from its Surface, and one whose message reads Surface values,
    // carry them as they stood when its line ran; one that read nothing sends nothing.
    let from = (&**stages.values(), carries);
    let rebuilt = match planner.sent_line(from, event, output, planned, (follows, refers)) {
        Ok(rebuilt) => rebuilt,
        Err(read) => {
            unread.push(read);
            return false;
        }
    };
    let packet = rebuilt.as_ref().unwrap_or(planned);
    let Some(output) = planner
        .project
        .destination(output)
        .filter(|o| o.destination().is_some())
    else {
        return false;
    };
    send_hit(
        event.at,
        || {
            planner
                .voices
                .iter()
                .find(|v| v.id == event.voice)
                .map(|v| Source::hit(v.track, v.clip, v.slot, device))
        },
        output,
        packet,
        stages,
        hit,
    );
    true
}

/// Whether a due hit's device is on at the hit's beat: Device On sampled as a parameter is, at
/// the send instant less the route's delay, so an envelope that switches the device applies
/// from its own beat on every output alike.
fn hit_switched_on(
    event: &DueEvent,
    output: TrackId,
    switch: Option<(TrackId, crate::model::DeviceId)>,
    planner: &Planner,
    stages: &output_stage::OutputStages,
) -> bool {
    switch.is_none_or(|(track, device)| {
        stages.values().device_on(
            track,
            device,
            event.at,
            planner.project.send_delay_ms(track, output),
        )
    })
}

/// The shared send-and-report path for planned clip hits, scripts' messages and queued manual hits. Eligibility
/// belongs to the caller; the output stage emits `Sent` only when the datagram actually goes. Whether the
/// output took it: not where its address isn't known yet, nor where a processor dropped it.
pub(super) fn send_hit(
    at: Instant,
    source: impl Fn() -> Option<Source>,
    output: &crate::model::Track,
    packet: &OscPacket,
    stages: &mut output_stage::OutputStages,
    hit: Hit,
) -> bool {
    marks::mark("hit.begin");
    let sent = stages.event(
        hit.sender,
        hit.tx,
        output,
        packet,
        at,
        Instant::now(),
        &source,
    );
    marks::mark("hit.end");
    let took = matches!(sent, Ok(Some(_)));
    match sent {
        // Unresolved outputs report at most once per interval.
        Err(e) => {
            if hit.sender.is_resolved(output) {
                hit.tx.send(SchedulerEvent::Error(e));
            } else if hit.report_gate.allow(output.id, Instant::now()) {
                hit.tx.send(SchedulerEvent::Error(unresolved_error(output)));
            }
        }
        Ok(Some(_)) => {
            hit.activity
                .record(output.id, source().and_then(|s| s.track()), Instant::now());
        }
        // A processor dropped it: nothing went to the output.
        Ok(None) => {}
    }
    took
}

impl Worker {
    /// Hand the user the reports of the lines planned to send nothing, each once per launch of
    /// its clip: they were built when the hit was planned, so this formats nothing.
    fn report_line_skips(&mut self, event: &DueEvent, refers: &Refers) {
        match refers {
            Refers::Dangling(skipped) => {
                // A block of one line shows as 0.
                if self.planner.note_skip(event, skipped.line.max(1)) {
                    self.io
                        .tx
                        .send(SchedulerEvent::SkippedSend(std::sync::Arc::clone(skipped)));
                }
            }
            Refers::Block(lines) => {
                for refers in lines.iter().flatten() {
                    self.report_line_skips(event, refers);
                }
            }
            Refers::Read(_) | Refers::Worked(_) => {}
        }
    }

    /// Say which lines of the hit read nothing at its beat, each once per launch of its clip. The
    /// words are made only then.
    fn report_unread(&mut self, event: &DueEvent, unreads: &Unreads) {
        for unread in unreads.iter() {
            if self.planner.note_skip(event, usize::from(unread.line) + 1)
                && let Some(skipped) = self.planner.unread_report(&self.clock, event, unread)
            {
                self.io
                    .tx
                    .send(SchedulerEvent::SkippedSend(std::sync::Arc::new(skipped)));
            }
        }
    }

    /// Whether the hit at `index` in `pending` waits for its output's controls
    /// (`OutputStages::start_ahead`).
    pub(super) fn follows_start(&mut self, index: usize) -> bool {
        match self.pending.get(index) {
            Some(DueEvent {
                at,
                action:
                    PlannedAction::Send { output, .. }
                    | PlannedAction::Script {
                        output: Some(output),
                        ..
                    },
                ..
            }) => self.start_ahead(*output, *at),
            _ => false,
        }
    }
    fn start_ahead(&mut self, output: TrackId, hit: Instant) -> bool {
        self.stages.start_ahead(
            &self.planner.project,
            &mut self.sender,
            &self.io.activity,
            &mut self.io.tx,
            (output, hit),
            Instant::now(),
        )
    }
    pub(super) fn dispatch_turn(&mut self, now: Instant) {
        // While a frame is part-way out, due hits on other outputs and exact jumps take turns
        // between its packets, respecting the voice/output/lifecycle barriers in turns::turn_index.
        // A hit whose output owes a control's message waits for it as for any frame of its
        // output's, so the turn is another output's hit's, or that message's.
        let index = loop {
            let index =
                turns::turn_index(&self.pending, now, |output| self.stages.sending_to(output));
            if !index.is_some_and(|index| self.follows_start(index)) {
                break index;
            }
        };
        let event = index.and_then(|index| self.pending.remove(index));
        match event {
            Some(event) => {
                marks::mark("turn.event");
                self.dispatch_clip(event, false);
            }
            None => {
                marks::mark("turn.packet");
                self.stages.send_next(
                    &self.planner.project,
                    &mut self.sender,
                    &self.io.activity,
                    &mut self.io.tx,
                );
            }
        }
        self.stages.flush_events(
            &self.planner.project,
            &mut self.sender,
            &mut self.io.tx,
            next_send(&self.pending),
        );
    }
    pub(super) fn dispatch_frames(&mut self, event: Option<&DueEvent>) -> bool {
        // A removed event has already passed the stale-send gate. Otherwise inspect the front
        // in place, without cloning its fields or removing it from the cluster's remaining chain.
        let event = event.or_else(|| {
            self.pending.front().filter(|event| {
                event.at <= Instant::now()
                    && matches!(event.action, PlannedAction::Automate { .. })
                    && !self
                        .late_sends
                        .is_stale(Instant::now().saturating_duration_since(event.at))
            })
        });
        let mut jump_applied = false;
        if let Some(DueEvent {
            at,
            action: PlannedAction::Automate { output, fields },
            ..
        }) = event
        {
            self.stages.jump(*output, fields, *at);
            jump_applied = true;
        }
        // Start sends and exact jumps win ties; ordinary grid frames wait for the bounded cluster.
        marks::span("dispatch.begin", "dispatch.end", HOUSEKEEPING, || {
            self.stages.dispatch(
                &self.planner.project,
                &mut self.sender,
                &self.io.activity,
                &mut self.io.tx,
                &chain(
                    &self.pending,
                    &self.oneshots,
                    self.horizon,
                    Instant::now(),
                    &self.held,
                ),
            )
        });
        jump_applied
    }
    pub(super) fn dispatch_oneshot(&mut self) -> bool {
        // It goes before a script's message, which stands aside for it.
        let (now, clip_at) = (Instant::now(), self.next_spun().map(|e| e.at));
        let Some((output, at)) = self
            .oneshots
            .due(now, clip_at)
            .map(|shot| (shot.output, shot.at))
        else {
            return false;
        };
        if self.start_ahead(output, at) {
            return true;
        }
        if let Some(shot) = self.oneshots.pop_due(now, clip_at) {
            if self.planner.project.track_sends(shot.track)
                && self
                    .planner
                    .project
                    .event(shot.track, &shot.event)
                    .is_some()
                && self.stages.values().device_on(
                    shot.track,
                    shot.event.device,
                    shot.at,
                    self.planner.project.send_delay_ms(shot.track, shot.output),
                )
                && let Some(output) = self
                    .planner
                    .project
                    .destination(shot.output)
                    .filter(|o| o.accepts_sends())
            {
                send_hit(
                    shot.at,
                    || Some(Source::control(shot.track, &shot.event)),
                    output,
                    &shot.packet,
                    &mut self.stages,
                    Hit {
                        sender: &mut self.sender,
                        tx: &mut self.io.tx,
                        activity: &self.io.activity,
                        report_gate: &mut self.report_gate,
                    },
                );
            }
            return true;
        }
        false
    }
    /// Hand the meters the late drops the planner noted since the last call, by output and
    /// track. Empty almost always, then nothing happens.
    pub(super) fn flush_late_drops(&mut self) {
        for drop in self.planner.drain_late_drops() {
            self.sender
                .record_dropped(drop.output, Some(drop.track), drop.count);
        }
    }
    pub(super) fn dispatch_clip(&mut self, event: DueEvent, jump_applied: bool) {
        match &event.action {
            PlannedAction::Automate { .. } => {
                let lateness = Instant::now().saturating_duration_since(event.at);
                if self
                    .late_sends
                    .discard(&mut self.planner, &event, lateness, true)
                {
                    self.flush_late_drops();
                    return;
                }
                // The deadline may have crossed after the earlier check,
                // while dispatching an output frame. Never consume an exact
                // jump without first applying and sending it.
                if !jump_applied {
                    self.dispatch_frames(Some(&event));
                }
            }
            PlannedAction::Send {
                output,
                packet,
                follows,
                switch,
                refers,
                rehearsed,
            } => {
                if let Some(refers) = refers {
                    self.report_line_skips(&event, refers);
                }
                let lateness = Instant::now().saturating_duration_since(event.at);
                let on = hit_switched_on(&event, *output, *switch, &self.planner, &self.stages);
                let sends = packet.is_some() && on;
                if self
                    .late_sends
                    .discard(&mut self.planner, &event, lateness, sends)
                {
                    self.flush_late_drops();
                    return;
                }
                self.backlogs.served(*output);
                if *rehearsed && sends {
                    let (planner, carries) = (&self.planner, &mut self.carries);
                    let values = self.stages.values();
                    let copy = carry::rehearse(planner, &self.clock, values, carries, &event);
                    if let Some(copy) = copy {
                        self.io.reaper.retire(copy);
                    }
                }
                let mut unread = Unreads::default();
                let went = send_clip_hit(
                    &event,
                    *output,
                    (
                        packet.as_ref().filter(|_| on),
                        follows.as_ref(),
                        refers.as_ref(),
                    ),
                    // The device whose Device On gates the hit is the one that plays it.
                    switch.map(|(_, device)| device),
                    &self.planner,
                    (&mut self.stages, &self.carries),
                    (
                        Hit {
                            sender: &mut self.sender,
                            tx: &mut self.io.tx,
                            activity: &self.io.activity,
                            report_gate: &mut self.report_gate,
                        },
                        &mut unread,
                    ),
                );
                let skipped = !unread.is_empty() || refers.as_ref().is_some_and(Refers::dangles);
                if on
                    && (went || skipped)
                    && let Some(row) = switch.and_then(|on| self.planner.fired_row(&event, on))
                {
                    let now = Some(Instant::now());
                    self.io.activity.row_fired(row, now, !went);
                }
                self.report_unread(&event, &unread);
            }
            PlannedAction::Run { hits } => self.run_setters(&event, hits),
            PlannedAction::Script { output, ramp } => self.play_script(&event, (*output, *ramp)),
            PlannedAction::TrackSilent(_)
            | PlannedAction::StopTrack(_)
            | PlannedAction::RetireVoice
            | PlannedAction::Follow { .. }
            | PlannedAction::SceneFollow { .. } => {}
        }
        if matches!(
            event.action,
            PlannedAction::Send { .. }
                | PlannedAction::Automate { .. }
                | PlannedAction::Run { .. }
                | PlannedAction::Script { .. }
        ) {
            self.consume(&event);
        } else {
            let moment = self.on_stop.at_event(&self.planner, &event);
            let adopted = self.consume(&event);
            marks::mark(match event.action {
                PlannedAction::TrackSilent(_) => "consumed.silent",
                PlannedAction::StopTrack(_) => "consumed.stop",
                PlannedAction::RetireVoice => "consumed.retire",
                PlannedAction::Follow { .. } => "consumed.follow",
                PlannedAction::SceneFollow { .. } => "consumed.scene_follow",
                PlannedAction::Send { .. }
                | PlannedAction::Automate { .. }
                | PlannedAction::Run { .. }
                | PlannedAction::Script { .. } => "consumed.send",
            });
            self.carries.release(&self.planner);
            if adopted {
                self.scripts_changed();
            }
            // Most lifecycle events (a track going silent, a cut-off voice
            // retiring) change no driver still live; re-syncing for them cost
            // ~2 ms each with 256 driven fields (the launch timing investigation).
            // A scene follow action that changed the tempo or signature moves every
            // envelope's beats from its instant on, so it always syncs.
            let at = self.effective_floor.sync_at(&event);
            if adopted
                || self
                    .stages
                    .automation_changes(&self.planner, &self.clock, at)
            {
                self.sync_automation(at);
            }
            // After the sync, so a row reads and writes the values as the stop left them.
            if self.fire_stopped(moment, event.at) {
                self.carries.forget_rehearsals();
                if let Some(scripts) = &mut self.scripts {
                    scripts.forget_rehearsals();
                }
                self.generators
                    .publish(self.stages.values(), &self.io.reaper);
            }
            self.publisher.mark_dirty();
        }
    }

    /// Rebuild automation's drivers against the clock and project as they stand at `at`, and
    /// hand the generators the new values. Device On changes due by `at` apply first, by the
    /// automation they were due under; then every stream samples its Device On again at `at`, a
    /// beat (decided 2026-12-11). The generator thread hears any run clock that moved, as after
    /// a command.
    pub(super) fn sync_automation(&mut self, at: Instant) {
        let turned = self.streams.turn(self.stages.values(), at);
        self.io
            .reaper
            .retire(self.stages.sync_automation(&self.planner, &self.clock, at));
        let resampled = self.streams.resample(self.stages.values(), at);
        if turned || resampled {
            self.sync_generators();
        } else {
            self.generators
                .publish(self.stages.values(), &self.io.reaper);
        }
    }

    /// Tell the generator thread what changed outside a command: run clocks a beat moved, and the
    /// values.
    pub(super) fn sync_generators(&mut self) {
        self.generators.sync(
            &mut self.streams,
            &self.planner.project,
            self.stages.values(),
            false,
            &self.io.reaper,
        );
    }

    /// Consume `event`; true when it launched a scene whose tempo or signature change the clock
    /// has now taken on.
    pub(super) fn consume(&mut self, event: &DueEvent) -> bool {
        let (silent, error) = self.planner.consume_with_error(event);
        // A scene follow action's launch hands its tempo and signature change to the clock.
        let adopted = self.planner.adopt_transport_change(&mut self.clock);
        silence::report(silent, &mut self.io.tx);
        if let Some(error) = error {
            self.io.tx.send(SchedulerEvent::Error(error));
        }
        adopted
    }
}
