//! Musical planning and the sole playback UDP thread.
use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rosc::OscPacket;

use crate::clock::{InternalClock, TempoClock};
use crate::model::{
    BeatTime, ClipId, FollowAction, GlobalQuantisation, LaunchQuantisation, Project, SceneId,
    Tempo, TrackId,
};
use crate::resolver::{ReportGate, Resolver, unresolved_error};
use crate::sender::OscSender;
use crate::supervise::report_panic;

pub(crate) use events::EventSink;
use follow::LaunchOrigin;
use helpers::due_at;
pub use output_stage::throughput::Throughput;
use scene_follow::SCENE_FOLLOW_BYPASS_GLOBAL;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

mod ahead;
#[cfg(test)]
mod ahead_tests;
mod automation;
mod jumps;
mod values;
mod variable_address;
pub use automation::{
    AutomationState, AutomationValue, ModulatedValues, WavePlace, device_on_in, in_force,
    value_in_force,
};
mod catch_up;
#[cfg(test)]
mod catch_up_tests;
mod command_queue;
mod commands;
pub(crate) use command_queue::CommandSender;
use command_queue::Envelope;
pub use commands::admission::AdmissionOutcome;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod control_order_tests;
mod events;
mod keep_place;
#[cfg(test)]
mod keep_place_tests;
mod launch;
#[cfg(feature = "dev-hooks")]
mod marks;
// Without the feature the marks are no-ops, so the worker's call sites stay as they are.
#[cfg(not(feature = "dev-hooks"))]
#[path = "marks_off.rs"]
mod marks;
mod measurements;
mod modulation;
#[cfg(feature = "dev-hooks")]
pub use measurements::{Measured, spawn_measured, spawn_with_grid_lead, spawn_with_marks};
mod following;
mod references;
pub use references::{ReferenceRead, Refers, SkippedSend, Worked};
pub use scripts::{RampSend, ScriptNote, ScriptPlace, ScriptTrouble, Unfit};
mod carry;
#[cfg(test)]
mod carry_cost_tests;
#[cfg(test)]
mod carry_sim_tests;
mod changed;
mod generators;
mod on_stop;
mod oneshots;
mod output_stage;
mod packets;
mod parameter_controls;
mod runs;
mod scripts;
mod setters;
/// Test only: send controls built on this thread, so the engine's tests can see where they are
/// built.
#[cfg(test)]
pub(crate) use parameter_controls::built as built_controls;
mod planner;
mod published;
mod reaper;
mod streams;
mod turns;
mod wait;
mod worker;
/// Measurements only: the generator thread's render record.
#[cfg(feature = "dev-hooks")]
pub use generators::renders as generator_renders;
pub use planner::{DueEvent, PlannedAction, Planner};
use planner::{PendingStop, Voice};
pub use published::{ClipPosition, LanePosition, PublishedState, PublishedTrack, SceneFollowSpan};
pub use streams::GeneratorStatus;
pub use worker::{
    FrameProfile, SchedulerCommand, SchedulerEvent, SchedulerHandle, spawn, spawn_with_diagnostics,
};

#[cfg(target_os = "macos")]
mod realtime;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod legato_tests;
#[cfg(test)]
mod quantisation_tests;

#[cfg(test)]
mod scene_follow_tempo_tests;
#[cfg(test)]
mod scene_tempo_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod time_read_tests;

#[cfg(test)]
mod group_tests;

#[cfg(test)]
mod stopping_tests;

#[cfg(test)]
mod deactivate_tests;

#[cfg(test)]
mod backlog_turn_tests;
#[cfg(test)]
mod cluster_deferral_tests;
#[cfg(test)]
mod cluster_sim;
#[cfg(test)]
mod cluster_tests;
#[cfg(test)]
mod early_follow_tests;
mod fired;
mod follow;
mod follow_choice;
#[cfg(test)]
mod follow_queue_tests;
#[cfg(test)]
mod follow_stop_tests;
#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod held_frame_tests;
#[cfg(test)]
mod horizon_tests;
#[cfg(test)]
mod kept_sync_tests;
#[cfg(test)]
mod lane_order_tests;
mod late;
#[cfg(test)]
mod moved_frames_tests;
#[cfg(test)]
mod overdue_follow_tests;
mod rebase;
#[cfg(test)]
mod rebase_send_path_tests;
#[cfg(test)]
mod rebase_tests;
#[cfg(test)]
mod same_sends_tests;
#[cfg(test)]
mod script_sets_tests;
#[cfg(test)]
mod script_silence_tests;
mod stage;
#[cfg(test)]
mod stream_sim_tests;

mod scene_follow;
#[cfg(test)]
mod scene_follow_tests;

#[cfg(test)]
mod follow_grid_tests;

#[cfg(test)]
pub(crate) mod plan_cost_tests;
#[cfg(test)]
mod reference_cost_tests;
#[cfg(test)]
mod reference_skip_tests;
#[cfg(test)]
mod row_reference_tests;
#[cfg(test)]
mod worked_reference_tests;

#[cfg(test)]
mod dirty_controls_tests;

mod silence;
#[cfg(test)]
mod silence_tests;

mod publish;

mod delay;

mod helpers;

#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod output_tests;

#[cfg(test)]
mod tail_tests;
mod tails;
mod timeline;
use timeline::{Region, Timeline};
mod transport;
#[cfg(test)]
mod valve_tests;

#[cfg(test)]
mod markers_tests;

#[cfg(test)]
mod unlinked_tests;
