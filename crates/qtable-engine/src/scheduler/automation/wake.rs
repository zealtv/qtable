//! Wake a frame only for a changing segment, a moving offset or the next envelope boundary.
use super::*;

impl Automation {
    pub fn next_frame(
        &self,
        target: &ParameterRef,
        from: Instant,
        delay_ms: f64,
    ) -> Option<Instant> {
        let musical = delay::shift(from, -delay_ms)?;
        let state = self.state(musical);
        let indexed = state.and_then(|state| state.parameters.get(target));
        let logged = !self.log.is_empty();
        // A write is due at its own instant, as a new state is.
        let written = indexed.filter(|_| logged).and_then(|indexed| {
            let targets = indexed.positions.iter().filter_map(|p| p.target);
            targets
                .filter_map(|target| self.log.next_after(target, musical))
                .min()
        });
        let offset = state
            .zip(indexed)
            .and_then(|(state, indexed)| self.next_offset(state, indexed, musical));
        let boundary = self.history.iter().find(|s| s.at > musical).map(|s| s.at);
        let change = state
            .zip(indexed)
            .and_then(|(state, indexed)| self.next_driven(state, indexed, musical));
        boundary
            .into_iter()
            .chain(written)
            .chain(change)
            .chain(offset)
            .min()
            .and_then(|at| delay::shift(at, delay_ms))
    }

    /// The first instant at or after `musical` at which what sets `indexed` may change, short of a new
    /// state: `musical`'s own while an envelope moves it.
    pub(super) fn next_set(
        &self,
        state: &State,
        indexed: &Driven,
        musical: Instant,
    ) -> Option<Instant> {
        let targets = indexed.positions.iter().filter_map(|p| p.target);
        let written = targets.filter_map(|target| self.log.next_after(target, musical));
        written
            .chain(self.next_driven(state, indexed, musical))
            .min()
    }

    /// The first instant at or after `musical` at which an envelope moves one of `indexed`'s arguments.
    fn next_driven(&self, state: &State, indexed: &Driven, musical: Instant) -> Option<Instant> {
        if indexed.fields.is_empty() || !state.clock.is_playing() {
            return None;
        }
        let logged = !self.log.is_empty();
        let ticks = state.clock.fractional_ticks_at(musical)?;
        let fields = indexed.fields.iter();
        fields
            .filter_map(|key| {
                let field = state.fields.get(key)?;
                let write = logged
                    .then(|| self.log.newest_of(key, state.folded, musical))
                    .flatten();
                Some((field, write.map(|write| write.ticks)))
            })
            .flat_map(|(field, written)| {
                field.drivers.iter().filter(move |driver| {
                    field
                        .overridden
                        .as_ref()
                        .is_none_or(|o| !o.voices.contains(&driver.voice))
                        && written.is_none_or(|ticks| driver.launch.0 as f64 > ticks)
                })
            })
            .filter_map(|driver| driver.next_change(ticks))
            .filter_map(|ticks| {
                if ticks <= state.clock.fractional_ticks_at(musical)? {
                    Some(musical)
                } else {
                    state.clock.instant_at(BeatTime(ticks.ceil() as u64))
                }
            })
            .min()
    }
}

/// Keep flat stretches out of the wake search, including an entirely flat envelope: for each of
/// the arguments the lane drives, the point pairs it moves between.
pub(super) fn changing_segments(reader: &LaneReader, points: &[Breakpoint]) -> Vec<Box<[usize]>> {
    let pairs = 0..points.len().saturating_sub(1);
    (0..reader.held().len())
        .map(|number| {
            let moves = |left: &usize| reader.moves(points, *left, number);
            pairs.clone().filter(moves).collect()
        })
        .collect()
}

/// Which of the arguments the lane drives read differently at the two ends of its loop, so that a
/// frame is due where that goes back. It stands as long as the driver does, so it is worked out with it.
pub(super) fn wraps(
    reader: &LaneReader,
    points: &[Breakpoint],
    region: crate::model::region::Region,
) -> [bool; MAX_LANE_NUMBERS] {
    if !region.looping {
        return [false; MAX_LANE_NUMBERS];
    }
    let at = |marker: BeatTime| reader.sent(points, marker.0 as f64);
    let (start, end) = (at(region.loop_start), at(region.loop_end));
    start.zip(end).map_or([false; MAX_LANE_NUMBERS], |(a, b)| {
        let held = reader.held().len();
        std::array::from_fn(|i| i < held && reader.apart(a[i], b[i], i))
    })
}

#[cfg(test)]
thread_local! {
    static SEARCH_COST: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
}
#[cfg(test)]
impl Automation {
    pub fn take_wake_search_cost() -> [usize; 2] {
        SEARCH_COST.with(|cost| cost.replace([0; 2]))
    }
}

impl Driver {
    fn next_change(&self, ticks: f64) -> Option<f64> {
        if self.end.is_some_and(|end| ticks > end.0 as f64) {
            return None;
        }
        let launch = self.launch.0 as f64;
        if ticks <= launch {
            return Some(launch);
        }
        let timeline = self.timeline();
        let cycle = timeline.fractional_pass(ticks);
        let mut next: Option<f64> = None;
        let mut offer = |at: f64| {
            if at >= ticks && self.end.is_none_or(|end| at <= end.0 as f64) {
                next = Some(next.map_or(at, |old| old.min(at)));
            }
        };
        let points = &self.envelope().points;
        let changes = &self.changes[self.number];
        let discrete = self.axis() == Axis::Discrete;
        for pass in [cycle, cycle + 1.0] {
            let (start, end) = timeline.content_bounds(pass);
            let base = timeline.fractional_time_at(start, pass);
            if pass > 0.0 && self.wraps[self.number] {
                offer(base);
            }
            // The first changing pair whose endpoint has not passed is sufficient:
            // all later pairs start at or after it. A ramp excludes its right endpoint;
            // a discrete change or same-time jump includes it, as the original scan did.
            let right = changes.partition_point(|&i| {
                #[cfg(test)]
                SEARCH_COST.with(|cost| {
                    let [search, pairs] = cost.get();
                    cost.set([search + 1, pairs]);
                });
                let left = timeline.fractional_time_at(points[i].time.max(start), pass);
                let right = timeline.fractional_time_at(points[i + 1].time, pass);
                if discrete || left == right {
                    right < ticks
                } else {
                    right <= ticks
                }
            });
            if let Some(&i) = changes.get(right) {
                #[cfg(test)]
                SEARCH_COST.with(|cost| {
                    let [search, pairs] = cost.get();
                    cost.set([search, pairs + 1]);
                });
                let left = timeline.fractional_time_at(points[i].time.max(start), pass);
                let right = timeline.fractional_time_at(points[i + 1].time, pass);
                if points[i].time <= end && points[i + 1].time >= start {
                    if discrete || points[i].time == points[i + 1].time {
                        if points[i + 1].time <= end {
                            offer(right);
                        }
                    } else if points[i].time < end {
                        let end_tick = timeline.fractional_time_at(end, pass);
                        if ticks < right.min(end_tick) {
                            offer(left.max(ticks));
                        }
                    }
                }
            }
        }
        // A final frame reaches an endpoint even if the preceding frame was before it.
        if let Some(end) = self.end {
            offer(end.0 as f64);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Frozen pre-M6 scan: oracle for preserving wake deadlines.
    impl Driver {
        fn linear_next_change(&self, ticks: f64) -> Option<f64> {
            if self.end.is_some_and(|end| ticks > end.0 as f64) {
                return None;
            }
            let launch = self.launch.0 as f64;
            if ticks <= launch {
                return Some(launch);
            }
            let length = self.clip().length().0 as f64;
            let cycle = ((ticks - self.origin.beat().0 as f64) / length)
                .floor()
                .max(0.0);
            let mut next: Option<f64> = None;
            let mut offer = |at: f64| {
                if at >= ticks && self.end.is_none_or(|end| at <= end.0 as f64) {
                    next = Some(next.map_or(at, |old| old.min(at)));
                }
            };
            let points = &self.envelope().points;
            for pass in [cycle, cycle + 1.0] {
                let base = self.origin.beat().0 as f64 + pass * length;
                if self.clip().looping && points.first()?.value != points.last()?.value {
                    offer(base);
                }
                for pair in points.windows(2) {
                    if pair[0].value == pair[1].value {
                        continue;
                    }
                    let left = base + pair[0].time.0 as f64;
                    let right = base + pair[1].time.0 as f64;
                    if self.axis() == Axis::Discrete || left == right {
                        offer(right);
                    } else if ticks < right {
                        offer(left.max(ticks));
                    }
                }
            }
            // A final frame reaches an endpoint even if the preceding frame was before it.
            if let Some(end) = self.end {
                offer(end.0 as f64);
            }
            next
        }
    }

    #[test]
    fn indexed_wakes_match_the_original_scan_at_boundaries_and_flat_stretches() {
        // All combinations include flat pairs, ramps, reversals and duplicate-time jumps.
        for times in [
            &[0][..],
            &[10][..],
            &[0, 40][..],
            &[0, 10, 20, 30][..],
            &[10, 20, 20, 30][..],
            &[0, 0, 30, 40][..],
            &[0, 20, 40, 40][..],
        ] {
            for values in 0..3_u32.pow(times.len() as u32) {
                let points: Vec<_> = times
                    .iter()
                    .enumerate()
                    .map(|(i, &time)| {
                        Breakpoint::new(BeatTime(time), ((values / 3_u32.pow(i as u32)) % 3) as f64)
                            .curved(0.5)
                    })
                    .collect();
                for looping in [false, true] {
                    let mut project = super::super::super::tests::project(0.0, looping);
                    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
                    clip.end = BeatTime(40);
                    clip.loop_end = BeatTime(40);
                    clip.lanes = vec![Lane::Envelope(AutomationEnvelope {
                        region: None,
                        target: ArgumentRef::probe_level(TrackId(1)),
                        points: points.clone(),
                    })];
                    let project = Arc::new(project);
                    for axis in [Axis::Continuous, Axis::Stepped, Axis::Discrete] {
                        for end in [None, Some(BeatTime(47)), Some(BeatTime(85))] {
                            let target = ArgumentRef::probe_level(TrackId(1));
                            let track = &project.tracks[0];
                            let mut lane =
                                track.lane_numbers(&project.definitions, &target).unwrap();
                            lane.numbers[0].axis = axis;
                            let reader = LaneReader::new(lane.numbers, &points);
                            let lane = Arc::new(LaneDriver {
                                voice: 1,
                                project: Arc::clone(&project),
                                track: 0,
                                slot: 0,
                                lane: 0,
                                launch: BeatTime(9),
                                origin: BeatTime(5).into(),
                                continuation: None,
                                end,
                                changes: changing_segments(&reader, &points),
                                wraps: wraps(
                                    &reader,
                                    &points,
                                    project.tracks[0].clip(0).unwrap().region().normalised(),
                                ),
                                reader,
                            });
                            let driver = Driver { lane, number: 0 };
                            for half_tick in 0..260 {
                                let ticks = half_tick as f64 / 2.0;
                                assert_eq!(
                                    driver.next_change(ticks),
                                    driver.linear_next_change(ticks),
                                    "times={times:?} values={values} looping={looping} axis={axis:?} end={end:?} ticks={ticks}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
