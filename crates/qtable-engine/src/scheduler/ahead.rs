//! What a track's clips have still to write before a beat, for an output that sends before its beat: the
//! lines of their hits (`runs.rs`) and the sets of their scripts' rows, in the order they will go. A hit
//! (`carry::rehearse`) and a script's row (`rehearse_row`) run them on a copy of the values and read there, so
//! a count reads the same on that output as on any. The beat itself still runs for real.
//!
//! Only a track where a clip or a script writes and an output sends early comes here (`Planner::mark_early`).
use super::scripts::{RowHit, Scripts, run_row};
use super::values::Values;
use super::*;
use crate::model::{Expression, Message};

/// One that is still to write, in the order of those at one instant.
pub(super) enum Ahead<'a> {
    /// A script's ramp, as far as it has come by then.
    Ramp(RowHit<'a>),
    /// The hits of a voice on one beat.
    Run(&'a Voice, BeatTime),
    /// A script's row.
    Row(RowHit<'a>),
}

impl Ahead<'_> {
    fn rank(&self) -> u8 {
        match self {
            Self::Ramp(_) => 0,
            Self::Run(..) => 1,
            Self::Row(_) => 2,
        }
    }

    /// Write it on `values`.
    pub fn write(
        &self,
        planner: &Planner,
        clock: &impl TempoClock,
        values: &mut Values,
        at: Instant,
    ) {
        match self {
            Self::Run(voice, beat) => {
                let hits = planner.run_hits(voice, *beat, clock);
                let (numbers, failed) = (&mut Vec::new(), &mut Vec::new());
                planner.run_lines(voice.id, &hits, values, at, numbers, failed);
            }
            Self::Ramp(hit) | Self::Row(hit) => drop(run_row(planner, hit, values, at)),
        }
    }
}

impl Planner {
    /// Whether anything `voice` plays writes: a line of its clip, or its script.
    pub(super) fn writes(voice: &Voice) -> bool {
        let script = voice.script.as_ref();
        !voice.runs.order().is_empty() || script.is_some_and(|script| !script.sets.is_empty())
    }

    /// What `track` has still to write before its hits on `beat` are sent, or before `row`, a voice and the
    /// number of one of its script's messages on that beat. None where one has no instant.
    pub(super) fn writes_ahead(
        &self,
        track: TrackId,
        beat: BeatTime,
        row: Option<(u64, u64)>,
        clock: &impl TempoClock,
    ) -> Option<Vec<(Instant, Ahead<'_>)>> {
        let runs = self.runs_until(track, beat, clock)?.into_iter();
        let mut ahead: Vec<_> = runs
            .map(|(voice, beat, at)| (at, Ahead::Run(voice, beat)))
            .collect();
        for voice in self.voices.iter().filter(|voice| voice.track == track) {
            let before = row.filter(|(of, _)| *of == voice.id);
            self.sets_ahead(
                voice,
                (beat, before.map(|(_, number)| number)),
                clock,
                &mut ahead,
            );
        }
        ahead.sort_by_key(|(at, ahead)| (*at, ahead.rank()));
        Some(ahead)
    }
}

/// Work out what the row that `event` sends through `output` reads, where that sends it before its beat: see
/// `carry::rehearse`. What it reads is held in `scripts`, for every output that sends early. Gives the
/// copy of `values`, for the caller to free off this thread.
pub(super) fn rehearse_row(
    planner: &Planner,
    clock: &impl TempoClock,
    values: &Values,
    scripts: &mut Scripts,
    (event, output): (&DueEvent, TrackId),
) -> Option<Values> {
    let hit = planner.script_hit(event, (Some(output), None), clock)?;
    let (voice, number) = (hit.voice, event.cursor);
    let early = voice.runs.early && planner.project.send_delay_ms(voice.track, output) < 0.0;
    if !early || scripts.has_rehearsed((voice.id, number)) {
        return None;
    }
    let script = voice.script.as_ref()?;
    let block = hit.block()?;
    let reads = |(_, message): (usize, &Message)| {
        let mut read = message.expressions().flat_map(Expression::references);
        read.next().is_some()
    };
    if script.has_run(number) || !block.messages().any(reads) {
        return None;
    }
    let beat = script.origin.plus(hit.emit.at.0)?;
    let ahead = planner.writes_ahead(voice.track, beat, Some((voice.id, number)), clock)?;
    if ahead.is_empty() && !block.writes() {
        return None;
    }
    #[cfg(test)]
    carry::REHEARSALS.set(carry::REHEARSALS.get() + 1);
    let mut copy = values.clone();
    for (at, ahead) in &ahead {
        ahead.write(planner, clock, &mut copy, *at);
    }
    let at = script.instant(hit.emit.at, clock)?;
    let ran = run_row(planner, &hit, &mut copy, at);
    scripts.carry(planner, (voice.id, number), ran.reads, true);
    Some(copy)
}
