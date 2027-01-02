//! The worker's part of playing the clips' scripts: when it asks, when it sleeps and plans for their
//! messages, and how it keeps them off a hit. With no script, each of these is one look at an `Option`.
use super::*;

/// How long before a script's message is due the worker stops sleeping and polls.
const NEAR: Duration = Duration::from_micros(100);
/// A plan that holds nothing but scripts' messages hides what comes after it. Made again this long before
/// it runs out, it leaves a hit its whole spin.
const BLIND: Duration = Duration::from_millis(7);
/// The longest a message stands aside for a frame or a hand's hit that should have gone by now, so that
/// nothing that holds one of those back can hold the scripts.
const ASIDE: Duration = Duration::from_millis(5);

fn is_script(event: &DueEvent) -> bool {
    matches!(event.action, PlannedAction::Script { .. })
}

impl Worker {
    /// Take the scripts' thread once the set has a script. It was started as the script was read, or is
    /// here, for a project that came to this thread unread.
    pub(super) fn host_scripts(&mut self) {
        if self.scripts.is_some() || self.planner.programs.is_empty() {
            return;
        }
        let left = self.scripts_slot.lock().unwrap_or_else(|e| e.into_inner());
        let left = { left }.take();
        match left.map_or_else(super::super::scripts::Scripts::spawn, Ok) {
            Ok(scripts) => self.scripts = Some(scripts),
            Err(error) => self.io.tx.send(SchedulerEvent::Error(error)),
        }
    }

    pub(super) fn receive_scripts(&mut self, now: Instant) {
        let Some(scripts) = &mut self.scripts else {
            return;
        };
        let reach = (!self.pending.is_empty()).then_some(self.horizon);
        if scripts.receive(&mut self.planner, &self.clock, now, reach) {
            // A plan known to be empty may not be any more.
            self.quiet_until = None;
        }
    }

    /// Ask for what the scripts play next, and hand on what they have to say. On a pass with no hit due
    /// within a millisecond.
    pub(super) fn ask_scripts(&mut self, now: Instant) {
        let Some(scripts) = &mut self.scripts else {
            return;
        };
        let values = self.stages.values();
        let replaced = scripts.ask(&mut self.planner, &self.clock, values, now);
        if let Some(replaced) = replaced {
            self.io.reaper.retire(replaced);
        }
        for replaced in self.planner.scripts_unheld() {
            self.io.reaper.retire(replaced);
        }
        for note in scripts.notes() {
            self.io.tx.send(SchedulerEvent::Script(note));
        }
        for (clip, text) in self.planner.scripts_begun() {
            self.io.tx.send(SchedulerEvent::ScriptBegan { clip, text });
        }
    }

    /// The clock or the voices have changed.
    pub(super) fn scripts_changed(&mut self) {
        if let Some(scripts) = &mut self.scripts {
            scripts.changed();
        }
    }

    /// Whether the scripts need a plan that nothing else asks for: an answer brought a message inside the
    /// plan in hand, or that plan holds only their messages and is about to run out. It waits for a pass
    /// with no hit due within a millisecond.
    pub(super) fn scripts_want_plan(&self, in_flight: bool, now: Instant) -> bool {
        let Some(scripts) = &self.scripts else {
            return false;
        };
        let blind = || {
            !in_flight
                && !self.pending.is_empty()
                && self.next_spun().is_none()
                && self.horizon <= now + BLIND
        };
        (scripts.wants_plan() || blind()) && !self.hit_due(now)
    }

    /// Whether a hit, by a clip or by hand, falls due within a millisecond. A script's own messages don't
    /// count: a busy one would never leave a quiet pass.
    fn hit_due(&self, now: Instant) -> bool {
        next_send(&self.pending)
            .into_iter()
            .chain(self.oneshots.deadline())
            .any(|due| due <= now + Duration::from_millis(1))
    }

    /// The next event that is worth the long spin: any but a script's message.
    pub(super) fn next_spun(&self) -> Option<&DueEvent> {
        if self.scripts.is_none() {
            return self.pending.front();
        }
        self.pending.iter().find(|event| !is_script(event))
    }

    /// When to stop sleeping for a script's next message, and poll.
    pub(super) fn script_wake(&self) -> Option<Instant> {
        self.scripts.as_ref()?;
        let next = self.pending.iter().find(|event| is_script(event))?;
        next.at.checked_sub(NEAR)
    }

    /// Which pending event goes where the one at `index` would: a script's message stands aside while a
    /// hit, a jump or a frame falls due within `STREAM_CLEARANCE`. None: nothing goes yet. It doesn't
    /// stand aside past something that starts or stops a clip, which it may not outlive.
    pub(super) fn script_turn(&self, index: usize, now: Instant) -> Option<usize> {
        if self.scripts.is_none() {
            return Some(index);
        }
        let Some(message) = self.pending.get(index).filter(|event| is_script(event)) else {
            return Some(index);
        };
        let clear_until = now + streams::STREAM_CLEARANCE;
        let mut later = self.pending.iter().enumerate().skip(index);
        if let Some((place, event)) = later.find(|(_, event)| !is_script(event))
            && event.at <= clear_until
            && matches!(
                event.action,
                PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. }
            )
        {
            return (event.at <= now).then_some(place);
        }
        if now.saturating_duration_since(message.at) > ASIDE {
            return Some(index);
        }
        let frame = self.stages.deadline(&self.planner.project, &self.sender);
        let mut others = frame.into_iter().chain(self.oneshots.deadline());
        (!others.any(|due| due <= clear_until)).then_some(index)
    }
}
