//! Bound send catch-up while retaining musical state transitions.
use std::time::{Duration, Instant};

use super::values::Values;
use super::{DueEvent, EventSink, PlannedAction, Planner, SchedulerEvent};
use crate::clock::TempoClock;
use crate::model::Project;

// From 2026-10-11: allow ordinary launch/dispatch lateness,
// plus the full negative offset (track delay + output latency) of an immediate unquantised launch.
pub(super) const LATE_SEND_MARGIN: Duration = Duration::from_millis(50);

pub(super) struct LateSends {
    bound: Duration,
    dropped: u64,
}

impl LateSends {
    pub(super) fn new(project: &Project) -> Self {
        let mut result = Self {
            bound: LATE_SEND_MARGIN,
            dropped: 0,
        };
        result.update_bound(project);
        result
    }

    pub(super) fn update_bound(&mut self, project: &Project) {
        // Planner validates representable offsets before accepting the project.
        let delay = super::delay::max_early(project).unwrap_or(Duration::MAX);
        self.bound = delay.saturating_add(LATE_SEND_MARGIN);
    }

    pub(super) fn is_stale(&self, lateness: Duration) -> bool {
        lateness > self.bound
    }

    /// Count and skip the sends already past the bound, instead of planning each one to drop it.
    pub(super) fn skip_stale(
        &mut self,
        planner: &mut Planner,
        clock: &impl TempoClock,
        now: Instant,
        values: &Values,
    ) {
        let skipped = planner.skip_stale_sends(clock, now, self.bound, values)
            + planner.skip_stale_jumps(clock, now, self.bound);
        self.dropped = self.dropped.saturating_add(skipped);
    }

    /// Called only for Send actions, immediately before touching the socket. `sends` says
    /// whether the event would send anything if it were on time (a hit whose event resolves and
    /// whose device is on at its beat): only such a one counts as dropped.
    pub(super) fn discard(
        &mut self,
        planner: &mut Planner,
        event: &DueEvent,
        lateness: Duration,
        sends: bool,
    ) -> bool {
        let has_packet = match &event.action {
            PlannedAction::Send { .. } | PlannedAction::Automate { .. } => sends,
            _ => return false,
        };
        if !self.is_stale(lateness) {
            return false;
        }
        let strip = match &event.action {
            PlannedAction::Send { output, .. } | PlannedAction::Automate { output, .. } => planner
                .voices
                .iter()
                .find(|v| v.id == event.voice)
                .map(|v| (v.track, *output)),
            _ => None,
        };
        planner.consume(event);
        if has_packet {
            let count = match &event.action {
                PlannedAction::Send {
                    packet: Some(packet),
                    refers,
                    ..
                } => super::references::sent_messages(packet, refers.as_ref()),
                _ => 1,
            };
            self.dropped = self.dropped.saturating_add(count);
            if let Some((track, output)) = strip
                && count > 0
            {
                planner.note_late_drop(track, output, count);
            }
        }
        true
    }

    /// Count `count` messages of a script dropped as too late, which their sender consumes.
    pub(super) fn count(&mut self, count: u64) {
        self.dropped = self.dropped.saturating_add(count);
    }

    #[cfg(test)]
    pub(super) fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Flush once catch-up reaches a fresh send, a future deadline or a command.
    /// Keep accumulating across overdue follow/stop/silence transitions.
    pub(super) fn report(&mut self, events: &mut EventSink) {
        if self.dropped != 0 {
            let count = std::mem::take(&mut self.dropped);
            events.send(SchedulerEvent::DroppedLateSends { count });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{InternalClock, TempoClock};
    use crate::model::{BeatTime, TrackId};
    use std::sync::mpsc;

    fn setup(delay: f64, looping: bool) -> (Instant, InternalClock, Planner, LateSends) {
        let project = super::super::tests::project(delay, looping);
        let late = LateSends::new(&project);
        let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
        (start, clock, planner, late)
    }

    fn dropped_at_immediate_launch(delay: f64, latency: f64) -> u64 {
        let mut project = super::super::tests::project(delay, true);
        project.outputs[0].delay_ms = latency;
        let mut late = LateSends::new(&project);
        let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
        late.skip_stale(&mut planner, &clock, start, &Default::default());
        let (tx, rx) = mpsc::sync_channel(4);
        late.report(&mut EventSink::new(tx));
        match rx.try_recv() {
            Ok(SchedulerEvent::DroppedLateSends { count }) => count,
            _ => 0,
        }
    }

    // From 2026-10-11: the same -500 ms offset must keep its early sends
    // whether it comes from track delay or from output latency.
    #[test]
    fn negative_output_latency_widens_the_bound_like_track_delay() {
        assert_eq!(dropped_at_immediate_launch(-500.0, 0.0), 0);
        assert_eq!(dropped_at_immediate_launch(0.0, -500.0), 0);
        assert_eq!(dropped_at_immediate_launch(-300.0, -200.0), 0);
    }

    #[test]
    fn stalled_dispatch_drops_cached_and_replanned_sends_then_resumes() {
        let (start, clock, mut planner, mut late) = setup(0.0, true);
        // Cache a candidate before the scheduler stalls; dispatch checks its age
        // as well as the backlog subsequently planned at the new wall time.
        let cached = planner.plan(&clock, start).remove(0);
        let now = start + Duration::from_millis(750);
        assert!(late.discard(&mut planner, &cached, now.duration_since(cached.at), true));
        let backlog = planner.plan(&clock, now);
        assert_eq!(backlog.len(), 5);
        let mut fresh = 0;
        for event in backlog {
            if !late.discard(
                &mut planner,
                &event,
                now.saturating_duration_since(event.at),
                true,
            ) {
                fresh += 1;
                planner.consume(&event);
            }
        }
        assert_eq!(fresh, 2); // The two events exactly at 750 ms still send.
        let (tx, rx) = mpsc::sync_channel(8);
        late.report(&mut EventSink::new(tx.clone()));
        assert!(matches!(
            rx.try_recv(),
            Ok(SchedulerEvent::DroppedLateSends { count: 4 })
        ));
        late.report(&mut EventSink::new(tx.clone()));
        assert!(rx.try_recv().is_err());
        assert!(planner.plan(&clock, now).is_empty());
        let resumed = planner.plan(&clock, start + Duration::from_secs(1));
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0].at, start + Duration::from_secs(1));
    }

    #[test]
    fn late_drops_are_attributed_to_their_track_and_output_whether_skipped_or_discarded() {
        use super::super::planner::LateDrop;
        let (start, clock, mut planner, mut late) = setup(0.0, true);
        let output = TrackId(201);
        // A discard names the voice's track and the send's output.
        let cached = planner.plan(&clock, start).remove(0);
        let now = start + Duration::from_millis(750);
        assert!(late.discard(&mut planner, &cached, now.duration_since(cached.at), true));
        assert_eq!(
            planner.late_drops,
            [LateDrop {
                track: TrackId(1),
                output,
                count: 1
            }]
        );
        // A catch-up skip adds the rest to the same entry, and the entries sum to the report.
        late.skip_stale(&mut planner, &clock, now, &Default::default());
        let (tx, rx) = mpsc::sync_channel(4);
        late.report(&mut EventSink::new(tx));
        let Ok(SchedulerEvent::DroppedLateSends { count }) = rx.try_recv() else {
            panic!("a drop report");
        };
        assert!(count > 1, "the skip counted its own: {count}");
        assert_eq!(
            planner.late_drops,
            [LateDrop {
                track: TrackId(1),
                output,
                count
            }],
            "one entry per track and output, adding to the report's total"
        );
    }

    #[test]
    fn handing_the_late_drops_on_keeps_the_list_s_room_for_the_next_burst() {
        let (_, _, mut planner, _) = setup(0.0, true);
        for track in 0..8 {
            planner.note_late_drop(TrackId(track), TrackId(201), 1);
        }
        let room = planner.late_drops.capacity();
        assert!(room >= 8);
        assert_eq!(planner.drain_late_drops().count(), 8);
        assert!(planner.late_drops.is_empty());
        assert_eq!(
            planner.late_drops.capacity(),
            room,
            "no allocation next time"
        );
    }

    // A hit whose device is off at its beat (the worker samples Device On and passes `sends`
    // false) would have sent nothing, so a late one is no drop.
    #[test]
    fn a_hit_on_an_inactive_surface_is_consumed_without_a_drop_to_attribute() {
        let (start, clock, mut planner, mut late) = setup(0.0, true);
        let cached = planner.plan(&clock, start).remove(0);
        let now = start + Duration::from_millis(100);
        assert!(late.discard(&mut planner, &cached, now.duration_since(cached.at), false));
        assert!(planner.late_drops.is_empty());
    }

    #[test]
    fn stale_hits_on_an_inactive_surface_advance_without_a_drop_notice() {
        let (start, clock, mut planner, mut late) = setup(0.0, true);
        let mut project = (*planner.project).clone();
        project.tracks[0].devices[0].active = false;
        planner.update_project(project, &clock, start).unwrap();
        let cached = planner.plan(&clock, start).remove(0);
        let now = start + Duration::from_millis(100);
        assert!(late.discard(&mut planner, &cached, now.duration_since(cached.at), false));
        assert!(planner.plan(&clock, now).is_empty());
        let (tx, rx) = mpsc::sync_channel(4);
        late.report(&mut EventSink::new(tx));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn bound_includes_negative_delay_and_strict_margin_but_not_positive_or_lookahead() {
        let (start, clock, mut planner, mut late) = setup(-200.0, true);
        let event = planner.plan(&clock, start).remove(0);
        assert_eq!(event.at, start - Duration::from_millis(200));
        assert!(!late.discard(&mut planner, &event, Duration::from_millis(200), true));
        assert!(!late.discard(&mut planner, &event, Duration::from_millis(250), true));
        assert!(late.discard(
            &mut planner,
            &event,
            Duration::from_nanos(250_000_001),
            true
        ));
        let mut project = super::super::tests::project(1000.0, true);
        late.update_bound(&project);
        assert!(!late.is_stale(Duration::from_millis(50)));
        assert!(late.is_stale(Duration::from_nanos(50_000_001)));
        project.tracks[0].delay_ms = -500.0;
        late.update_bound(&project);
        assert!(!late.is_stale(Duration::from_millis(550)));
        assert!(late.is_stale(Duration::from_millis(551)));
    }

    #[test]
    fn overdue_state_events_are_retained_and_do_not_split_drop_report() {
        let (start, clock, mut planner, mut late) = setup(0.0, false);
        let now = start + Duration::from_secs(1);
        let events = planner.plan(&clock, now);
        assert_eq!(events.len(), 4);
        for event in events {
            let discarded = late.discard(&mut planner, &event, now.duration_since(event.at), true);
            assert_eq!(
                discarded,
                matches!(event.action, PlannedAction::Send { .. })
            );
            if !discarded {
                assert!(matches!(
                    event.action,
                    PlannedAction::TrackSilent(TrackId(1))
                ));
                planner.consume(&event);
            }
        }
        assert!(planner.voices.is_empty());
        let (tx, rx) = mpsc::sync_channel(8);
        late.report(&mut EventSink::new(tx.clone()));
        assert!(matches!(
            rx.try_recv(),
            Ok(SchedulerEvent::DroppedLateSends { count: 3 })
        ));

        for action in [
            PlannedAction::RetireVoice,
            PlannedAction::StopTrack(TrackId(1)),
            PlannedAction::Follow {
                track: TrackId(1),
                beat: BeatTime::ZERO,
                launch_beat: BeatTime::ZERO,
                meter: clock.meter_at(BeatTime::ZERO),
                due: start,
            },
            PlannedAction::SceneFollow {
                scene: crate::model::SceneId(1),
                beat: BeatTime::ZERO,
                launch_beat: BeatTime::ZERO,
                tempo: clock.tempo(),
                meter: clock.meter_at(BeatTime::ZERO),
                due: start,
            },
        ] {
            let event = DueEvent {
                at: start,
                action,
                voice: 0,
                cursor: 0,
            };
            assert!(!late.discard(&mut planner, &event, Duration::from_secs(1), true));
        }
        late.report(&mut EventSink::new(tx.clone()));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn engine_status_accumulates_drop_reports() {
        let mut status = crate::status::StatusLog::default();
        status.record(SchedulerEvent::DroppedLateSends { count: 4 });
        status.record(SchedulerEvent::DroppedLateSends { count: 3 });
        assert_eq!(status.status(None).dropped_late_sends, 7);
        assert_eq!(status.status(None).error_count, 0);
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::{
        clock::{InternalClock, TempoClock},
        model::*,
    };

    fn blocks(start: BeatTime, loop_start: BeatTime) -> (Instant, InternalClock, Planner) {
        playing("/a\n/b\n/c", Chance::ALWAYS, start, loop_start)
    }

    /// The fixture's looping clip with every hit on one lane typed as `text`, at `chance`.
    fn playing(
        text: &str,
        chance: Chance,
        start: BeatTime,
        loop_start: BeatTime,
    ) -> (Instant, InternalClock, Planner) {
        let mut p = crate::scheduler::tests::project(0.0, true);
        let clip = p[TrackId(1)].slots[0].clip.as_mut().unwrap();
        clip.start = start;
        clip.loop_start = loop_start;
        clip.lanes = vec![Lane::Message(
            MessageLane::parse(MessageKey("m1".into()), text).unwrap(),
        )];
        for event in &mut clip.events {
            event.chance = chance;
            event.definition = HitRef::Message(MessageKey("m1".into()));
        }
        let mut planner = Planner::new(p, Duration::from_millis(12)).unwrap();
        let began = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(began);
        planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
        (began, clock, planner)
    }

    #[test]
    fn late_blocks_count_each_message_for_discard_and_bounded_catch_up() {
        let (began, clock, mut planner) = blocks(BeatTime::ZERO, BeatTime::ZERO);
        let mut late = LateSends::new(&planner.project);
        let cached = planner
            .plan(&clock, began)
            .into_iter()
            .find(|event| matches!(event.action, PlannedAction::Send { .. }))
            .unwrap();
        assert!(late.discard(&mut planner, &cached, Duration::from_millis(750), true));
        assert_eq!(late.dropped, 3);
        late.skip_stale(
            &mut planner,
            &clock,
            began + Duration::from_millis(750),
            &Default::default(),
        );
        assert_eq!(late.dropped, 12);
    }

    #[test]
    fn weighted_catch_up_matches_each_stale_block_across_intro_and_repeats() {
        for (start, repeat) in [(0, 0), (0, 480), (240, 0)] {
            for stall in [750, 61_234] {
                let (began, clock, planner) = blocks(BeatTime(start), BeatTime(repeat));
                let mut fast = planner.clone();
                let mut slow = planner;
                let now = began + Duration::from_millis(stall);
                let mut expected = 0;
                for event in slow.plan(&clock, now) {
                    if now.saturating_duration_since(event.at) > LATE_SEND_MARGIN
                        && matches!(event.action, PlannedAction::Send { .. })
                    {
                        expected += 3;
                        slow.consume(&event);
                    }
                }
                assert_eq!(
                    fast.skip_stale_sends(&clock, now, LATE_SEND_MARGIN, &Default::default()),
                    expected,
                    "start {start}, repeat {repeat}, stall {stall}"
                );
                assert_eq!(
                    fast.plan(&clock, now)
                        .iter()
                        .map(|e| e.at)
                        .collect::<Vec<_>>(),
                    slow.plan(&clock, now)
                        .iter()
                        .map(|e| e.at)
                        .collect::<Vec<_>>()
                );
            }
        }
    }

    /// Plan everything `stall` made late, one packet at a time: what the skip must count.
    fn planned_late(planner: &Planner, clock: &InternalClock, now: Instant) -> u64 {
        let mut late = LateSends::new(&planner.project);
        let mut slow = planner.clone();
        for event in slow.plan(clock, now) {
            let lateness = now.saturating_duration_since(event.at);
            let sends = matches!(
                event.action,
                PlannedAction::Send {
                    packet: Some(_),
                    ..
                }
            );
            late.discard(&mut slow, &event, lateness, sends);
        }
        late.dropped
    }

    #[test]
    fn a_hit_its_chance_passes_over_is_no_drop() {
        let half = Chance::new(50).unwrap();
        for (chance, stall) in [
            (Chance::NEVER, 750),
            (Chance::NEVER, 61_234),
            (half, 750),
            (half, 61_234),
        ] {
            let (began, clock, mut planner) =
                playing("/a\n/b", chance, BeatTime::ZERO, BeatTime::ZERO);
            let now = began + Duration::from_millis(stall);
            let expected = planned_late(&planner, &clock, now);
            let skipped =
                planner.skip_stale_sends(&clock, now, LATE_SEND_MARGIN, &Default::default());
            assert_eq!(skipped, expected, "{chance:?}, stall {stall}");
            assert_eq!(skipped == 0, chance == Chance::NEVER, "{chance:?}");
            if skipped == 0 {
                assert!(planner.late_drops.is_empty(), "nothing to tell a meter");
            }
        }
        // A stall of hours is counted by the percentage, without a draw for each hit.
        let count = |chance| {
            let (began, clock, mut planner) =
                playing("/a\n/b", chance, BeatTime::ZERO, BeatTime::ZERO);
            let now = began + Duration::from_secs(4 * 3600);
            planner.skip_stale_sends(&clock, now, LATE_SEND_MARGIN, &Default::default())
        };
        assert!(count(Chance::ALWAYS) > 2 * 4096);
        assert_eq!(count(half), count(Chance::ALWAYS) / 2);
    }

    #[test]
    fn a_line_that_names_nothing_is_no_drop() {
        let (began, clock, mut planner) = playing(
            "/a\n/b {surface.gone}\n/c",
            Chance::ALWAYS,
            BeatTime::ZERO,
            BeatTime::ZERO,
        );
        let mut late = LateSends::new(&planner.project);
        let cached = planner.plan(&clock, began).remove(0);
        assert!(late.discard(&mut planner, &cached, Duration::from_millis(750), true));
        assert_eq!(late.dropped, 2, "the two lines that would have gone");
        let now = began + Duration::from_millis(750);
        let expected = planned_late(&planner, &clock, now);
        assert_eq!(
            planner.skip_stale_sends(&clock, now, LATE_SEND_MARGIN, &Default::default()),
            expected
        );
    }
}
