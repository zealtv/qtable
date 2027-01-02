//! Plan visibility, publication, and the ordered playback pass.
use super::*;

/// Whether a pass plans: after a grid frame was held back for want of visibility, or once
/// `pending` has emptied, except that while a frame or stream packet is in flight a plan already
/// known to be empty isn't repeated before its horizon (`quiet_until`): nothing is due before it
/// unless a command has come since, and a command clears it. An empty plan before every frame
/// packet cost ~40 us each in paired timing runs; stream packets were brought under the same guard
/// on 2026-12-03, before a 64-message tick could pay it 64 times.
pub(in crate::scheduler) fn plans(
    visibility: bool,
    pending_empty: bool,
    in_flight: bool,
    quiet_until: Option<Instant>,
    now: Instant,
) -> bool {
    visibility || pending_empty && (!in_flight || quiet_until.is_none_or(|until| now >= until))
}

/// Whether stream work may go at `now`: no frame is part-way out, and nothing else falls due
/// within `STREAM_CLEARANCE`: `next_due` is the earliest planned action of any kind
/// (sends, follow actions, track stops, lifecycle) or manual hit, `frame` the next frame.
pub(in crate::scheduler) fn stream_clear(
    sending: bool,
    next_due: Option<Instant>,
    frame: Option<Instant>,
    now: Instant,
) -> bool {
    let clear_until = now + streams::STREAM_CLEARANCE;
    !sending
        && next_due
            .into_iter()
            .chain(frame)
            .all(|due| due > clear_until)
}

/// The earliest overdue planned action in `pending` (in time order) that may sync automation at
/// its beat: anything but a send, a script's or a run (a clip launching or stopping on its boundary, a follow action).
/// Streams stamp nothing due at or after it until it has gone, since it may turn a Device On off
/// there (decided 2026-12-11).
pub(in crate::scheduler) fn held_beat(
    pending: &VecDeque<DueEvent>,
    now: Instant,
) -> Option<Instant> {
    pending
        .iter()
        .take_while(|event| event.at <= now)
        .find(|event| {
            !matches!(
                event.action,
                PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. }
                    | PlannedAction::Script { .. }
            )
        })
        .map(|event| event.at)
}

/// Whether stream housekeeping runs this pass: on a quiet one (no send due within a millisecond),
/// or, once overdue while streams exist, on a pass that is clear for a stream packet (`clear`,
/// asked only then). Forced regardless, it could take its few µs just before a clip event.
pub(in crate::scheduler) fn housekeeps(
    send_due: bool,
    overdue: bool,
    clear: impl FnOnce() -> bool,
) -> bool {
    !send_due || overdue && clear()
}

impl Worker {
    pub(super) fn run(mut self) {
        loop {
            marks::pass(GAP);
            let now = Instant::now();
            self.open_pass(now);
            if self.stages.sending() {
                self.dispatch_turn(now);
                continue;
            }
            self.publish(now);
            match self.wait(now) {
                Ok(Some((command, arrived))) => {
                    if !self.on_command(command, arrived) {
                        break;
                    }
                    continue;
                }
                Ok(None) => {}
                Err(commands::Disconnected) => break,
            }
            let jump_applied = self.dispatch_frames(None);
            if self.stages.sending() {
                // Consume the queued jump so another output's hit can go between its packets.
                if jump_applied && let Some(event) = self.pending.pop_front() {
                    self.consume(&event);
                }
                continue;
            }
            if self.dispatch_oneshot() {
                continue;
            }
            if let Some(event) = self.pending.front()
                && Instant::now() >= event.at
            {
                let index = self
                    .backlogs
                    .index(&self.pending, Instant::now())
                    .unwrap_or(0);
                let Some(index) = self.script_turn(index, Instant::now()) else {
                    std::hint::spin_loop();
                    continue;
                };
                // It may have fallen due since the look at the frames above.
                if self.follows_start(index) {
                    continue;
                }
                if let Some(event) = self.pending.remove(index) {
                    self.dispatch_clip(event, jump_applied);
                }
                continue;
            }
            // Last in line: one stream packet, only while nothing else is due soon.
            if self.dispatch_stream() {
                continue;
            }
            if !self.pending.is_empty() {
                std::hint::spin_loop();
            }
        }
        // Every stream goes: the generator thread sends each one's farewell as its last block,
        // and the scheduler sends their Ends through the routes as they stood, then the thread
        // ends (or, hung in a generator, is left behind after a bounded wait).
        self.streams.depart_all(Instant::now());
        let streams = &mut self.streams;
        self.generators.shutdown(|| streams.receive(Instant::now()));
        self.streams.finish(
            &self.planner.project,
            &mut self.stages,
            &mut self.sender,
            &self.io.activity,
            &mut self.io.tx,
            &self.io.reaper,
        );
        self.generators.join();
    }

    /// Send one packet of due stream work, if no frame is part-way out and nothing else falls due
    /// within `STREAM_CLEARANCE`. With no stream work due it looks at nothing else, so a spin pass
    /// without streams costs one empty check.
    fn dispatch_stream(&mut self) -> bool {
        let Some(due) = self.streams.deadline() else {
            return false;
        };
        let now = Instant::now();
        if due > now || !self.stream_clear(now) {
            return false;
        }
        let sent = self.streams.dispatch(
            now,
            &self.planner.project,
            &mut self.stages,
            &mut self.sender,
            &self.io.activity,
            &mut self.io.tx,
        );
        if let Some(output) = self.streams.unresolved.take()
            && let Some(output) = self.planner.project.destination(output)
            && self.report_gate.allow(output.id, now)
        {
            self.io
                .tx
                .send(SchedulerEvent::Error(unresolved_error(output)));
        }
        sent
    }

    /// The start of a pass at `now`: the plan is refilled, Device On changes due by now apply, and
    /// streams stamp what has fallen due.
    ///
    /// Planning comes first, so the held beat reads the plan this pass will act on: a boundary
    /// that only enters the plan on a late pass holds the turns and the stamping as one already
    /// there does. The turns stop at that beat: a clip launching or stopping there (a follow
    /// action, say) re-syncs automation, and a lane that is off from there turns the device off at
    /// the beat, so a change of the lane it replaces, due after the beat, must wait for it
    /// (decided 2026-12-20; a late pass used to apply it first and stamp blocks after the beat).
    pub(super) fn open_pass(&mut self, now: Instant) {
        self.receive_scripts(now);
        self.plan(now);
        let held = self.held_beat(now);
        if self.streams.turn(self.stages.values(), held.unwrap_or(now)) {
            self.sync_generators();
        }
        self.streams.receive_until(now, held);
    }

    /// `held_beat` of the pending plan, while any stream is live.
    fn held_beat(&self, now: Instant) -> Option<Instant> {
        if !self.streams.any_live() {
            return None;
        }
        held_beat(&self.pending, now)
    }

    /// Whether stream work may go at `now` (`stream_clear`, from the worker's own state).
    fn stream_clear(&self, now: Instant) -> bool {
        // `pending` is in time order: its front is the next planned action of any kind.
        let next_due = self
            .pending
            .front()
            .map(|event| event.at)
            .into_iter()
            .chain(self.oneshots.deadline())
            .min();
        let frame = self.stages.deadline(&self.planner.project, &self.sender);
        stream_clear(self.stages.sending(), next_due, frame, now)
    }

    pub(super) fn plan(&mut self, now: Instant) {
        // A scene's tempo or signature change that has come due becomes the clock's own.
        if self.planner.settle(&mut self.clock, now) {
            self.publisher.mark_dirty();
        }
        // A frame that completed since the last pass was its output's turn; the hits
        // due behind it are its backlog.
        for output in self.stages.take_completed() {
            self.backlogs.completed(output, now, &self.pending);
        }
        self.backlogs.close_drained(&self.pending);
        // A grid frame waits for a cluster, but `pending` can outlive its plan's
        // horizon (it refills only once empty), so an empty chain proves nothing
        // beyond it. Plan again now, replacing `pending`: a plan returns every
        // unconsumed event up to its new horizon.
        let visibility = self.stages.take_replan();
        // While a frame is part-way out, don't repeat a plan already known to be empty:
        // nothing is due before its horizon unless a command has come since. An empty
        // plan before every remaining packet cost ~40 us each (cross-output scheduling,
        // pair-v2).
        let in_flight = self.stages.sending() || self.streams.ready(now);
        if self.scripts_want_plan(in_flight, now)
            || plans(
                visibility,
                self.pending.is_empty(),
                in_flight,
                self.quiet_until,
                now,
            )
        {
            // A held bundle can't gain a member from this plan: every event the last
            // plan found has gone, and so has any at the bundle's instant. Send it now
            // rather than after planning (an empty plan and replan delayed it ~85 us,
            // a full plan ~100 us; bundle send timing validation-v1). After a command
            // the replan may find events due at that instant, so the bundle waits for
            // it, as does a bundle a manual hit due at its instant can still join.
            // Events still pending may yet join a held bundle.
            if self.plan_consumed && self.pending.is_empty() {
                self.stages.flush_events(
                    &self.planner.project,
                    &mut self.sender,
                    &mut self.io.tx,
                    self.oneshots.deadline(),
                );
            }
            self.plan_consumed = true;
            self.late_sends
                .skip_stale(&mut self.planner, &self.clock, now, self.stages.values());
            self.flush_late_drops();
            let unplanned = marks::len();
            marks::mark(if visibility {
                "plan.visibility"
            } else {
                "plan.begin"
            });
            let (planned, until) = self.planner.plan_until(&self.clock, now);
            self.pending = planned.into();
            self.horizon = until;
            if let Some(scripts) = &mut self.scripts {
                scripts.planned();
            }
            self.quiet_until = self
                .pending
                .is_empty()
                .then(|| now + self.planner.lookahead);
            if self.pending.is_empty() {
                // A slow empty plan is kept under its own label.
                if now.elapsed() >= HOUSEKEEPING {
                    marks::mark("plan.empty");
                } else {
                    marks::truncate(unplanned);
                }
            } else {
                marks::mark("plan.end");
            }
        }
    }
    pub(super) fn publish(&mut self, now: Instant) {
        marks::span("publish.begin", "publish.end", HOUSEKEEPING, || {
            self.stages.publish(
                &self.io.throughput,
                &self.planner.project,
                &mut self.io.tx,
                now,
            )
        });
        let next_send = next_send(&self.pending)
            .into_iter()
            .chain(self.oneshots.deadline())
            .min();
        let send_due = next_send.is_some_and(|due| due <= now + Duration::from_millis(1));
        // Housekeeping that can wait gives way to a send about to fall due.
        marks::span("meter.begin", "meter.end", HOUSEKEEPING, || {
            self.sender.publish_meter(now, send_due)
        });
        if !send_due {
            marks::span("replan.begin", "replan.end", HOUSEKEEPING, || {
                self.stages.replan_dirty()
            });
            #[cfg(feature = "dev-hooks")]
            self.diagnostics.drain_marks(&mut self.io.tx);
        }
        // Stream housekeeping waits for a quiet pass too, but no longer than `HOUSEKEEP_EVERY`
        // while streams exist, and then only while nothing falls due within `STREAM_CLEARANCE`;
        // with no stream, only quiet passes run it, as before.
        if housekeeps(send_due, self.streams.housekeeping_overdue(now), || {
            self.stream_clear(now)
        }) {
            marks::span("streams.begin", "streams.end", HOUSEKEEPING, || {
                self.streams.housekeep(
                    now,
                    &self.planner.project,
                    &mut self.sender,
                    &mut self.io.tx,
                    &self.io.reaper,
                )
            });
        }
        if now.saturating_duration_since(self.automation_published) >= Duration::from_millis(33)
            && !send_due
        {
            let state = match self.io.snapshot.try_lock() {
                Ok(state) => Some(state),
                Err(std::sync::TryLockError::Poisoned(error)) => Some(error.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => None,
            };
            if let Some(mut state) = state {
                (state.automation, state.modulated, state.waves) =
                    marks::span("automation.begin", "automation.end", HOUSEKEEPING, || {
                        let stages = &self.stages;
                        (
                            stages.automation_values(now),
                            stages.modulated_values(now),
                            stages.wave_places(now),
                        )
                    });
                state.automation_at = Some(now);
                if self.streams.any_live() || !state.generators.is_empty() {
                    state.generators = self.streams.status();
                }
                self.automation_published = now;
            }
        }
        if !send_due {
            self.ask_scripts(now);
        }
        let next = self.pending.front();
        // What a full control queue refused goes on a quiet pass.
        if !send_due && self.generators.owed() {
            self.generators.flush();
        }
        // Bundled events leave once no event is due at their instant any more.
        self.stages.flush_events(
            &self.planner.project,
            &mut self.sender,
            &mut self.io.tx,
            next_send,
        );
        marks::span("retry.begin", "retry.end", HOUSEKEEPING, || {
            self.publisher.retry(
                &self.io.snapshot,
                &self.planner,
                &self.clock,
                now,
                next.map(|event| event.at),
            )
        });
        if next.is_none_or(|event| {
            event.at > now
                || (matches!(
                    event.action,
                    PlannedAction::Send { .. }
                        | PlannedAction::Automate { .. }
                        | PlannedAction::Script { .. }
                ) && !self
                    .late_sends
                    .is_stale(now.saturating_duration_since(event.at)))
        }) {
            marks::span("report.begin", "report.end", HOUSEKEEPING, || {
                self.late_sends.report(&mut self.io.tx)
            });
        }
    }
}

#[cfg(test)]
mod held_beat_tests {
    use super::*;

    fn event(at: Instant, action: PlannedAction) -> DueEvent {
        DueEvent {
            at,
            action,
            voice: 0,
            cursor: 0,
        }
    }

    fn send() -> PlannedAction {
        PlannedAction::Send {
            output: TrackId(2),
            packet: None,
            switch: None,
            follows: None,
            refers: None,
            rehearsed: false,
        }
    }

    /// A pass holds stream stamping back at the first overdue boundary, past any overdue send or run;
    /// one not yet due, or overdue sends alone, hold nothing back.
    #[test]
    fn streams_wait_for_the_first_overdue_boundary_only() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let pending: VecDeque<_> = [
            event(t0, send()),
            event(t0 + ms(1), PlannedAction::Run { hits: [].into() }),
            event(t0 + ms(5), PlannedAction::TrackSilent(TrackId(1))),
            event(t0 + ms(7), PlannedAction::StopTrack(TrackId(1))),
        ]
        .into();
        assert_eq!(held_beat(&pending, t0 + ms(4)), None);
        assert_eq!(held_beat(&pending, t0 + ms(5)), Some(t0 + ms(5)));
        assert_eq!(held_beat(&pending, t0 + ms(9)), Some(t0 + ms(5)));
        assert_eq!(held_beat(&VecDeque::new(), t0), None);
    }
}
