//! Track-local clip automation, in argument control units.
use super::curve_fit::{Fit, Part, bend, power};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArgumentRef {
    pub device: DeviceRef,
    pub parameter: ParameterKey,
    pub field: FieldKey,
}
impl ArgumentRef {
    pub fn on(&self, track: TrackId) -> FieldRef {
        FieldRef {
            parameter: ParameterRef {
                track,
                device: self.device,
                key: self.parameter.clone(),
            },
            field: self.field.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Continuous,
    Stepped,
    Discrete,
}

/// A point of an envelope: a time and what the lane's control holds there, one number or several.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Breakpoint {
    pub time: BeatTime,
    /// The control's number, or the first of several.
    pub value: f64,
    /// How the line to the next point is paced, for every number alike.
    #[serde(default, skip_serializing_if = "zero")]
    pub curve: f32,
    /// The control's other numbers in order (`LaneNumbers`): empty on a lane of one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rest: Vec<f64>,
    #[serde(default, skip_serializing_if = "Way::is_plain")]
    pub way: Way,
}

/// How a control of several numbers passes through a point or goes on from it, where its kind gives a
/// choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// The kind's own way: for a place a corner, with straight lines on both sides; for a colour
    /// Direct, a blend whose steps look even (Oklab).
    #[default]
    Plain,
    /// A curve through the point, shaped by its neighbours.
    Smooth,
    /// From here to the next colour, red, green and blue each go on a line of their own.
    Rgb,
    /// From here to the next colour, hue goes round the wheel the nearer way.
    WheelShort,
    /// The same the other way round. To the same hue it is one whole turn.
    WheelLong,
}
impl Way {
    fn is_plain(&self) -> bool {
        *self == Self::Plain
    }
}
fn zero(value: &f32) -> bool {
    *value == 0.0
}
impl Breakpoint {
    /// A point at `time` holding `value`, with a straight line to the next.
    pub fn new(time: BeatTime, value: f64) -> Self {
        Self {
            time,
            value,
            curve: 0.0,
            rest: Vec::new(),
            way: Way::Plain,
        }
    }

    /// This point with the control's `rest`, the numbers after its first.
    pub fn with_rest(self, rest: impl Into<Vec<f64>>) -> Self {
        Self {
            rest: rest.into(),
            ..self
        }
    }

    pub fn smooth(self) -> Self {
        Self {
            way: Way::Smooth,
            ..self
        }
    }

    /// Everything the point holds, in the control's order.
    pub fn numbers(&self) -> impl ExactSizeIterator<Item = f64> + DoubleEndedIterator + '_ {
        (0..self.rest.len() + 1).map(|index| self.number(index))
    }

    /// The control's number at `index`, which the point must hold.
    pub fn number(&self, index: usize) -> f64 {
        match index {
            0 => self.value,
            _ => self.rest[index - 1],
        }
    }

    pub fn number_mut(&mut self, index: usize) -> &mut f64 {
        match index {
            0 => &mut self.value,
            _ => &mut self.rest[index - 1],
        }
    }

    /// This point with the line to the next one bent by `curve`.
    pub fn curved(self, curve: f32) -> Self {
        Self { curve, ..self }
    }

    /// The line's value at `ticks` on the segment from this point to `next`, by this point's
    /// curve; held to the segment's ends.
    pub fn towards(&self, next: &Breakpoint, ticks: f64) -> f64 {
        self.value + (next.value - self.value) * self.pace(next, ticks)
    }

    /// How far along the way from this point to `next` the line stands at `ticks`, 0 to 1, by
    /// this point's curve.
    pub fn pace(&self, next: &Breakpoint, ticks: f64) -> f64 {
        let f = ((ticks - self.time.ticks() as f64)
            / (next.time.ticks() - self.time.ticks()) as f64)
            .clamp(0.0, 1.0);
        bend(f, self.curve)
    }
}

/// The curve for the part of a segment after `fraction` of it, where the segment has `curve`.
/// The part before keeps `curve` exactly (a power curve cut short is the same power curve).
/// The part after is no power curve, so this picks the curve that keeps it closest: within 3%
/// of the segment's value range at the extreme curves, 2.2% for |curve| <= 0.5
/// (`curve_after_stays_close_to_the_cut_segment`).
pub fn curve_after(curve: f32, fraction: f64) -> f32 {
    let k = power(curve);
    let fraction = fraction.clamp(0.0, 1.0);
    let start = fraction.powf(k);
    let span = 1.0 - start;
    if span <= 1e-9 {
        return 0.0;
    }
    if curve == 0.0 || fraction == 0.0 {
        return curve;
    }
    let places: [f64; 33] = std::array::from_fn(|i| i as f64 / 32.0);
    let risen = places.map(|g| ((fraction + (1.0 - fraction) * g).powf(k) - start) / span);
    Fit {
        places: &places,
        parts: vec![Part { rise: 1.0, risen }],
    }
    .nearest()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationEnvelope {
    pub target: ArgumentRef,
    pub points: Vec<Breakpoint>,
    /// None follows the clip; Some carries an independent envelope timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<region::Region>,
}
impl AutomationEnvelope {
    /// The first number at `ticks`, worked out apart from `LaneReader`, for the tests to hold that
    /// against. Everything else reads a lane through the reader, which knows every number a point
    /// holds and the way through it.
    #[cfg(any(test, feature = "test-kinds"))]
    pub fn value_at(&self, ticks: f64, axis: Axis) -> Option<f64> {
        let first = self.points.first()?;
        let right = self
            .points
            .partition_point(|p| p.time.ticks() as f64 <= ticks);
        let value = if right == 0 {
            first.value
        } else {
            let left = &self.points[right - 1];
            match self.points.get(right) {
                Some(next) if axis != Axis::Discrete => left.towards(next, ticks),
                _ => left.value,
            }
        };
        Some(if axis == Axis::Stepped {
            value.round()
        } else {
            value
        })
    }
    pub fn validate(&self) -> ModelResult {
        if let Some(region) = self.region {
            region.validate()?;
        }
        Self::validate_points(&self.points)
    }

    pub(crate) fn validate_points(points: &[Breakpoint]) -> ModelResult {
        for (i, p) in points.iter().enumerate() {
            require(
                p.numbers().all(f64::is_finite),
                "envelope value must be finite",
            )?;
            require(
                p.curve.is_finite() && (-1.0..=1.0).contains(&p.curve),
                "envelope curvature must be in -1..1",
            )?;
            require(
                i == 0 || points[i - 1].time <= p.time,
                "envelope points must be sorted",
            )?;
            require(
                i < 2 || points[i - 2].time != p.time,
                "at most two envelope points may share a time",
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Lane {
    Events(EventLane),
    Message(MessageLane),
    Envelope(AutomationEnvelope),
}
impl Lane {
    pub fn message(&self) -> Option<&MessageLane> {
        match self {
            Self::Message(lane) => Some(lane),
            _ => None,
        }
    }
    pub fn event(&self) -> Option<&EventLane> {
        match self {
            Self::Events(lane) => Some(lane),
            _ => None,
        }
    }
    pub fn event_mut(&mut self) -> Option<&mut EventLane> {
        match self {
            Self::Events(lane) => Some(lane),
            _ => None,
        }
    }
    pub fn envelope(&self) -> Option<&AutomationEnvelope> {
        match self {
            Self::Envelope(lane) => Some(lane),
            _ => None,
        }
    }
}
impl From<EventLane> for Lane {
    fn from(lane: EventLane) -> Self {
        Self::Events(lane)
    }
}

impl Track {
    /// Number of clips and points using this argument, including empty envelope lanes. A lane of a
    /// control that takes several arguments uses each of them.
    pub fn field_uses(&self, definitions: &Definitions, target: &ArgumentRef) -> (usize, usize) {
        let uses = |lane: &AutomationEnvelope| {
            lane.target == *target
                || self
                    .lane_numbers(definitions, &lane.target)
                    .is_ok_and(|held| held.arguments.contains(target))
        };
        self.slots
            .iter()
            .filter_map(|s| s.clip.as_ref())
            .flat_map(|c| c.lanes.iter().filter_map(Lane::envelope))
            .filter(|e| uses(e))
            .fold((0, 0), |(clips, points), e| {
                (clips + 1, points + e.points.len())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_after_stays_close_to_the_cut_segment() {
        // A 0 -> 1 segment cut at `cut`: the fitted rest against the true curve, as a share
        // of the whole segment's value range.
        let mut worst: f64 = 0.0;
        for c in -10..=10 {
            let curve = c as f32 / 10.0;
            let whole = envelope(&[(0, 0.0, curve), (1000, 1.0, 0.0)]);
            for cut in (50..1000).step_by(50) {
                let at = whole.value_at(cut as f64, Axis::Continuous).unwrap();
                let rest = envelope(&[
                    (cut, at, curve_after(curve, cut as f64 / 1000.0)),
                    (1000, 1.0, 0.0),
                ]);
                for t in (cut..=1000).step_by(10) {
                    let error = (rest.value_at(t as f64, Axis::Continuous).unwrap()
                        - whole.value_at(t as f64, Axis::Continuous).unwrap())
                    .abs();
                    worst = worst.max(error);
                }
            }
        }
        assert!(worst < 0.03, "{worst}");
        // An uncut or straight segment keeps its curve.
        assert_eq!(curve_after(0.6, 0.0), 0.6);
        assert_eq!(curve_after(0.0, 0.5), 0.0);
    }
    fn envelope(points: &[(u64, f64, f32)]) -> AutomationEnvelope {
        AutomationEnvelope {
            region: None,
            target: ArgumentRef::probe_level(TrackId(1)),
            points: points
                .iter()
                .map(|&(t, value, curve)| Breakpoint::new(BeatTime(t), value).curved(curve))
                .collect(),
        }
    }
    #[test]
    fn interpolation_extrapolation_jumps_and_axes() {
        let e = envelope(&[
            (100, 0.0, 0.0),
            (200, 1.0, 0.0),
            (200, 0.25, 0.0),
            (300, 0.75, 0.0),
        ]);
        e.validate().unwrap();
        for (t, expected) in [
            (0.0, 0.0),
            (150.0, 0.5),
            (199.0, 0.99),
            (200.0, 0.25),
            (250.0, 0.5),
            (400.0, 0.75),
        ] {
            assert_eq!(e.value_at(t, Axis::Continuous), Some(expected));
        }
        assert_eq!(e.value_at(175.0, Axis::Discrete), Some(0.0));
        assert_eq!(e.value_at(175.0, Axis::Stepped), Some(1.0));
        assert_eq!(envelope(&[]).value_at(0.0, Axis::Continuous), None);
        let curved = envelope(&[(0, 0.0, 1.0), (100, 1.0, 0.0)]);
        assert_eq!(
            curved.value_at(50.0, Axis::Continuous),
            Some(0.5_f64.powi(16))
        );
        let fast = envelope(&[(0, 0.0, -1.0), (100, 1.0, 0.0)]);
        assert_eq!(
            fast.value_at(50.0, Axis::Continuous),
            Some(0.5_f64.powf(1.0 / 16.0))
        );
    }
    #[test]
    fn malformed_points_are_rejected() {
        for points in [
            vec![(2, 0.0, 0.0), (1, 1.0, 0.0)],
            vec![(0, 0.0, 0.0); 3],
            vec![(0, f64::NAN, 0.0)],
            vec![(0, 0.0, f32::INFINITY)],
            vec![(0, 0.0, 1.1)],
        ] {
            assert!(envelope(&points).validate().is_err());
        }
    }
    #[test]
    fn unknown_fields_cannot_be_silently_lost() {
        assert!(ron::from_str::<Breakpoint>("(time: 0.0, value: 0.5, future: 1)").is_err());
        let e = envelope(&[(0, 0.0, 0.0)]);
        let source = ron::to_string(&e).unwrap();
        let bad = source.replacen("points:", "future:1,points:", 1);
        assert!(ron::from_str::<AutomationEnvelope>(&bad).is_err());
        assert!(ron::from_str::<Lane>(&format!("Envelope({bad})")).is_err());
    }
}
