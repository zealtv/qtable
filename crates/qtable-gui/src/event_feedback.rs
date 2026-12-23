//! GUI acknowledgement of accepted manual event commands, independent of the input client, and of the
//! Triggers rows a clip fires, which the engine tells (`Engine::row_fires`).
use qtable_engine::model::{EventRef, MessageBlock, TrackId};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const FLASH: Duration = Duration::from_millis(150);
/// How long a list's scrollbar shows where a row fired (decided 2026-12-23).
const FADE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct State {
    /// When each event last fired, for as long as any light of it lasts.
    fired: HashMap<(TrackId, EventRef), Instant>,
    /// The Triggers rows whose last fire sent nothing, each with its lines as they stood then.
    failed: HashMap<EventRef, MessageBlock>,
}

impl State {
    pub(crate) fn fired(&mut self, track: TrackId, event: EventRef, now: Instant) {
        self.fired.retain(|_, at| *at + FADE > now);
        let at = self.fired.entry((track, event)).or_insert(now);
        *at = now.max(*at);
    }

    pub(crate) fn lit(&self, track: TrackId, event: &EventRef, now: Instant) -> bool {
        self.fired
            .get(&(track, event.clone()))
            .is_some_and(|at| *at + FLASH > now)
    }

    /// Each event whose light is still fading, and how strong it is: 1 through the flash, then down to 0.
    pub(crate) fn fading(&self, now: Instant) -> impl Iterator<Item = (&EventRef, f32)> {
        self.fired.iter().filter_map(move |((_, event), at)| {
            let since = now.saturating_duration_since(*at);
            let gone = since.saturating_sub(FLASH).as_secs_f32() / (FADE - FLASH).as_secs_f32();
            (gone < 1.0).then_some((event, 1.0 - gone))
        })
    }

    /// The last fire of the row `event`, whose lines are `block`, sent nothing.
    pub(crate) fn sent_nothing(&mut self, event: EventRef, block: MessageBlock) {
        self.failed.insert(event, block);
    }

    /// The row `event` sent, so what it did before is over.
    pub(crate) fn sent(&mut self, event: &EventRef) {
        self.failed.remove(event);
    }

    pub(crate) fn failed(&self, event: &EventRef) -> bool {
        self.failed.contains_key(event)
    }

    pub(crate) fn all_failed(&self) -> impl Iterator<Item = &EventRef> {
        self.failed.keys()
    }

    /// Keeps the marks of the rows that `lines` finds as they were when they failed.
    pub(crate) fn keep_failed<'a>(
        &mut self,
        lines: impl Fn(&EventRef) -> Option<&'a MessageBlock>,
    ) {
        (self.failed).retain(|event, block| lines(event).is_some_and(|now| now == block));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::model::{DeviceId, EntryKey};

    #[test]
    fn flashes_are_scoped_expire_and_retrigger_without_waiting_for_a_release() {
        let mut state = State::default();
        let event = EventRef {
            device: DeviceId(1),
            key: EntryKey("ping".into()),
        };
        let now = Instant::now();
        state.fired(TrackId(1), event.clone(), now);
        assert!(state.lit(TrackId(1), &event, now));
        assert!(!state.lit(TrackId(2), &event, now));
        assert!(!state.lit(TrackId(1), &event, now + FLASH));
        state.fired(TrackId(1), event.clone(), now + FLASH / 2);
        assert!(state.lit(TrackId(1), &event, now + FLASH));
        assert!(!state.lit(TrackId(1), &event, now + FLASH * 2));
        state.fired(TrackId(2), event, now + FADE * 2);
        assert_eq!(state.fired.len(), 1);
    }

    #[test]
    fn a_light_fades_out_within_a_second_and_an_older_fire_does_not_shorten_it() {
        let mut state = State::default();
        let event = EventRef {
            device: DeviceId(1),
            key: EntryKey("ping".into()),
        };
        let now = Instant::now();
        state.fired(TrackId(1), event.clone(), now);
        // A clip's hit, heard of late.
        state.fired(TrackId(1), event, now - FLASH);
        let strength = |after: Duration| {
            let light = state.fading(now + after).next();
            light.map(|(_, strength)| strength)
        };
        assert_eq!(strength(FLASH), Some(1.0));
        let half = strength(Duration::from_millis(500)).unwrap();
        assert!((0.4..0.7).contains(&half), "{half}");
        assert_eq!(strength(FADE), None);
    }
}
