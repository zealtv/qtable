//! What clients can see of the scheduler's event stream: a bounded digest.
use std::collections::VecDeque;

use crate::generator::Fault;
use crate::model::{ClipId, TrackId};
use crate::scheduler::SchedulerEvent;

const RECENT_ERRORS: usize = 8;
const RECENT_SILENCED: usize = 16;

/// Bounded summary of drained scheduler events.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineStatus {
    /// Most recent scheduler error, if any occurred since the engine started.
    pub last_error: Option<String>,
    /// Latest output-stage warning, with an occurrence count for client dismissal.
    pub last_warning: Option<String>,
    pub warning_count: u64,
    pub recent_warnings: Vec<String>,
    /// Errors drained so far, including ones that no longer appear in `recent_errors`.
    pub error_count: u64,
    /// Events (errors among them) the scheduler dropped because its queue was full.
    pub dropped_events: u64,
    /// Stale OSC packets reported as dropped during scheduler catch-up.
    pub dropped_late_sends: u64,
    /// The latest few errors, oldest first.
    pub recent_errors: Vec<String>,
    /// Tracks that recently went silent, oldest first.
    pub silenced_tracks: Vec<TrackId>,
    /// Set once the scheduler thread has died; playback no longer advances.
    pub scheduler_failure: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct StatusLog {
    status: EngineStatus,
    errors: VecDeque<String>,
    warnings: VecDeque<String>,
    silenced: VecDeque<TrackId>,
    scripts_begun: VecDeque<(ClipId, String)>,
}

impl StatusLog {
    /// Each told once.
    pub(crate) fn take_scripts_begun(&mut self) -> Vec<(ClipId, String)> {
        std::mem::take(&mut self.scripts_begun).into()
    }

    pub(crate) fn record(&mut self, event: SchedulerEvent) {
        match event {
            SchedulerEvent::Error(error) => {
                let message = error.to_string();
                self.status.error_count = self.status.error_count.saturating_add(1);
                self.status.last_error = Some(message.clone());
                push_bounded(&mut self.errors, message, RECENT_ERRORS);
            }
            SchedulerEvent::OutputOversize { name, .. } => {
                self.status.warning_count = self.status.warning_count.saturating_add(1);
                let message = format!(
                    "{name}: OSC message too large for a bundle; sent plain (may fragment)"
                );
                self.status.last_warning = Some(message.clone());
                push_bounded(&mut self.warnings, message, RECENT_ERRORS);
            }
            SchedulerEvent::StreamStalled { name, .. } => {
                self.status.warning_count = self.status.warning_count.saturating_add(1);
                let message = format!("{name}: generator stalled; its stream has stopped");
                self.status.last_warning = Some(message.clone());
                push_bounded(&mut self.warnings, message, RECENT_ERRORS);
            }
            SchedulerEvent::GeneratorFault { name, fault, .. } => {
                let message = format!("{name}: {}", fault_text(fault));
                if fault == Fault::Panicked {
                    self.status.error_count = self.status.error_count.saturating_add(1);
                    self.status.last_error = Some(message.clone());
                    push_bounded(&mut self.errors, message, RECENT_ERRORS);
                } else {
                    self.status.warning_count = self.status.warning_count.saturating_add(1);
                    self.status.last_warning = Some(message.clone());
                    push_bounded(&mut self.warnings, message, RECENT_ERRORS);
                }
            }
            SchedulerEvent::SkippedSend(skipped) => {
                self.status.warning_count = self.status.warning_count.saturating_add(1);
                let message = skipped.text();
                self.status.last_warning = Some(message.clone());
                push_bounded(&mut self.warnings, message, RECENT_ERRORS);
            }
            SchedulerEvent::TrackSilent(track) => {
                push_bounded(&mut self.silenced, track, RECENT_SILENCED);
            }
            SchedulerEvent::EventsDropped { count } => {
                self.status.dropped_events = self.status.dropped_events.saturating_add(count);
            }
            SchedulerEvent::Script(note) => {
                self.status.warning_count = self.status.warning_count.saturating_add(1);
                let message = note.text();
                self.status.last_warning = Some(message.clone());
                push_bounded(&mut self.warnings, message, RECENT_ERRORS);
            }
            SchedulerEvent::ScriptBegan { clip, text } => {
                // Only the last of a clip's matters, and a client that never asks holds one for each.
                self.scripts_begun.retain(|(begun, _)| *begun != clip);
                self.scripts_begun.push_back((clip, text));
            }
            SchedulerEvent::DroppedLateSends { count } => {
                self.status.dropped_late_sends =
                    self.status.dropped_late_sends.saturating_add(count);
            }
            SchedulerEvent::LaunchAdmission { .. }
            | SchedulerEvent::Playing(_)
            | SchedulerEvent::Sent { .. }
            | SchedulerEvent::FrameSent { .. } => {}
            #[cfg(feature = "dev-hooks")]
            SchedulerEvent::CommandApplied { .. }
            | SchedulerEvent::ProjectApplied { .. }
            | SchedulerEvent::Marks(_)
            | SchedulerEvent::StreamTickSent { .. } => {}
        }
    }

    pub(crate) fn status(&self, failure: Option<String>) -> EngineStatus {
        let mut status = self.status.clone();
        status.recent_errors = self.errors.iter().cloned().collect();
        status.recent_warnings = self.warnings.iter().cloned().collect();
        status.silenced_tracks = self.silenced.iter().copied().collect();
        status.scheduler_failure = failure;
        status
    }
}

fn push_bounded<T>(queue: &mut VecDeque<T>, value: T, cap: usize) {
    if queue.len() == cap {
        queue.pop_front();
    }
    queue.push_back(value);
}

/// What the status bar says of a generator fault, after the device's name. A panic is an error
/// (the stream has stopped); the rest are warnings (the stream goes on, minus what was cut).
fn fault_text(fault: Fault) -> &'static str {
    match fault {
        Fault::Panicked => {
            "generator failed and stopped; change one of its settings or reload the set to restart it"
        }
        Fault::Overrun => "generator fell behind; ticks were skipped",
        Fault::Flood => "generator sent too many messages in one tick; the rest were dropped",
        Fault::TooManyArgs => "generator sent a message with too many arguments; it was dropped",
        Fault::UndeclaredOutput => "generator sent to an output it doesn't declare; it was dropped",
        Fault::NonFinite => "generator sent a number that isn't finite; the message was dropped",
        Fault::QueueFull => "generator's queue was full; values were dropped",
    }
}
