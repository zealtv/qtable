//! Recent send times per output and per track: which were active in the last
//! `ACTIVE_WINDOW`. The strips' meters read the meter feed (`crate::meter`) instead, which
//! counts every send; this keeps only the yes/no. The scheduler thread records with
//! `try_lock`, so a reader holding the lock costs a missed answer, never a late send.
use crate::model::TrackId;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an output or track keeps reporting as active after its last packet.
pub const ACTIVE_WINDOW: Duration = Duration::from_millis(150);
/// An estimate of Live's indicator, 2026-10-12: about a third of a second. The Monitor's rows
/// fade a changed value over it.
pub const FADE_WINDOW: Duration = Duration::from_millis(330);

#[derive(Debug, Default)]
struct LastSent {
    outputs: Vec<(TrackId, Instant)>,
    tracks: Vec<(TrackId, Instant)>,
}

#[derive(Debug, Default)]
pub struct Activity {
    last_sent: Mutex<LastSent>,
}

fn stamp<K: PartialEq>(list: &mut Vec<(K, Instant)>, key: K, at: Instant) {
    match list.iter_mut().find(|(id, _)| *id == key) {
        Some(entry) => entry.1 = at,
        None => list.push((key, at)),
    }
}

fn recent<K: Copy>(list: &[(K, Instant)], now: Instant) -> Vec<K> {
    list.iter()
        .filter(|(_, at)| now.saturating_duration_since(*at) <= ACTIVE_WINDOW)
        .map(|(id, _)| *id)
        .collect()
}

impl Activity {
    /// One packet left for `output`, played by `track` when its voice is still known.
    pub(crate) fn record(&self, output: TrackId, track: Option<TrackId>, at: Instant) {
        let Ok(mut last) = self.last_sent.try_lock() else {
            return;
        };
        stamp(&mut last.outputs, output, at);
        if let Some(track) = track {
            stamp(&mut last.tracks, track, at);
        }
    }

    /// Outputs that sent a packet within `ACTIVE_WINDOW` before `now`.
    pub fn active(&self, now: Instant) -> Vec<TrackId> {
        recent(&self.lock().outputs, now)
    }

    /// Tracks that sent a packet within `ACTIVE_WINDOW` before `now`.
    pub fn active_tracks(&self, now: Instant) -> Vec<TrackId> {
        recent(&self.lock().tracks, now)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LastSent> {
        self.last_sent.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_stay_active_for_the_window_only() {
        let activity = Activity::default();
        let start = Instant::now();
        activity.record(TrackId(201), Some(TrackId(3)), start);
        assert_eq!(activity.active(start), vec![TrackId(201)]);
        assert_eq!(activity.active_tracks(start), vec![TrackId(3)]);
        assert!(
            activity
                .active(start + ACTIVE_WINDOW + Duration::from_millis(1))
                .is_empty()
        );
        assert!(
            activity
                .active_tracks(start + ACTIVE_WINDOW + Duration::from_millis(1))
                .is_empty()
        );
    }
}
