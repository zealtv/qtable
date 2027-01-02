//! Recent send times per output and per track: which were active in the last
//! `ACTIVE_WINDOW`. The strips' meters read the meter feed (`crate::meter`) instead, which
//! counts every send; this keeps only the yes/no. The scheduler thread records with
//! `try_lock`, so a reader holding the lock costs a missed answer, never a late send.
//!
//! It also keeps what became of each Triggers row fired since a client last asked (`RowFire`): a clip's
//! hit is no command of the client's, so nothing else tells it that a row played. Of these the scheduler
//! thread loses none: one that finds a client reading is held for the next time it asks.
//!
//! What lights a script's text as it plays is in [`lights`], by another rule: the newest is enough.
mod lights;

use crate::model::{EventRef, TrackId};
use lights::Lights;
pub use lights::ScriptHit;
use std::collections::HashMap;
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

/// What became of a Triggers row since a client last asked (`Engine::row_fires`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowFire {
    pub event: EventRef,
    /// When a clip last hit it; None where only a hand, a note or a key fired it, which its client knows.
    pub hit: Option<Instant>,
    /// Its last fire sent nothing, though it should have: what it reads had no value.
    pub failed: bool,
}

#[derive(Debug, Default)]
struct Row {
    hit: Option<Instant>,
    failed: bool,
}

impl Row {
    /// A later fire of the same row: a press after a hit leaves the hit to tell.
    fn then(&mut self, later: Row) {
        self.hit = later.hit.or(self.hit);
        self.failed = later.failed;
    }
}

type Rows = HashMap<EventRef, Row>;

#[derive(Debug, Default)]
pub struct Activity {
    last_sent: Mutex<LastSent>,
    /// The rows fired since a client last asked, which empties it: a deleted row stays in no table.
    rows: Mutex<Rows>,
    /// Fires that found a client reading `rows`: all of them later than any in there.
    held: Mutex<Rows>,
    /// What a watched clip's script has just sent.
    pub(crate) lights: Lights,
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

    /// The row `event` fired: from a clip at `hit`, or by hand, a note or a key. Only the scheduler thread
    /// calls it, and it never waits: a client locks `rows` and then `held`, never both, so where the first
    /// is taken the second is free, or by then the first is again.
    pub(crate) fn row_fired(&self, event: &EventRef, hit: Option<Instant>, failed: bool) {
        for _ in 0..2 {
            let (mut to, earlier) = match (self.rows.try_lock(), self.held.try_lock()) {
                // What was held goes first. Where a client has it, it is telling it now.
                (Ok(rows), Ok(held)) => (rows, Some(held)),
                (Ok(rows), Err(_)) => (rows, None),
                (Err(_), Ok(held)) => (held, None),
                (Err(_), Err(_)) => continue,
            };
            if let Some(mut held) = earlier {
                for (event, row) in held.drain() {
                    to.entry(event).or_default().then(row);
                }
            }
            let fire = Row { hit, failed };
            to.entry(event.clone()).or_default().then(fire);
            return;
        }
    }

    /// The rows fired since the last call, for the one client that asks.
    pub(crate) fn row_fires(&self) -> Vec<RowFire> {
        let take = |rows: &Mutex<Rows>| -> Rows {
            let mut rows = rows.lock().unwrap_or_else(|e| e.into_inner());
            rows.drain().collect()
        };
        let mut fired = take(&self.rows);
        for (event, row) in take(&self.held) {
            fired.entry(event).or_default().then(row);
        }
        let told = |(event, Row { hit, failed })| RowFire { event, hit, failed };
        fired.into_iter().map(told).collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LastSent> {
        self.last_sent.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_fires_are_told_once_with_the_last_of_them() {
        let activity = Activity::default();
        assert_eq!(activity.row_fires(), []);
        let start = Instant::now();
        let later = start + Duration::from_millis(5);
        activity.row_fired(&row("t1"), Some(start), true);
        activity.row_fired(&row("t1"), Some(later), false);
        // A press after a hit leaves the hit to tell.
        activity.row_fired(&row("t1"), None, true);
        let fire = |hit, failed| {
            let event = row("t1");
            vec![RowFire { event, hit, failed }]
        };
        assert_eq!(activity.row_fires(), fire(Some(later), true));
        assert_eq!(activity.row_fires(), []);
        activity.row_fired(&row("t1"), None, false);
        assert_eq!(activity.row_fires(), fire(None, false));
    }

    fn row(key: &str) -> EventRef {
        EventRef {
            device: crate::model::DeviceId(7),
            key: crate::model::EntryKey(key.into()),
        }
    }

    /// The last fire decides the row's mark, so losing the one that sent would leave a wrong one.
    #[test]
    fn a_fire_that_finds_a_client_reading_is_told_the_next_time() {
        let activity = Activity::default();
        activity.row_fired(&row("t1"), None, true);
        for (sent, then) in [(true, None), (false, None), (true, Some(false))] {
            let reading = activity.rows.lock().unwrap();
            activity.row_fired(&row("t1"), None, !sent);
            drop(reading);
            // One that comes after it, before the client asks, is the later one.
            if let Some(sent) = then {
                activity.row_fired(&row("t1"), None, !sent);
            }
            let failed = !then.unwrap_or(sent);
            let (event, hit) = (row("t1"), None);
            assert_eq!(activity.row_fires(), [RowFire { event, hit, failed }]);
            assert_eq!(activity.row_fires(), []);
        }
    }

    #[test]
    fn a_client_that_asks_all_the_time_hears_each_rows_last_fire() {
        const ROWS: usize = 5_000;
        let activity = Activity::default();
        let rows: Vec<_> = (0..ROWS).map(|n| row(&format!("t{n}"))).collect();
        let mut last = HashMap::new();
        std::thread::scope(|scope| {
            let fires = scope.spawn(|| {
                for row in &rows {
                    activity.row_fired(row, None, true);
                    activity.row_fired(row, None, false);
                }
            });
            let mut over = false;
            while !over {
                over = fires.is_finished();
                let told = activity.row_fires().into_iter();
                last.extend(told.map(|fire| (fire.event, fire.failed)));
            }
        });
        assert_eq!(last.len(), ROWS);
        assert_eq!(last.values().filter(|failed| **failed).count(), 0);
    }

    /// Rows are deleted and sets closed: nothing of them stays behind.
    #[test]
    fn a_row_that_was_told_leaves_the_table() {
        let activity = Activity::default();
        for n in 0..50 {
            activity.row_fired(&row(&format!("t{n}")), None, false);
        }
        assert_eq!(activity.row_fires().len(), 50);
        assert!(activity.rows.lock().unwrap().is_empty());
        assert!(activity.held.lock().unwrap().is_empty());
    }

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
