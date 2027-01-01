//! The value seam's properties (a read gives what `sample` converts; effective = clamp(setter +
//! Σ offsets)), over seeded
//! random states, and the rules they rest on as plain examples. A failing case names its seed;
//! `QTABLE_SEAM_SEED=<seed>` reruns that one case alone.
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::ramp::{Ramp, Segment, ramps};
use super::*;
use crate::clock::TempoClock;
use crate::model::*;
use crate::scheduler::AutomationState;
use crate::scheduler::parameter_controls::{SendTemplate, SendValue};

/// SplitMix64: small, seedable and the same on every platform.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn millis(&mut self, lo: u64, hi: u64) -> Duration {
        Duration::from_millis(lo + self.next() % (hi - lo))
    }
}

/// The cases each property runs, or the one `QTABLE_SEAM_SEED` names.
fn seeds() -> std::ops::Range<u64> {
    match std::env::var("QTABLE_SEAM_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        Some(seed) => seed..seed + 1,
        None => 0..200,
    }
}

/// A value inside `spec` that a stored or enveloped argument could hold.
fn value_in(rng: &mut Rng, spec: &ParameterSpec) -> f64 {
    let value = rng.range(spec.min, spec.max);
    spec.check(value).unwrap()
}

/// One random set: a five-argument Surface parameter (Float, Int, Bool, an Enum and an
/// unenveloped Float) and the Probe's mapped Level, some arguments enveloped in a playing clip,
/// some moved by ramps, with a random track delay.
struct Case {
    planner: Planner,
    start: Instant,
    /// The last edit, hand or sync.
    settled: Instant,
    /// The project each value edit made, from the one the case started with, in time order.
    projects: Vec<(Instant, Arc<Project>)>,
    targets: Vec<ParameterRef>,
    ramp: Arc<Ramp>,
    /// Envelopes only.
    plain: Values,
    /// The same, with `ramp` installed.
    modded: Values,
    /// The same, with every ramp of `ramp` at zero.
    zeroed: Values,
}

impl Case {
    fn new(seed: u64) -> Self {
        Self::of(seed, false)
    }

    /// The same, with an LFO in the set that moves some of the arguments, in all three. Lanes and hands
    /// play its own numbers.
    fn waved(seed: u64) -> Self {
        Self::of(seed, true)
    }

    /// Every seed both ways.
    fn all() -> impl Iterator<Item = (u64, Self)> {
        seeds().flat_map(|seed| [(seed, Self::new(seed)), (seed, Self::waved(seed))])
    }

    fn of(seed: u64, waved: bool) -> Self {
        let rng = &mut Rng(seed);
        let mut project =
            crate::scheduler::tests::project([-300.0, 0.0, 250.0][rng.below(3)], rng.chance(0.5));
        project.tracks[0].set_probe_on(true);
        let track = &mut project.tracks[0];
        let device = track.first_surface_mut_or_insert(&mut project.definitions, || DeviceId(99));
        let device_id = device.id();
        let definition = device.into_definition();
        let kinds = [
            ("arg0", FieldType::Float, Some([-1.0, 2.0])),
            ("arg1", FieldType::Int, Some([0.0, 127.0])),
            ("arg2", FieldType::Bool, None),
            ("arg3", FieldType::String, None),
            ("arg4", FieldType::Float, Some([0.0, 1.0])),
        ];
        definition.parameters.push(ParameterDef {
            key: EntryKey("mixed".into()),
            name: "Mixed".into(),
            path: OscAddress::Relative("/mixed".into()),
            send_mode: SendMode::Continuous,
            fields: kinds
                .iter()
                .map(|(key, kind, range)| {
                    let mut field = FieldDef::new(FieldKey((*key).into()), *kind, true);
                    if range.is_some() {
                        field.range = *range;
                    }
                    field
                })
                .collect(),
            description: String::new(),
            source: None,
        });
        project.seed_values();
        let mixed = ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(device_id),
            key: ParameterKey("mixed".into()),
        };
        let probe = ArgumentRef::probe_level(TrackId(1)).on(TrackId(1));
        let mut fields: Vec<FieldRef> = kinds
            .iter()
            .map(|(key, ..)| FieldRef {
                parameter: mixed.clone(),
                field: FieldKey((*key).into()),
            })
            .collect();
        fields.push(probe.clone());
        // Random stored values, then envelopes on some arguments (never arg4).
        for field in &fields {
            let spec = project.field(field).unwrap().spec.into_owned();
            let value = value_in(rng, &spec);
            project
                .set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
                .unwrap();
        }
        let mut played = fields.clone();
        if waved {
            played.extend(add_lfo(&mut project, &fields, rng));
        }
        let mut lanes = Vec::new();
        for field in played.iter().filter(|f| f.field.0 != "arg4") {
            if !rng.chance(0.6) {
                continue;
            }
            let spec = project.field(field).unwrap().spec.into_owned();
            let mut times: Vec<u64> = (0..2 + rng.below(4))
                .map(|_| rng.below(961) as u64)
                .collect();
            times.sort();
            lanes.push(Lane::Envelope(AutomationEnvelope {
                region: None,
                target: ArgumentRef {
                    device: field.parameter.device,
                    parameter: field.parameter.key.clone(),
                    field: field.field.clone(),
                },
                points: times
                    .into_iter()
                    .map(|time| {
                        Breakpoint::new(BeatTime(time), value_in(rng, &spec))
                            .curved([0.0, 0.5, 0.8][rng.below(3)])
                    })
                    .collect(),
            }));
        }
        project.tracks[0].slots[0].clip.as_mut().unwrap().lanes = lanes;
        let start = Instant::now();
        let mut segments = Vec::new();
        let mut zeros = Vec::new();
        for field in &fields {
            if !rng.chance(0.6) {
                continue;
            }
            let spec = project.field(field).unwrap().spec.into_owned();
            let reach = 1.5 * (spec.max - spec.min);
            let span = if rng.chance(0.2) {
                Duration::ZERO
            } else {
                rng.millis(100, 1000)
            };
            let begin = start + rng.millis(0, 1700) - Duration::from_millis(200);
            segments.push((
                field.clone(),
                Segment {
                    start: begin,
                    span,
                    from: rng.range(-reach, reach),
                    to: rng.range(-reach, reach),
                },
            ));
            zeros.push((field.clone(), Segment::constant(0.0, begin)));
        }
        let ramp = Arc::new(Ramp::new(segments));
        let mut planner = Planner::new(project, Duration::ZERO).unwrap();
        let mut clock = InternalClock::default();
        let mut plain = Values::default();
        let mut modded = Values::default();
        modded.set_offsets([Arc::clone(&ramp) as Arc<dyn Offset>]);
        let mut zeroed = Values::default();
        zeroed.set_offsets(Ramp::new(zeros).alone());
        let mut all = [&mut plain, &mut modded, &mut zeroed];
        for values in &mut all {
            values.sync(&planner, &clock, start);
        }
        planner.launch(TrackId(1), 0, &mut clock, start).unwrap();
        for values in &mut all {
            values.sync(&planner, &clock, start);
        }
        // Hands, re-enables and plain resyncs at random later instants, each applied to all three.
        let mut projects = vec![(start, Arc::clone(&planner.project))];
        let mut at = start;
        for _ in 0..rng.below(7) {
            at += rng.millis(20, 500);
            match rng.below(3) {
                0 => {
                    let field = played[rng.below(played.len())].clone();
                    let spec = planner.project.field(&field).unwrap().spec.into_owned();
                    let value = value_in(rng, &spec);
                    let mut project = (*planner.project).clone();
                    project
                        .set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
                        .unwrap();
                    planner.project = Arc::new(project);
                    projects.push((at, Arc::clone(&planner.project)));
                    for values in &mut all {
                        values.update_parameters(
                            &planner.project,
                            at,
                            std::slice::from_ref(&field),
                        );
                    }
                }
                1 => {
                    for values in &mut all {
                        values.control(at, &[], Some(&None));
                    }
                }
                _ => {
                    for values in &mut all {
                        values.sync(&planner, &clock, at);
                    }
                }
            }
        }
        Self {
            planner,
            start,
            settled: at,
            projects,
            targets: vec![mixed, probe.parameter],
            ramp,
            plain,
            modded,
            zeroed,
        }
    }

    fn fields(&self, target: &ParameterRef) -> Vec<FieldRef> {
        self.planner
            .project
            .parameter(target)
            .unwrap()
            .fields
            .iter()
            .map(|f| FieldRef {
                parameter: target.clone(),
                field: f.key.clone().into_owned(),
            })
            .collect()
    }

    /// The stored values the stage holds at the musical instant `musical` when `sample` sends
    /// nothing: those of the state in force, or the latest project before the retained history.
    fn stored(&self, values: &Values, fields: &[FieldRef], musical: Instant) -> Vec<f64> {
        let project = match values.envelopes.retained_from() {
            Some(from) if musical >= from => {
                let index = self.projects.partition_point(|(at, _)| *at <= musical);
                &self.projects[index.saturating_sub(1)].1
            }
            _ => &self.planner.project,
        };
        fields
            .iter()
            .map(|field| project.field(field).unwrap().value)
            .collect()
    }

    /// Its spec, and whether a modulator may move it.
    fn spec(&self, field: &FieldRef) -> (ParameterSpec, bool) {
        let parameter = self.planner.project.parameter(&field.parameter).unwrap();
        let mut fields = parameter.fields.iter();
        let info = fields.find(|f| *f.key == field.field).unwrap();
        let spec = info.spec.clone().into_owned();
        (spec, parameter.takes_modulation(info))
    }

    /// Output instants from before the launch to well after every ramp and edit, each with the
    /// delays the seam is asked for.
    fn instants(&self, seed: u64) -> Vec<(Instant, f64)> {
        let rng = &mut Rng(seed ^ 0x5EED);
        (0..40)
            .flat_map(|_| {
                let at = self.start + rng.millis(0, 3200) - Duration::from_millis(200);
                [-300.0, 0.0, 250.0].map(|delay| (at, delay))
            })
            .collect()
    }
}

/// Puts an LFO in `project` with a row on some of `fields`, everything of it at random. Its own numbers that
/// a lane may play.
fn add_lfo(project: &mut Project, fields: &[FieldRef], rng: &mut Rng) -> Vec<FieldRef> {
    let mut lfo = LfoDevice {
        wave: LfoWave::ALL[rng.below(5)],
        sync: LfoSync::ALL[rng.below(3)],
        rate: LfoRate::ALL[rng.below(8)],
        free_rate: rng.range(0.1, 5.0),
        phase: rng.range(0.0, 360.0),
        ..LfoDevice::default()
    };
    for (id, field) in (1..).zip(fields) {
        let Some(range) = project.modulation_range(field).filter(|_| rng.chance(0.7)) else {
            continue;
        };
        let depth = range.hold(rng.range(-1.0, 1.0) * range.most);
        lfo.rows.push(ModulationRow {
            depth,
            polarity: [Polarity::Around, Polarity::OneWay][rng.below(2)],
            curve: rng.range(-1.0, 1.0),
            ..ModulationRow::new(id, field.clone(), range)
        });
    }
    let own = [
        ("wave", "value"),
        ("rate", "value"),
        ("phase", "value"),
        (DEVICE_ON, DEVICE_ON_FIELD),
    ];
    let own = own.map(|(key, field)| (key.to_owned(), field)).into_iter();
    let depths = lfo.rows.iter().map(|row| (row.depth_key().0, "value"));
    let own: Vec<_> = own.chain(depths).collect();
    let device = Device::new(project.next_device_id(), DeviceKind::Lfo(lfo));
    let id = device.id;
    let track = &mut project.tracks[0];
    track.devices.push(device);
    let name = |(key, field): (String, &str)| FieldRef {
        parameter: ParameterRef {
            track: track.id,
            device: DeviceRef::Chain(id),
            key: ParameterKey(key),
        },
        field: FieldKey(field.into()),
    };
    own.into_iter().map(name).collect()
}

/// What the Snapshot publishes at `at`, in a fixed order (the index is a hash map).
fn shown(values: &Values, at: Instant) -> Vec<AutomationValue> {
    let mut shown = values.values(at);
    shown.sort_by_key(|value| format!("{:?}", value.field));
    shown
}

/// `read`, checked against `read_recalled` both before and after it remembers what it read.
fn read(values: &Values, fields: &[FieldRef], at: Instant) -> Vec<f64> {
    let mut out = Vec::new();
    values.read(fields, at, &mut out);
    let mut recall = super::Recall::default();
    let mut recalled = vec![None; fields.len()];
    for pass in ["first", "remembered"] {
        values.read_recalled(fields, at, &mut recalled, &mut recall);
        assert_eq!(recalled, out, "read_recalled, {pass} read");
    }
    out.into_iter()
        .map(|value| value.expect("every argument reads"))
        .collect()
}

/// For any state and instant, `read` gives the numbers `sample` converts. Where `sample`
/// sends nothing (nothing drives or moves the parameter, or no state reaches back that far) the
/// stage keeps the stored values, and `read` gives exactly those, unmodulated.
#[test]
fn read_equals_what_sample_sends() {
    for (seed, case) in Case::all() {
        for target in &case.targets {
            let fields = case.fields(target);
            let template = SendTemplate::new(&case.planner.project.parameter(target).unwrap());
            for (at, delay) in case.instants(seed) {
                let musical = crate::scheduler::delay::shift(at, -delay).unwrap();
                for (name, values) in [("plain", &case.plain), ("modded", &case.modded)] {
                    let read = read(values, &fields, musical);
                    match values.sample(target, at, delay) {
                        Some(sent) => assert_eq!(
                            template.sample(read.iter().copied()),
                            Some(sent),
                            "seed {seed}, {name}, {target:?}, {delay} ms, {:?} after start, read {read:?}",
                            at.saturating_duration_since(case.start)
                        ),
                        None => assert_eq!(
                            read,
                            case.stored(values, &fields, musical),
                            "seed {seed}, {name}, {target:?}, {delay} ms, {:?} after start",
                            at.saturating_duration_since(case.start)
                        ),
                    }
                }
            }
        }
    }
}

/// Effective = clamp(setter + Σ offsets). Wherever the seam sends a modulated parameter,
/// its value is the envelope-only value plus its offset, clamped, and never leaves the spec (where
/// no state reaches back that far it sends nothing, and both read the stored value); an override
/// replaces the envelope only, so modulation keeps moving around it; what the Snapshot publishes
/// and whether a field follows its envelope are untouched by modulation.
#[test]
fn modulation_adds_to_the_setter_inside_the_range_and_never_leaks_into_it() {
    for seed in seeds() {
        let case = Case::new(seed);
        for target in &case.targets {
            let fields = case.fields(target);
            for (at, delay) in case.instants(seed) {
                let musical = crate::scheduler::delay::shift(at, -delay).unwrap();
                let plain = read(&case.plain, &fields, musical);
                let modded = read(&case.modded, &fields, musical);
                let sends = case.modded.sample(target, at, delay).is_some();
                for ((field, setter), effective) in fields.iter().zip(&plain).zip(&modded) {
                    let (spec, takes) = case.spec(field);
                    let expected = match case.ramp.segment(field) {
                        Some(segment) if takes && sends => {
                            effective_value(&spec, *setter, segment.at(musical))
                        }
                        _ => *setter,
                    };
                    assert_eq!(
                        *effective,
                        expected,
                        "seed {seed}, {field:?} at {:?}, setter {setter}, offset {:?}",
                        musical.saturating_duration_since(case.start),
                        case.ramp.segment(field).map(|s| (s.at(musical), s))
                    );
                    assert!((spec.min..=spec.max).contains(effective));
                    assert_eq!(
                        case.modded.follows(field, at, delay),
                        case.plain.follows(field, at, delay),
                        "seed {seed}, {field:?}"
                    );
                }
            }
        }
        for (at, _) in case.instants(seed) {
            assert_eq!(
                shown(&case.modded, at),
                shown(&case.plain, at),
                "seed {seed}"
            );
        }
    }
}

/// Effective = clamp(setter + Σ offsets), second half: an offset contributor that adds nothing changes nothing the stages
/// see, and one that moves only brings frames earlier, asking for one at every instant it moves.
#[test]
fn a_zero_offset_changes_nothing_and_a_moving_one_asks_for_frames() {
    for seed in seeds() {
        let case = Case::new(seed);
        for target in &case.targets {
            let fields = case.fields(target);
            for (at, delay) in case.instants(seed) {
                if let Some(sent) = case.plain.sample(target, at, delay) {
                    assert_eq!(
                        case.zeroed.sample(target, at, delay),
                        Some(sent),
                        "seed {seed}"
                    );
                }
                let envelope = case.plain.next_frame(target, at, delay);
                assert_eq!(case.zeroed.next_frame(target, at, delay), envelope);
                let modulated = case.modded.next_frame(target, at, delay);
                if let (Some(envelope), Some(modulated)) = (envelope, modulated) {
                    assert!(modulated <= envelope, "seed {seed}");
                }
                let musical = crate::scheduler::delay::shift(at, -delay).unwrap();
                // Before the oldest state there is nothing to send, moving or not.
                let retained = case.modded.envelopes.retained_from();
                if retained.is_some_and(|from| from <= musical)
                    && fields.iter().any(|field| {
                        let segment = case.ramp.segment(field);
                        case.spec(field).1 && segment.is_some_and(|segment| segment.moving(musical))
                    })
                {
                    let frame = modulated.expect("a moving offset asks for a frame");
                    assert!(
                        frame <= at + Duration::from_micros(1),
                        "seed {seed}: {frame:?} after {at:?}"
                    );
                }
            }
        }
    }
}

/// An LFO asks for no frame it doesn't need, and misses none: from an instant to the frame asked for, what
/// would be sent stays the same.
#[test]
fn nothing_changes_before_the_next_frame_asked_for() {
    let mut waits = 0;
    for seed in seeds() {
        let case = Case::waved(seed);
        for target in &case.targets {
            for (at, delay) in case.instants(seed) {
                let musical = crate::scheduler::delay::shift(at, -delay).unwrap();
                let Some(sent) = case.plain.sample(target, at, delay) else {
                    continue;
                };
                let next = case.plain.next_frame(target, at, delay);
                let until = next.unwrap_or(at + Duration::from_secs(3));
                if musical < case.settled || until <= at {
                    continue;
                }
                waits += 1;
                for step in 0..40 {
                    let between = at + (until - at) * step / 40;
                    assert_eq!(
                        case.plain.sample(target, between, delay),
                        Some(sent.clone()),
                        "seed {seed}, {target:?}: {:?} after {:?}, before {next:?}",
                        between - at,
                        at.saturating_duration_since(case.start)
                    );
                }
            }
        }
    }
    let one = std::env::var("QTABLE_SEAM_SEED").is_ok();
    assert!(one || waits > 100, "{waits} waits");
}

/// What an LFO adds never shows as what sets a control.
#[test]
fn an_lfo_never_leaks_into_what_the_snapshot_publishes() {
    for seed in seeds() {
        let case = Case::waved(seed);
        let project = &case.planner.project;
        for (at, _) in case.instants(seed) {
            for value in shown(&case.plain, at) {
                let spec = project.field(&value.field).unwrap().spec.into_owned();
                assert_eq!(
                    spec.check(value.value).ok(),
                    Some(value.value),
                    "seed {seed}"
                );
            }
            // Zero offsets beside it change nothing.
            assert_eq!(
                shown(&case.plain, at),
                shown(&case.zeroed, at),
                "seed {seed}"
            );
        }
    }
}

/// The Probe's Level, enveloped 0 to 1 over the clip's beat, with a constant +0.25 on it.
fn enveloped_level_with_offset() -> (Planner, InternalClock, Values, Values, Instant, FieldRef) {
    let mut project = crate::scheduler::tests::project(0.0, true);
    project.tracks[0].set_probe_on(true);
    let level = ArgumentRef::probe_level(TrackId(1));
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: level.clone(),
            points: vec![
                Breakpoint::new(BeatTime(0), 0.0),
                Breakpoint::new(BeatTime(960), 1.0),
            ],
        }));
    let level = level.on(TrackId(1));
    let start = Instant::now();
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    let mut plain = Values::default();
    let mut modded = Values::default();
    modded.set_offsets(ramps([(level.clone(), Segment::constant(0.25, start))]));
    planner.launch(TrackId(1), 0, &mut clock, start).unwrap();
    plain.sync(&planner, &clock, start);
    modded.sync(&planner, &clock, start);
    (planner, clock, plain, modded, start, level)
}

fn read_one(values: &Values, field: &FieldRef, at: Instant) -> f64 {
    read(values, std::slice::from_ref(field), at)[0]
}

#[test]
fn a_hand_replaces_the_envelope_and_the_modulation_keeps_moving_around_it() {
    let (mut planner, _, mut plain, mut modded, start, level) = enveloped_level_with_offset();
    let quarter = start + Duration::from_millis(125);
    assert!((read_one(&plain, &level, quarter) - 0.25).abs() < 1e-9);
    assert!((read_one(&modded, &level, quarter) - 0.5).abs() < 1e-9);
    // Past three quarters, the offset reaches the top of the range and holds there.
    let late = start + Duration::from_millis(450);
    assert_eq!(read_one(&modded, &level, late), 1.0);
    // A hand sets 0.2 at 200 ms: the envelope stops, the offset stays.
    let hand = start + Duration::from_millis(200);
    let mut project = (*planner.project).clone();
    project
        .set_parameter_values(&level.parameter, vec![(level.field.clone(), 0.2)])
        .unwrap();
    planner.project = Arc::new(project);
    for values in [&mut plain, &mut modded] {
        values.update_parameters(&planner.project, hand, std::slice::from_ref(&level));
    }
    let after = start + Duration::from_millis(300);
    assert_eq!(read_one(&plain, &level, after), 0.2);
    assert!((read_one(&modded, &level, after) - 0.45).abs() < 1e-9);
    // The Snapshot shows the hand's value, not the modulated one.
    let shown = modded.values(after);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].value, 0.2);
    assert_eq!(shown[0].state, AutomationState::Overridden);
    assert!(!modded.follows(&level, after, 0.0));
    // Re-enabled, the envelope sets it again, and the offset still adds.
    let back = start + Duration::from_millis(320);
    modded.control(back, &[], Some(&None));
    let later = start + Duration::from_millis(375);
    assert!((read_one(&modded, &level, later) - 1.0).abs() < 1e-9);
    let earlier = start + Duration::from_millis(330);
    assert!((read_one(&modded, &level, earlier) - (0.66 + 0.25)).abs() < 1e-9);
}

#[test]
fn an_offset_moves_a_parameter_no_envelope_drives() {
    let mut project = crate::scheduler::tests::project(0.0, false);
    project.tracks[0].set_probe_on(true);
    let level = ArgumentRef::probe_level(TrackId(1)).on(TrackId(1));
    project
        .set_parameter_values(&level.parameter, vec![(level.field.clone(), 0.3)])
        .unwrap();
    let start = Instant::now();
    let planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut plain = Values::default();
    plain.sync(&planner, &clock, start);
    let mut modded = Values::default();
    modded.set_offsets(ramps([(
        level.clone(),
        Segment {
            start,
            span: Duration::from_millis(100),
            from: 0.0,
            to: 0.5,
        },
    )]));
    modded.sync(&planner, &clock, start);
    let at = start + Duration::from_millis(50);
    // Nothing drives it, so the envelope index alone sends nothing and the stored 0.3 stands.
    assert_eq!(plain.sample(&level.parameter, at, 0.0), None);
    assert_eq!(read_one(&plain, &level, at), 0.3);
    // The offset moves it, and asks for frames while it moves.
    let sent = modded.sample(&level.parameter, at, 0.0).unwrap();
    assert!(matches!(sent.0[0], SendValue::Float(v) if (v - 0.55).abs() < 1e-6));
    assert!((read_one(&modded, &level, at) - 0.55).abs() < 1e-9);
    assert_eq!(modded.next_frame(&level.parameter, at, 0.0), Some(at));
    let done = start + Duration::from_millis(100);
    assert_eq!(modded.next_frame(&level.parameter, done, 0.0), None);
    let sent = modded.sample(&level.parameter, done, 0.0).unwrap();
    assert!(matches!(sent.0[0], SendValue::Float(v) if (v - 0.8).abs() < 1e-6));
    // Nothing drives it, so the Snapshot shows nothing for it.
    assert!(plain.values(at).is_empty() && modded.values(at).is_empty());
    // A later stored value is the new setter under the same offset.
    let edit = start + Duration::from_millis(150);
    let mut project = (*planner.project).clone();
    project
        .set_parameter_values(&level.parameter, vec![(level.field.clone(), 0.4)])
        .unwrap();
    let project = Arc::new(project);
    modded.update_parameters(&project, edit, std::slice::from_ref(&level));
    let later = start + Duration::from_millis(160);
    let sent = modded.sample(&level.parameter, later, 0.0).unwrap();
    assert!(matches!(sent.0[0], SendValue::Float(v) if (v - 0.9).abs() < 1e-6));
    assert!((read_one(&modded, &level, later) - 0.9).abs() < 1e-9);
}

#[test]
fn a_step_asks_for_one_frame_at_its_instant_and_then_holds() {
    let start = Instant::now();
    let step = Segment {
        start,
        span: Duration::ZERO,
        from: 0.0,
        to: 0.5,
    };
    let before = start - Duration::from_millis(10);
    assert_eq!(step.at(before), 0.0);
    assert_eq!(step.next_change(before), Some(start));
    assert!(!step.moving(before));
    assert_eq!(step.at(start), 0.5);
    assert_eq!(step.next_change(start), None);
    assert!(!step.moving(start));
}

/// A reader on another thread gets the same numbers from a published snapshot.
#[test]
fn a_snapshot_reads_the_same_on_another_thread() {
    let (_, _, _, modded, start, level) = enveloped_level_with_offset();
    let shared = Arc::new(modded);
    let at = start + Duration::from_millis(125);
    let here = read_one(&shared, &level, at);
    let there = {
        let shared = Arc::clone(&shared);
        let level = level.clone();
        std::thread::spawn(move || read_one(&shared, &level, at))
            .join()
            .unwrap()
    };
    assert_eq!(here, there);
}
