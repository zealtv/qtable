//! Half Speed and Double Speed on a clip that plays: it goes on from the same point of its content.
//!
//! What the clip has played is scaled as its times were, about the beat of the change, and its
//! origins move to fit. Every marker scales exactly, or the edit was refused, so the nth hit since the
//! launch is the same hit before and after: each output's cursor stands as it is, and no hit goes
//! twice or is lost. The launch itself doesn't move, nor what counts real beats from it.
use super::timeline::{Continuation, Origin};
use super::*;
use crate::ingress::ClipSpeed;
use crate::model::{ArgumentRef, AutomationEnvelope, Clip, Lane};

/// A hit near the playhead when the speed changed: one it had passed that a late output has still to
/// send, or one still to come that an early output has sent.
#[derive(Clone, Copy, Debug)]
pub(super) struct Kept {
    cursor: u64,
    /// The beat it fell on and the clip's time then, for one the playhead has passed: it goes when it
    /// would have gone, and says what it would have said.
    fell: Option<(BeatTime, u64)>,
    /// The beat it was to fall on when its chance and its random numbers were first drawn, so that
    /// every output gets the same ones.
    drawn: BeatTime,
}

/// Where a voice plays one hit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// Its place in the clip's `events`.
    pub index: usize,
    pub beat: BeatTime,
    /// The clip's time at `beat`, in ticks since it was launched.
    pub elapsed: u64,
    /// The beat its random numbers are drawn from: `beat`, but for a hit `Kept` for them.
    pub drawn: BeatTime,
    /// Where it lies on the voice's timeline now, to count the hits before it: `beat`, but for one that
    /// fell before the speed changed.
    pub at: Origin,
}

impl Voice {
    /// The hit at `cursor` on `timeline`, this voice's own for `clip`.
    pub(super) fn place(&self, clip: &Clip, timeline: Timeline, cursor: u64) -> Option<Place> {
        let (index, at) = timeline.event_from(clip, &self.order, cursor)?;
        let kept = self.kept_at(cursor);
        let (beat, elapsed) = match kept.and_then(|kept| kept.fell) {
            Some(fell) => fell,
            None => at.plus(0).map(|beat| (beat, timeline.elapsed(beat)))?,
        };
        Some(Place {
            index,
            beat,
            elapsed,
            drawn: kept.map_or(beat, |kept| kept.drawn),
            at,
        })
    }

    fn kept_at(&self, cursor: u64) -> Option<&Kept> {
        // They follow on from one another.
        let first = self.kept.first()?;
        let at = usize::try_from(cursor.checked_sub(first.cursor)?).ok()?;
        self.kept.get(at)
    }

    /// How many hits came before `beat`: `count` by the clip's own times now, but those the playhead had
    /// passed when the speed changed by the beats they fell on.
    pub(super) fn passed_by(&self, beat: BeatTime, count: u64) -> u64 {
        let kept = self.kept.iter();
        let passed = kept.map_while(|kept| Some((kept.cursor, kept.fell?.0)));
        let mut last = None;
        for (cursor, at) in passed {
            if at >= beat {
                return cursor;
            }
            last = Some(cursor);
        }
        last.map_or(count, |last| count.max(last + 1))
    }

    /// Let go of what is kept once every output has gone past it, and the hits that write have run.
    pub(super) fn forget_kept(&mut self, clip: &Clip) {
        let Some(last) = self.kept.last().map(|kept| kept.cursor) else {
            return;
        };
        let ran = |place: Place| self.runs.has_run(place.beat);
        if self.cursor > last && self.place(clip, self.timeline(clip), last).is_none_or(ran) {
            self.kept.clear();
        }
    }
}

/// Times scaled by a power of two, as `Clip::at_speed` scales them: rounded down to a tick.
#[derive(Clone, Copy)]
struct Times {
    doublings: i32,
}

impl Times {
    fn of(self, ticks: u64) -> Option<u64> {
        let by = self.doublings.unsigned_abs();
        if self.doublings < 0 {
            return Some(ticks.checked_shr(by).unwrap_or(0));
        }
        ticks.checked_mul(1_u64.checked_shl(by)?)
    }

    /// `region` scaled, where each marker scales exactly.
    fn region(self, region: Region) -> Option<Region> {
        let back = Self {
            doublings: -self.doublings,
        };
        let marker = |at: BeatTime| {
            let scaled = self.of(at.0)?;
            (back.of(scaled)? == at.0).then_some(BeatTime(scaled))
        };
        Some(Region {
            start: marker(region.start)?,
            end: marker(region.end)?,
            loop_start: marker(region.loop_start)?,
            loop_end: marker(region.loop_end)?,
            looping: region.looping,
        })
    }

    /// Whether `new` is `old` with its times scaled so. Of its hits and points only the number is
    /// asked: the update says the rest (`ClipSpeed`).
    fn fit(self, old: &Clip, new: &Clip) -> bool {
        let same = |a: &AutomationEnvelope, b: &AutomationEnvelope| {
            a.target == b.target
                && a.points.len() == b.points.len()
                && a.region.map(|region| self.region(region)) == b.region.map(Some)
        };
        let (mut before, mut after) = (envelopes(old), envelopes(new));
        self.region(old.region()) == Some(new.region())
            && old.events.len() == new.events.len()
            && before.by_ref().zip(after.by_ref()).all(|(a, b)| same(a, b))
            && before.next().is_none()
            && after.next().is_none()
    }

    /// `origin`, of what had played until `still`, so that it has played as much of its content by `now`.
    fn origin(self, origin: Origin, still: BeatTime, now: BeatTime) -> Option<Origin> {
        Some(Origin::before(now, self.of(origin.until(still))?))
    }

    /// `c`, whose run counted from `was` and now does from `is`.
    fn continuation(self, c: Continuation, was: Origin, is: Origin) -> Option<Continuation> {
        Some(Continuation {
            at: is.later(self.of(c.at.since(was))?)?,
            position: BeatTime(self.of(c.position.0)?),
            previous: self.region(c.previous)?,
        })
    }

    /// The origins and continuations of `voice`, which plays `old`, as of `now`; None where one has no place.
    fn places(self, voice: &Voice, old: &Clip, now: BeatTime) -> Option<Places> {
        // A clip that has ended by itself stays at its end, and its lanes where they were then.
        let end = (!old.looping).then(|| voice.timeline(old).pass_end());
        let still = end.flatten().map_or(now, |end| end.min(now));
        let origin = self.origin(voice.origin, still, now)?;
        let lanes = &voice.envelope_origins;
        let envelope_origins: HashMap<_, _> = lanes
            .iter()
            .map(|(lane, at)| Some((lane.clone(), self.origin(*at, still, now)?)))
            .collect::<Option<_>>()?;
        let envelope_continuations = voice
            .envelope_continuations
            .iter()
            .map(|(lane, c)| {
                let was = lanes.get(lane).unwrap_or(&voice.origin);
                let is = envelope_origins.get(lane).unwrap_or(&origin);
                Some((lane.clone(), self.continuation(*c, *was, *is)?))
            })
            .collect::<Option<_>>()?;
        Some(Places {
            origin,
            // The beats a Linked follow action counts go on past the end.
            linked_from: self.origin(voice.linked_from, now, now)?,
            continuation: match voice.continuation {
                Some(c) => Some(self.continuation(c, voice.origin, origin)?),
                None => None,
            },
            envelope_origins,
            envelope_continuations,
        })
    }
}

/// Where a voice and its Unlinked lanes count from: the fields of `Voice` by these names.
struct Places {
    origin: Origin,
    linked_from: Origin,
    continuation: Option<Continuation>,
    envelope_origins: HashMap<ArgumentRef, Origin>,
    envelope_continuations: HashMap<ArgumentRef, Continuation>,
}

fn envelopes(clip: &Clip) -> impl Iterator<Item = &AutomationEnvelope> {
    clip.lanes.iter().filter_map(Lane::envelope)
}

/// How many times the times of `clip` on `track` doubled in this update, where its speed changed.
pub(super) fn doublings(speeds: &[ClipSpeed], track: TrackId, clip: ClipId) -> Option<i32> {
    speeds
        .iter()
        .find(|speed| speed.track == track && speed.clip == clip)
        .map(|speed| speed.doublings)
        .filter(|&doublings| doublings != 0)
}

/// `order`, of the hits of `old`, as the same hits of `new`. Rounding can bring hits of two lanes to
/// one tick; they go on in the order they had, so that a cursor between them still parts those sent
/// from those to come. None where that isn't the order of their times.
fn carried_order(old: &Clip, new: &Clip, order: &[usize]) -> Option<Vec<usize>> {
    // Scaling keeps the hits in the order of their times, whichever clip stores them so.
    let by_time = |clip: &Clip| {
        let mut hits: Vec<usize> = (0..clip.events.len()).collect();
        hits.sort_by_key(|&i| clip.events[i].position);
        hits
    };
    let mut now = vec![0; new.events.len()];
    for (was, is) in by_time(old).into_iter().zip(by_time(new)) {
        now[was] = is;
    }
    let order: Vec<usize> = order.iter().map(|&was| now[was]).collect();
    order
        .is_sorted_by_key(|&i| new.events[i].position)
        .then_some(order)
}

impl Planner {
    /// Keep `voice` on its place in `new`, which is `old` with its times doubled `doublings` times, as
    /// of the beat `now`. False, with nothing changed, where the two don't fit that: the voice is then
    /// rebased as for any other edit.
    pub(super) fn keep_place(
        &self,
        voice: &mut Voice,
        project: &Project,
        (old, new): (&Clip, &Clip),
        doublings: i32,
        now: BeatTime,
    ) -> bool {
        let times = Times { doublings };
        if !times.fit(old, new) {
            return false;
        }
        // One cut off has moved no further since, and what its late outputs have still to send
        // comes before that. With the transport stopped too, a cutoff that has come has its instant.
        let now = match voice.cutoff {
            Some(end) if end < now || voice.cutoff_deadline.is_some() => end,
            _ => now,
        };
        let Some(places) = times.places(voice, old, now) else {
            return false;
        };
        let kept = self.kept_hits(voice, old, now);
        // The hits that write before `now` have run, and any later one that the voice has moved past.
        let ran = voice.runs.ran_by(now);
        let ran = voice
            .timeline(old)
            .dispatched_events(old, voice.runs.order(), ran);

        voice.origin = places.origin;
        voice.linked_from = places.linked_from;
        voice.continuation = places.continuation;
        voice.envelope_origins = places.envelope_origins;
        voice.envelope_continuations = places.envelope_continuations;
        voice.kept = kept;
        let mut order = rebase::event_order(project, voice.track, new);
        if rebase::stacks_lanes(new, &order)
            && let Some(carried) = carried_order(old, new, &voice.order)
        {
            order = carried;
        }
        voice.order = order;
        voice.lane_orders = rebase::lane_orders(project.track(voice.track), new, &voice.order);
        let timeline = voice.timeline(new);
        voice.runs.rescale(
            (project.track(voice.track), new, &voice.order),
            |order| {
                let last = ran.checked_sub(1)?;
                Some(timeline.event_at(new, order, last)?.1)
            },
            now,
        );
        voice.forget_kept(new);
        true
    }

    /// The hits of `voice` that some output has sent, or has still to send, on the other side of `now`
    /// than their beat, and the one before them.
    fn kept_hits(&self, voice: &Voice, clip: &Clip, now: BeatTime) -> Vec<Kept> {
        let cursors = self
            .project
            .sending_outputs(voice.track)
            .map(|output| voice.output_cursors.get(&output.id).copied())
            .map(|cursor| cursor.unwrap_or(voice.cursor));
        let (first, last) = cursors.fold((u64::MAX, 0), |(first, last), cursor| {
            (first.min(cursor), last.max(cursor))
        });
        if first > last {
            return Vec::new();
        }
        let timeline = voice.timeline(clip);
        let passed = timeline.dispatched_events(clip, &voice.order, now);
        // The last one gone is kept too, since an edit asks when it fell, unless it has come to lie
        // before beat 0 with nothing kept of it.
        let first = first.min(passed);
        let before = first.checked_sub(1);
        let before = before.filter(|&cursor| voice.place(clip, timeline, cursor).is_some());
        (before.unwrap_or(first)..)
            .map_while(|cursor| {
                let place = voice.place(clip, timeline, cursor)?;
                let behind = place.beat <= now;
                (behind || cursor < last).then(|| Kept {
                    cursor,
                    fell: behind.then_some((place.beat, place.elapsed)),
                    drawn: place.drawn,
                })
            })
            .collect()
    }
}
