//! Static source-to-launch projection for unlinked overview curves.
use super::*;

impl EnvelopeRow {
    /// Static launch-time projection for the read-only overview, on the clip's content axis.
    /// It holds at End for a one-shot and includes both sides of each wrap/jump.
    /// The editor's own lane view continues to draw editable source coordinates.
    pub(crate) fn overview_samples(
        &self,
        start: BeatTime,
        length: BeatTime,
        pixels: f32,
    ) -> Vec<(f64, f64)> {
        let Some(region) = self.region.map(|r| r.normalised()) else {
            return self.samples(length, length.0 as f64 / f64::from(pixels).max(1.0));
        };
        let end = length.0.saturating_sub(start.0) as f64;
        let limit = region.limit().0;
        let first = region.first_length() as f64;
        let period = region.period() as f64;
        let mut times = vec![0.0, end];
        let step = (end / f64::from(pixels).max(1.0)).max(1.0);
        let mut tick = step;
        while tick < end {
            times.push(tick);
            tick += step;
        }
        let mut boundaries = vec![first];
        for point in &self.points {
            let t = point.time.0;
            if t >= region.start.0 && t <= limit {
                boundaries.push((t - region.start.0) as f64);
            }
        }
        if region.looping {
            // At subpixel loop lengths the pixel sampling is the useful representation;
            // avoid work proportional to an arbitrarily long editor span.
            let passes = ((end - first).max(0.0) / period)
                .ceil()
                .min(f64::from(pixels).max(1.0)) as usize;
            for pass in 0..=passes {
                let base = first + pass as f64 * period;
                boundaries.push(base);
                for point in &self.points {
                    if point.time >= region.loop_start && point.time < region.loop_end {
                        boundaries.push(base + (point.time.0 - region.loop_start.0) as f64);
                    }
                }
            }
        }
        for t in boundaries.into_iter().filter(|t| *t >= 0.0 && *t <= end) {
            if t > 0.0 {
                times.push(t - 0.001);
            }
            times.push(t);
        }
        times.sort_by(f64::total_cmp);
        times.dedup();
        let reader = self.row.reader(&self.points, self.row.line_axis());
        times
            .into_iter()
            .filter_map(|elapsed| {
                // The engine's own mapping, as one launch: a one-shot holds at End after one pass.
                let content = region.position_after(elapsed, 1);
                let values = reader.read(&self.points, content)?;
                Some((start.0 as f64 + elapsed, values[self.row.number]))
            })
            .collect()
    }

    /// Where the overview draws the lane's own content `position`: its first pass from the
    /// clip's Start, or for a looped intro's skipped part, its first repeat.
    pub(crate) fn overview_time(&self, start: BeatTime, position: BeatTime) -> BeatTime {
        let Some(region) = self.region.map(|r| r.normalised()) else {
            return position;
        };
        let elapsed = if position >= region.start {
            region.elapsed_at(position.min(region.limit()), 0)
        } else if region.looping && position >= region.loop_start {
            region.elapsed_at(position, 1)
        } else {
            None
        }
        .unwrap_or(0);
        BeatTime(start.0 + elapsed)
    }

    /// The lane's own time that plays at `ticks` of the clip's, launched at its `start`.
    pub(crate) fn overview_position(&self, start: BeatTime, ticks: f64) -> Option<f64> {
        let Some(region) = self.region.map(|r| r.normalised()) else {
            return Some(ticks);
        };
        let elapsed = ticks - start.0 as f64;
        (elapsed >= 0.0).then(|| region.position_after(elapsed, 1))
    }

    /// The area between the lines of a span's two numbers, where `overview_polyline` draws them.
    pub(crate) fn overview_band(&self, start: BeatTime, lane: &PointLane) -> Path {
        let line = |number: usize| {
            let row = self.on(number);
            row.overview_samples(start, lane.length(), lane.plot.width)
        };
        super::outline(line(1), line(0), |ticks, value| {
            Point::new(lane.time.x_at(ticks), lane.y(value))
        })
    }

    pub(crate) fn overview_polyline(&self, start: BeatTime, lane: &PointLane) -> Path {
        let samples = self.overview_samples(start, lane.length(), lane.plot.width);
        Path::new(|path| {
            for (index, (ticks, value)) in samples.into_iter().enumerate() {
                let at = Point::new(lane.time.x_at(ticks), lane.y(value));
                if index == 0 {
                    path.move_to(at);
                } else {
                    path.line_to(at);
                }
            }
        })
    }
}
