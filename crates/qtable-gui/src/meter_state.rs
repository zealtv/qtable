//! What state each strip's meter shows, from the project and the engine's snapshot. The drawing
//! is `control::meter` (`MeterState`, which every kind of meter reuses); this module decides
//! which state a strip is in.
//!
//! The states (the OSC meter design, accepted 2026-12-01):
//!
//! | State | Shown as | When |
//! |---|---|---|
//! | Sending, quiet | the kind's marks in the activity colour, or an empty well | the strip routes somewhere that takes its sends |
//! | Sends nowhere | grey ink | its route ends at no host, or at Outputs that take nothing: switched off, or with no usable address |
//! | Over budget | yellow fault cell | an Output it sends to is deferring |
//! | Dropped | red-orange fault cell, latched | a send was dropped; a click on the meter clears it |
//! | Off | dark well, no fault cell | Activator off, or soloed out |
//!
//! Sending and quiet differ only in the marks, so they are one `Ink`; the fault cell is
//! independent of the ink (grey ink can carry a latched drop), except that Off hides it.
use crate::control::meter::{Faults, Ink, MeterState};
use qtable_engine::meter::Meters;
use qtable_engine::model::{Project, TrackId};
use qtable_engine::resolver::UnresolvedOutput;
use qtable_engine::scheduler::Throughput;
use std::collections::HashMap;
use std::time::Instant;

/// What the engine's snapshot says about the strips: which Outputs are deferring, which have no
/// usable address, and what each strip has dropped.
#[derive(Clone, Copy)]
pub(crate) struct Reports<'a> {
    pub throughput: &'a [(TrackId, Throughput)],
    pub unresolved: &'a [UnresolvedOutput],
    pub meters: &'a Meters,
}

impl<'a> Reports<'a> {
    pub(crate) fn of(snapshot: &'a qtable_engine::engine::Snapshot) -> Self {
        Self {
            throughput: &snapshot.output_throughput,
            unresolved: &snapshot.unresolved_outputs,
            meters: &snapshot.meters,
        }
    }

    fn unresolved(&self, output: TrackId) -> bool {
        self.unresolved.iter().any(|u| u.id == output)
    }
}

/// When each strip's meter was last clicked clear. A strip is "dropped, latched" when its latest
/// drop came after that moment (or after the new project began, for a strip never clicked).
///
/// It goes by the time of the latest drop, not by a count, because the engine's count for a
/// group or an Output sums the tracks that reach it now: a track moving out lowers it, one
/// moving in raises it with drops that happened elsewhere, and a lane evicted from the engine
/// takes its drops with it. The time of the latest drop answers "did one happen since I
/// clicked?" whatever the membership. GUI session state, not part of the set.
#[derive(Debug, Default)]
pub(crate) struct Cleared {
    /// A new project began: nothing dropped before this counts against it.
    since: Option<Instant>,
    strips: HashMap<TrackId, Instant>,
}

impl Cleared {
    /// Whether the strip has dropped a send since it was last cleared.
    pub(crate) fn latched(&self, meters: &Meters, strip: TrackId) -> bool {
        let Some(dropped) = meters.strip(strip).and_then(|meter| meter.last_dropped) else {
            return false;
        };
        let cleared = self.strips.get(&strip).copied().max(self.since);
        cleared.is_none_or(|at| dropped > at)
    }

    /// A click on the strip's meter at `at`: forget the drops so far. Others keep their own marks.
    pub(crate) fn clear(&mut self, strip: TrackId, at: Instant) {
        self.strips.insert(strip, at);
    }

    /// A new project at `at`: nothing dropped before it counts against it.
    pub(crate) fn clear_all(&mut self, at: Instant) {
        self.since = Some(at);
        self.strips.clear();
    }
}

/// The clip tracks whose sends a strip's meter sums: the track itself, or a group's descendants.
fn sources(project: &Project, strip: TrackId) -> Vec<TrackId> {
    match project.descendant_clip_track_ids(strip) {
        Some(tracks) => tracks,
        None if project.track(strip).is_some() => vec![strip],
        None => Vec::new(),
    }
}

/// The ink and whether the strip is on at all. Off wins over Nowhere: a muted track routed to
/// nothing is off, not unplugged.
fn ink(project: &Project, reports: &Reports, strip: TrackId) -> Ink {
    if let Some(destination) = project.destination(strip) {
        // Main and Outputs: an Output's own Activator gates it (`accepts_sends`); Main has none.
        return if !destination.mixer.active {
            Ink::Off
        } else if destination.destination().is_none() || reports.unresolved(strip) {
            Ink::Nowhere
        } else {
            Ink::Sending
        };
    }
    let sources = sources(project, strip);
    if sources.is_empty() {
        // A group with no members shows its own switches and route.
        return if !project.track_sends(strip) {
            Ink::Off
        } else if !takes_sends(project, reports, strip) {
            Ink::Nowhere
        } else {
            Ink::Sending
        };
    }
    if sources.iter().all(|track| !project.track_sends(*track)) {
        Ink::Off
    } else if sources
        .iter()
        .filter(|track| project.track_sends(**track))
        .all(|track| !takes_sends(project, reports, *track))
    {
        Ink::Nowhere
    } else {
        Ink::Sending
    }
}

/// Whether any destination on the track's route has a host and is switched on, and its address
/// resolves. A track that is itself off doesn't ask: only its route does.
fn takes_sends(project: &Project, reports: &Reports, track: TrackId) -> bool {
    project
        .routed_outputs(track)
        .any(|output| output.accepts_sends() && !reports.unresolved(output.id))
}

/// Whether an Output the strip's sends reach is deferring them (over budget).
fn deferring(project: &Project, reports: &Reports, strip: TrackId) -> bool {
    let defers = |output: TrackId| {
        project
            .destination(output)
            .is_some_and(|track| track.accepts_sends())
            && reports
                .throughput
                .iter()
                .any(|(id, value)| *id == output && value.deferring)
    };
    if project.destination(strip).is_some() {
        return defers(strip);
    }
    sources(project, strip).into_iter().any(|track| {
        project
            .sending_outputs(track)
            .any(|output| defers(output.id))
    })
}

/// The state of `strip`'s meter: its ink, and which fault marks it carries.
pub(crate) fn state(
    project: &Project,
    reports: &Reports,
    cleared: &Cleared,
    strip: TrackId,
) -> MeterState {
    MeterState {
        ink: ink(project, reports, strip),
        faults: Faults {
            deferring: deferring(project, reports, strip),
            dropped: cleared.latched(reports.meters, strip),
        },
    }
}

#[cfg(test)]
mod tests;
