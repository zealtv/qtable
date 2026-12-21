//! Manual event hits, timed independently of transport and clip voices.
use super::*;
use crate::model::{
    Draw, EventRef, HitValues, NO_PINS, OscArgument, Track, fire_key, no_references,
};
use crate::sender::hit_packet;

pub(super) struct Shot {
    pub at: Instant,
    pub track: TrackId,
    pub output: TrackId,
    pub event: EventRef,
    pub packet: OscPacket,
}

#[derive(Default)]
pub(super) struct Queue {
    shots: VecDeque<Shot>,
    /// How many times each event has been fired by hand, note or key since this scheduler took
    /// the set: a Triggers row's expressions draw from it (`Draw::fired`). Runtime only, so a
    /// load, which starts a new scheduler, starts every count again from 0.
    fires: HashMap<(TrackId, EventRef), u64>,
}

impl Queue {
    /// Capture current field values, paths, recipients and delays when the command arrives. Each
    /// path variable takes the value automation gives it now, else the stored value, for every
    /// output alike.
    pub fn fire(
        &mut self,
        (project, session): (&Project, u64),
        values: &super::values::Values,
        track: TrackId,
        event: &EventRef,
        now: Instant,
    ) {
        if !project.track_sends(track) {
            return;
        }
        let definitions = &project.definitions;
        let Some(owner) = project.track(track) else {
            return;
        };
        // One draw for every output, from the count before this fire. The count moves on only
        // for a fire that queued a send and drew (a message with an expression): a fire that
        // sends nothing spends no value of a `shuffle` round, and a plain event keeps no count.
        let count = self
            .fires
            .get(&(track, event.clone()))
            .copied()
            .unwrap_or(0);
        let fired = Draw::fired(project.random_seed, session, fire_key(track, event), count);
        let drew = std::cell::Cell::new(false);
        let draw = || {
            drew.set(true);
            fired
        };
        let queued = self.shots.len();
        let Some(mut message) = owner.event_message(definitions, event, &NO_PINS, draw) else {
            return;
        };
        // A Target's path variables, and the current values a Bang sends, are the Target's own.
        let target = || owner.target_view(definitions, event.device);
        if let Some(parameter) = &message.follows {
            let Some(target) = target() else {
                return;
            };
            let pins = super::following::sampled_pins(values, parameter, &target, &NO_PINS, now);
            let Some(pinned) = owner.event_message(definitions, event, &pins, draw) else {
                return;
            };
            message = pinned;
        }
        let arguments: Vec<OscArgument> = match message.values {
            HitValues::OnHit(fields) => {
                let Some(target) = target() else {
                    return;
                };
                fields
                    .iter()
                    .map(|field| target.current_argument(&event.key, field))
                    .collect()
            }
            HitValues::OnEvent(_) | HitValues::OnLane(..) => Vec::new(),
        };
        for output in project.routed_outputs(track).filter(|o| o.mixer.active) {
            let Some(address) = project.resolve_event_address(track, output.id, &message.piece)
            else {
                continue;
            };
            let offset = project.send_delay_ms(track, output.id);
            let Some(at) = delay::shift(now, offset.max(0.0)) else {
                continue;
            };
            // A fired row holds no reference (no track's Target stands behind a row).
            let Some(packet) = hit_packet(&message, &arguments, &address, draw, &no_references)
            else {
                continue;
            };
            let index = self.shots.partition_point(|shot| shot.at <= at);
            self.shots.insert(
                index,
                Shot {
                    at,
                    track,
                    output: output.id,
                    event: event.clone(),
                    packet,
                },
            );
        }
        if self.shots.len() > queued && drew.get() {
            self.fires.insert((track, event.clone()), count + 1);
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.shots.front().map(|shot| shot.at)
    }

    /// Every queued hit's due instant, earliest first.
    pub fn due_times(&self) -> impl Iterator<Item = Instant> + '_ {
        self.shots.iter().map(|shot| shot.at)
    }

    /// Cancel removed sources and recipients before a later edit can reuse their ids, and hits
    /// whose valve closed: a quick mute and unmute must not resurrect an old press.
    pub fn prune(&mut self, project: &Project) {
        // A removed event's count goes with it.
        self.fires
            .retain(|(track, event), _| project.event(*track, event).is_some());
        self.shots.retain(|shot| {
            project.event(shot.track, &shot.event).is_some()
                && project.track_sends(shot.track)
                && project
                    .destination(shot.output)
                    .is_some_and(Track::accepts_sends)
        });
    }

    /// Clip actions win ties; otherwise dispatch the earliest due one-shot.
    pub fn pop_due(&mut self, now: Instant, clip_at: Option<Instant>) -> Option<Shot> {
        let at = self.deadline()?;
        if at > now || clip_at.is_some_and(|clip| clip <= at) {
            return None;
        }
        self.shots.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Track 1 of the scheduler fixture with a Triggers list (device 50): `/r {rand(0, 127)}`
    /// (t1, which draws) and `/plain 1` (t2).
    fn with_list() -> (Project, TrackId, EventRef, EventRef) {
        let mut project = super::super::tests::project(0.0, true);
        let mut list = crate::model::TriggersDevice::default();
        for text in ["/r {rand(0, 127)}", "/plain 1"] {
            let row = crate::model::TriggerRow::parse(list.fresh_key(), "", text).unwrap();
            list.entries.push(row);
        }
        project.tracks[0].devices.push(crate::model::Device::new(
            crate::model::DeviceId(50),
            crate::model::DeviceKind::Triggers(list),
        ));
        let row = |key: &str| EventRef {
            device: crate::model::DeviceId(50),
            key: crate::model::EntryKey(key.into()),
        };
        let track = project.tracks[0].id;
        (project, track, row("t1"), row("t2"))
    }

    /// A fire spends a draw only when it queues a send that draws one: one that sends nothing
    /// (no output) leaves the count where it was, a row with no expression keeps no count, and
    /// a removed row's count goes at the next prune.
    #[test]
    fn only_a_sent_fire_that_draws_moves_its_rows_count_and_prune_drops_a_removed_rows() {
        let (mut project, track, drawn, plain) = with_list();
        let now = Instant::now();
        let mut queue = Queue::default();
        let count =
            |queue: &Queue, event: &EventRef| queue.fires.get(&(track, event.clone())).copied();
        let first = |queue: &mut Queue| {
            let OscPacket::Message(message) = queue.pop_due(now, None).unwrap().packet else {
                panic!("one message")
            };
            message.args
        };
        // Routed nowhere: nothing is queued and nothing counted.
        let route = project.tracks[0].route.clone();
        project.tracks[0].route = crate::model::Route::Outputs(vec![]);
        for _ in 0..3 {
            queue.fire((&project, 0), &Default::default(), track, &drawn, now);
        }
        assert!(queue.deadline().is_none());
        assert_eq!(count(&queue, &drawn), None);
        // Routed again, the first send draws what a fresh count draws.
        project.tracks[0].route = route;
        queue.fire((&project, 0), &Default::default(), track, &drawn, now);
        let mut fresh = Queue::default();
        fresh.fire((&project, 0), &Default::default(), track, &drawn, now);
        assert_eq!(first(&mut queue), first(&mut fresh));
        assert_eq!(count(&queue, &drawn), Some(1));
        queue.fire((&project, 0), &Default::default(), track, &plain, now);
        assert!(queue.pop_due(now, None).is_some(), "the plain row sends");
        assert_eq!(count(&queue, &plain), None, "and keeps no count");
        // The drawing row removed: its count goes with it.
        let crate::model::DeviceKind::Triggers(list) =
            &mut project.tracks[0].devices.last_mut().unwrap().kind
        else {
            unreachable!()
        };
        list.entries.remove(0);
        queue.prune(&project);
        assert!(queue.fires.is_empty());
    }

    #[test]
    fn queue_orders_fanout_keeps_equal_instants_and_captures_packets() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        other.delay_ms = -500.0;
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let mut queue = Queue::default();
        queue.fire(
            (&project, 0),
            &Default::default(),
            track,
            event.event().unwrap(),
            now,
        );
        queue.fire(
            (&project, 0),
            &Default::default(),
            track,
            event.event().unwrap(),
            now,
        );
        assert_eq!(queue.deadline(), Some(now));
        assert!(queue.pop_due(now, Some(now)).is_none(), "clips win ties");
        for _ in 0..2 {
            let shot = queue.pop_due(now, None).unwrap();
            assert_eq!(shot.output, TrackId(999));
            assert_eq!(shot.at, now);
        }
        let at = now + Duration::from_millis(200);
        assert_eq!(queue.deadline(), Some(at));
        assert!(queue.pop_due(at - Duration::from_nanos(1), None).is_none());
        project
            .event_def_mut(TrackId(1), event.event().unwrap())
            .unwrap()
            .path = crate::model::OscAddress::Absolute("/changed".into());
        project.tracks[0].delay_ms = 900.0;
        project.tracks[0].devices[0].active = false;
        project.tracks[0].route = crate::model::Route::Outputs(vec![]);
        queue.prune(&project);
        for _ in 0..2 {
            let shot = queue.pop_due(at, None).unwrap();
            assert_eq!(shot.output, first_output);
            assert_eq!(shot.at, at);
            let OscPacket::Message(message) = shot.packet else {
                panic!("one message")
            };
            assert_ne!(message.addr, "/changed");
        }
        assert!(queue.deadline().is_none());
    }

    #[test]
    fn prune_cancels_hits_whose_source_or_destination_closed_and_reopening_keeps_them_gone() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let at = now + Duration::from_millis(200);
        let mut queue = Queue::default();
        let close: [fn(&mut Project); 3] = [
            |p| p.tracks[0].mixer.active = false,
            |p| {
                let mut soloed = Track::new(TrackId(2), "Solo", p.scenes.len());
                soloed.mixer.solo = true;
                p.tracks.push(soloed);
            },
            |p| p.outputs[0].mixer.active = false,
        ];
        for (case, close) in close.into_iter().enumerate() {
            queue.fire(
                (&project, 0),
                &Default::default(),
                track,
                event.event().unwrap(),
                now,
            );
            let mut closed = project.clone();
            close(&mut closed);
            queue.prune(&closed);
            // Reopening at once finds the cancelled hits gone.
            queue.prune(&project);
            if case == 2 {
                // Only the closed destination's hit goes; the other output keeps its own.
                assert_eq!(queue.pop_due(at, None).unwrap().output, TrackId(999));
            }
            assert!(queue.deadline().is_none(), "case {case}");
        }
    }

    #[test]
    fn prune_cancels_removed_tracks_and_only_the_removed_fanout_recipient() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let mut queue = Queue::default();
        queue.fire(
            (&project, 0),
            &Default::default(),
            track,
            event.event().unwrap(),
            now,
        );
        project.outputs.remove(0);
        queue.prune(&project);
        let at = now + Duration::from_millis(200);
        assert_eq!(queue.deadline(), Some(at));
        assert_eq!(queue.pop_due(at, None).unwrap().output, TrackId(999));
        assert!(queue.deadline().is_none());

        queue.fire(
            (&project, 0),
            &Default::default(),
            track,
            event.event().unwrap(),
            now,
        );
        let removed = project.tracks.remove(0);
        queue.prune(&project);
        project.tracks.push(removed);
        queue.prune(&project);
        assert!(queue.deadline().is_none());
    }
}
