//! The clips' scripts on the simulated worker. The thread is the real one, and each of its answers is waited
//! for, so that a play goes the same way every time.
use super::*;
use crate::scheduler::scripts::{RampSend, Scripts};
use crate::scheduler::worker::script_rows;

impl Sim {
    /// Ask for what the scripts play next and take the answers, as the worker does over a few passes.
    pub(super) fn ask_scripts(&mut self) {
        if self.scripts.is_none() {
            if self.planner.programs.is_empty() {
                return;
            }
            self.scripts = Some(Scripts::spawn().unwrap());
        }
        let Some(scripts) = &mut self.scripts else {
            return;
        };
        let reach = (!self.pending.is_empty()).then_some(self.horizon);
        scripts.changed();
        let values = self.stages.values();
        let (planner, clock) = (&mut self.planner, &self.clock);
        if scripts.ask_and_wait(planner, clock, values, (self.now, reach)) {
            self.quiet_until = None;
        }
        if scripts.wants_plan() {
            scripts.planned();
            self.plan(false);
        }
    }

    /// Carry out what a script's row does, as the worker does.
    pub(super) fn play_script(
        &mut self,
        event: &DueEvent,
        (output, ramp): (Option<TrackId>, Option<RampSend>),
    ) {
        let (planner, clock) = (&self.planner, &self.clock);
        let Some(output) = output else {
            let scripts = self.scripts.as_mut();
            script_rows::set((planner, clock), &mut self.stages, scripts, event, ramp);
            return;
        };
        let values = Arc::clone(self.stages.values());
        if let Some(scripts) = self.scripts.as_mut().filter(|_| ramp.is_none()) {
            ahead::rehearse_row(planner, clock, &values, scripts, (event, output));
        }
        let scripts = self.scripts.as_ref();
        let row = script_rows::row((planner, clock), &values, scripts, event, (output, ramp));
        let Some(row) = row else {
            return;
        };
        // Held on, the next write would have to copy them.
        drop(values);
        for (_, packet) in row.packets {
            self.send_hit(output, &packet, event.at, row.source);
            self.now += DATAGRAM;
        }
    }
}
