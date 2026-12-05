//! Measurements only (`dev-hooks` feature): what the generator thread did for each tick it
//! rendered, recorded while a measurement turns it on, and read back afterwards. Playback never
//! reads it, and with recording off a render pays a run-clock lookup (`instant_of`) and one relaxed
//! load.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// One tick rendered on the generator thread.
#[derive(Clone, Copy, Debug)]
pub struct Render {
    /// The wall instant the tick falls due (its window's end).
    pub due: Instant,
    /// When its render began: `due - lead` plus the thread's wake-up lateness, unless it was
    /// rendered in a wake for an earlier tick or caught up.
    pub began: Instant,
    /// How long `render` took.
    pub took: Duration,
    /// The lead the thread rendered it with.
    pub lead: Duration,
}

static RECORDING: AtomicBool = AtomicBool::new(false);
static RENDERS: Mutex<Vec<Render>> = Mutex::new(Vec::new());
static VIEWS: Mutex<Vec<Duration>> = Mutex::new(Vec::new());

/// Start or stop recording renders, process-wide.
pub fn record(on: bool) {
    RECORDING.store(on, Ordering::Relaxed);
}

/// The renders recorded since the last call, oldest first.
pub fn take() -> Vec<Render> {
    std::mem::take(
        &mut *RENDERS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// How long each pass that wrote views took (`crate::points`, while watched), oldest first, since
/// the last call: filling each stream's view and copying it into its slot.
pub fn take_views() -> Vec<Duration> {
    std::mem::take(
        &mut *VIEWS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

pub(super) fn note_views(took: Duration) {
    if RECORDING.load(Ordering::Relaxed) {
        VIEWS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(took);
    }
}

pub(super) fn note(render: Render) {
    if RECORDING.load(Ordering::Relaxed) {
        RENDERS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(render);
    }
}

/// The QoS class `QTABLE_MEASURE_GENERATOR_QOS` names (interactive, initiated, default, utility),
/// to compare against the generator thread's own.
#[cfg(target_os = "macos")]
pub(super) fn qos_override() -> Option<libc::qos_class_t> {
    use libc::qos_class_t::*;
    match std::env::var("QTABLE_MEASURE_GENERATOR_QOS").ok()?.as_str() {
        "interactive" => Some(QOS_CLASS_USER_INTERACTIVE),
        "initiated" => Some(QOS_CLASS_USER_INITIATED),
        "default" => Some(QOS_CLASS_DEFAULT),
        "utility" => Some(QOS_CLASS_UTILITY),
        other => panic!("QTABLE_MEASURE_GENERATOR_QOS: unknown class {other}"),
    }
}
