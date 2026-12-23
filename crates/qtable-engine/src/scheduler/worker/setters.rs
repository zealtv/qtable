//! Carrying out the hits that write.
use super::*;
use crate::scheduler::carry;
use crate::scheduler::runs::RunHit;

impl Worker {
    /// Run the setter lines of the hits on one beat, once, at the beat's own instant however late
    /// it is. The generators hear the new values; the old ones are freed off this thread.
    pub(super) fn run_setters(&mut self, event: &DueEvent, hits: &Arc<[RunHit]>) {
        if hits.is_empty() {
            return;
        }
        let (previous, unwritten, failed) = carry::run(
            &self.planner,
            &mut self.stages,
            &mut self.carries,
            event,
            hits,
        );
        self.io.reaper.retire(previous);
        for (voice, lane, line, report) in unwritten {
            if self.planner.note_unwritten(voice, &lane, line) {
                self.io
                    .tx
                    .send(SchedulerEvent::SkippedSend(Arc::new(report)));
            }
        }
        for (index, hit) in hits.iter().enumerate() {
            let values = self.stages.values();
            if let Some(row) = (self.planner).written_row(event.voice, hit, values, event.at) {
                let (now, failed) = (Some(Instant::now()), failed.contains(&index));
                self.io.activity.row_fired(row, now, failed);
            }
        }
        self.generators
            .publish(self.stages.values(), &self.io.reaper);
    }
}
