//! Which Triggers row a due hit fires, and whether it did anything: what a client lights the row by, and
//! marks it by when it sent nothing (`crate::activity::RowFire`). It changes nothing that is sent.
use super::runs::RunHit;
use super::values::Values;
use super::*;
use crate::model::{DeviceId, EventRef, MessageBlock, Track};

/// The list a hit's device holds; None for any device but a Triggers one.
fn row_of<'a>(track: &'a Track, event: &'a EventRef) -> Option<&'a MessageBlock> {
    let list = track.device(event.device)?.triggers()?;
    list.row(&event.key).map(|row| &row.block)
}

impl Planner {
    /// The row a planned send comes from, given the device whose Device On it asks.
    pub(super) fn fired_row(
        &self,
        event: &DueEvent,
        (track, device): (TrackId, DeviceId),
    ) -> Option<&EventRef> {
        // Asked first, so a Surface's hits look up nothing more.
        self.project.track(track)?.device(device)?.triggers()?;
        self.planned_hit(event)?.event().definition.event()
    }

    /// The row whose setters `hit` runs, where it holds no message: one that does is told by its sends.
    pub(super) fn written_row<'a>(
        &self,
        voice: u64,
        hit: &'a RunHit,
        values: &Values,
        at: Instant,
    ) -> Option<&'a EventRef> {
        let event = hit.lane.event()?;
        let voice = self.voices.iter().find(|v| v.id == voice)?;
        let track = self.project.track(voice.track)?;
        let block = row_of(track, event)?;
        let alone = block.writes() && block.first_message().is_none();
        (alone && values.device_on(track.id, event.device, at, 0.0)).then_some(event)
    }

    /// What a press on `event` came to, where it came to anything: Some(true) when it sent nothing and
    /// should have. `queued` says whether it queued a message, and `skipped` whether a line did nothing.
    pub(super) fn press_failed(
        &self,
        (track, event): (TrackId, &EventRef),
        values: &Values,
        at: Instant,
        (queued, skipped): (bool, bool),
    ) -> Option<bool> {
        let track = self.project.track(track)?;
        let block = row_of(track, event)?;
        if !values.device_on(track.id, event.device, at, 0.0) {
            return None;
        }
        (queued || skipped || block.writes()).then_some(!queued && skipped)
    }
}
