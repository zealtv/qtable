//! Command reception/holding and application on the playback thread.
use super::*;

impl Worker {
    pub(super) fn wait(
        &mut self,
        now: Instant,
    ) -> Result<Option<(Envelope, Instant)>, commands::Disconnected> {
        // A script's message starts no spin: it only caps the sleep, below.
        let next = self.next_spun();
        let next_send = next_send(&self.pending)
            .into_iter()
            .chain(self.oneshots.deadline())
            .min();
        // Clip deadlines spin for their last 6 ms, frames for their last 1 ms.
        let wait = next.as_ref().map_or(Duration::from_millis(7), |e| {
            e.at.saturating_duration_since(now)
        });
        let wait = self
            .oneshots
            .deadline()
            .map_or(wait, |at| wait.min(at.saturating_duration_since(now)));
        let next_frame = self.stages.deadline(&self.planner.project, &self.sender);
        let frame_wait = next_frame.map(|at| at.saturating_duration_since(now));
        // A stream's Device On deadline caps the wait as its packets' does.
        let stream_wait = self
            .streams
            .deadline()
            .into_iter()
            .chain(self.streams.turn_deadline())
            .chain(self.script_wake())
            .min()
            .map(|at| at.saturating_duration_since(now));
        // A Send All goes when nothing else does, or once it is overdue: then before another command is
        // taken, though never before one held already. It runs as of now, not of its arrival.
        let aside = |aside: &mut commands::aside::Aside, now| {
            let send_all = aside.next(now, next_send, next_frame);
            send_all.map(|envelope| (envelope, now))
        };
        if !self.held.holds()
            && self.aside.overdue(now)
            && let Some(send_all) = aside(&mut self.aside, now)
        {
            return Ok(Some(send_all));
        }
        let mut idle = false;
        let receive = || {
            let receive = || {
                if let Some(coarse) = wait::coarse(wait, frame_wait, stream_wait) {
                    match self.io.rx.recv_timeout(coarse) {
                        Ok(c) => Ok(Some((c, Instant::now()))),
                        Err(mpsc::RecvTimeoutError::Disconnected) => Err(commands::Disconnected),
                        Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
                    }
                } else {
                    match self.io.rx.try_recv() {
                        Ok(c) => Ok(Some((c, Instant::now()))),
                        Err(mpsc::TryRecvError::Disconnected) => Err(commands::Disconnected),
                        Err(mpsc::TryRecvError::Empty) => Ok(None),
                    }
                }
            };
            let received = receive()?;
            idle = received.is_none();
            Ok(received.and_then(|(envelope, d)| {
                let mut envelope = self.aside.sort(envelope)?;
                self.effective_floor
                    .admit(&mut envelope, d, &self.planner, &self.clock);
                Some((envelope, d))
            }))
        };
        let earlier_frame = |arrived| {
            self.stages
                .earlier_frame(&self.planner.project, &self.sender, arrived)
        };
        let command = self.held.next(next_send, earlier_frame, receive)?;
        if idle {
            return Ok(aside(&mut self.aside, Instant::now()));
        }
        Ok(command)
    }
    /// Press each row marked to fire on a stop, for the tracks that played as `moment` came and have
    /// stopped, at `at`. True when one of them wrote.
    pub(super) fn fire_stopped(&mut self, moment: Option<on_stop::Moment>, at: Instant) -> bool {
        let mut wrote = false;
        for (track, event) in self.on_stop.stopped(&self.planner, moment) {
            let io = commands::FireIo {
                tx: &mut self.io.tx,
                reaper: &self.io.reaper,
                oneshots: &mut self.oneshots,
                activity: &self.io.activity,
                // Nobody pressed it, so nothing else lights it.
                lights: Some(Instant::now()),
            };
            let playback = (&self.planner, &self.clock);
            wrote |= commands::fire((track, &event), at, playback, &mut self.stages, io);
        }
        wrote
    }

    pub(super) fn on_command(&mut self, envelope: Envelope, arrived: Instant) -> bool {
        #[cfg(feature = "dev-hooks")]
        let measure = matches!(
            envelope.command,
            SchedulerCommand::UpdateProject(_) | SchedulerCommand::UpdateValidatedProject(_)
        ) && self.diagnostics.measures_commands();
        #[cfg(feature = "dev-hooks")]
        let start = measure.then(|| (Instant::now(), marks::thread_cpu()));
        marks::mark_at("command.arrived", arrived);
        marks::mark("command.begin");
        self.late_sends.report(&mut self.io.tx);
        let effective = self.effective_floor.advance(&envelope, arrived);
        #[cfg(feature = "dev-hooks")]
        self.diagnostics
            .launch_admission(&mut self.io.tx, &envelope, arrived);
        let command = envelope.command;
        let values_only = commands::policy(&command) == commands::Policy::Values;
        let structural = matches!(
            command,
            SchedulerCommand::UpdateProject(_) | SchedulerCommand::UpdateValidatedProject(_)
        );
        if !values_only {
            self.pending.clear();
            self.backlogs.clear();
            self.quiet_until = None;
            self.plan_consumed = false;
            self.scripts_changed();
        }
        debug_assert!(
            !self.stages.holds_events(),
            "a command applied under a held bundle"
        );
        let sounding = (!values_only).then(|| self.planner.sounding_tracks());
        let moment = (!values_only)
            .then(|| {
                self.on_stop
                    .at_command(&self.planner, &self.clock, effective)
            })
            .flatten();
        #[cfg(feature = "dev-hooks")]
        let applied = Instant::now();
        let io = commands::Io {
            sender: &mut self.sender,
            tx: &mut self.io.tx,
            resolver: &self.io.resolver,
            reaper: &self.io.reaper,
            oneshots: &mut self.oneshots,
            streams: &mut self.streams,
            activity: &self.io.activity,
        };
        if !commands::apply(
            command,
            effective,
            &mut self.planner,
            &mut self.clock,
            &mut self.stages,
            io,
        ) {
            return false;
        }
        if structural {
            self.host_scripts();
        }
        self.fire_stopped(moment, effective);
        // The generator thread learns what the command changed: streams built, rebuilt or gone,
        // run clocks, values. Nothing while no generator device exists.
        self.generators.sync(
            &mut self.streams,
            &self.planner.project,
            self.stages.values(),
            structural,
            &self.io.reaper,
        );
        #[cfg(feature = "dev-hooks")]
        self.diagnostics
            .command_applied(&mut self.io.tx, arrived, applied);
        self.publisher.mark_commanded();
        if let Some(sounding) = sounding {
            silence::report(self.planner.silenced_since(sounding), &mut self.io.tx);
            self.late_sends.update_bound(&self.planner.project);
            self.carries.release(&self.planner);
        }
        // A knob's move too: the next early send starts from what stands now.
        self.carries.forget_rehearsals();
        if let Some(scripts) = &mut self.scripts {
            scripts.forget_rehearsals();
        }
        marks::mark("command.end");
        #[cfg(feature = "dev-hooks")]
        if let Some((started, cpu)) = start {
            let completed = Instant::now();
            let cpu = cpu
                .zip(marks::thread_cpu())
                .map(|(a, b)| b.saturating_sub(a));
            self.io.tx.send(SchedulerEvent::ProjectApplied {
                started,
                completed,
                cpu,
            });
        }
        true
    }
}
