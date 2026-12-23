use super::*;
use crate::generator::driver::{Driver, Timeline};
use crate::generator::{Block, Fault, Faults, Random, RunTime, StreamId, Tick, Window};
use crate::model::{
    DeviceId, DeviceKind, MessageTemplate, OscAddress, ParticleBounds, ParticleParameter as P,
    ParticleValues, TrackId,
};
use proptest::prelude::*;

const STREAM: StreamId = StreamId {
    track: TrackId(1),
    device: DeviceId(1),
};
const UPDATE: u8 = 0;
const START: u8 = 1;
const END: u8 = 2;

fn ms(millis: u64) -> RunTime {
    RunTime(millis * 1_000_000)
}

fn initial(values: &ParticleValues) -> Vec<f64> {
    P::ALL.iter().map(|p| values.get(*p)).collect()
}

/// The defaults with a Start template added, so Update is output 0, Start 1 and End 2.
fn device() -> ParticlesDevice {
    let mut device = ParticlesDevice::default();
    device.settings.start = Some(MessageTemplate {
        address: OscAddress::Relative("/start".into()),
        arguments: [
            PointField::Id,
            PointField::X,
            PointField::Y,
            PointField::Size,
        ]
        .into_iter()
        .map(TemplateArgument::point)
        .collect(),
    });
    device
}

/// A device, a driver over it and a timeline, rendering windows by hand.
struct Rig {
    particles: Particles,
    driver: Driver,
    timeline: Timeline,
}

impl Rig {
    fn new(device: &ParticlesDevice) -> Self {
        let kind = DeviceKind::Particles(Box::new(device.clone()));
        let (driver, _) = Driver::start(STREAM, &kind).unwrap();
        Self {
            particles: Particles::build(device, None),
            driver,
            timeline: Timeline::new(initial(&device.values)),
        }
    }

    fn set(mut self, at_ms: u64, parameter: P, value: f64) -> Self {
        self.timeline = self.timeline.set(ms(at_ms), parameter.index(), value);
        self
    }

    fn render(&mut self, to: RunTime) -> Block {
        self.driver.render(&mut self.particles, to, &self.timeline)
    }

    /// Render at 25 Hz, the default Rate, up to `end_ms`.
    fn run(&mut self, end_ms: u64) -> Vec<Block> {
        (0..=end_ms / 40).map(|i| self.render(ms(i * 40))).collect()
    }
}

fn of_output(block: &Block, output: u8) -> Vec<&crate::generator::Message> {
    block
        .messages
        .iter()
        .filter(|m| m.output == output)
        .collect()
}

fn id(message: &crate::generator::Message) -> i32 {
    match message.args[0] {
        OscArgument::Int(id) => id,
        _ => panic!("an id is an Int"),
    }
}

fn size(message: &crate::generator::Message) -> f32 {
    match message.args[3] {
        OscArgument::Float(size) => size,
        _ => panic!("a size is a Float"),
    }
}

fn position(message: &crate::generator::Message) -> (f32, f32) {
    match (&message.args[1], &message.args[2]) {
        (OscArgument::Float(x), OscArgument::Float(y)) => (*x, *y),
        _ => panic!("a position is two Floats"),
    }
}

// ---- Catch-up moves nothing ----

/// What a state comes to, to compare two runs: each slot's life and point.
fn state(particles: &Particles) -> Vec<(Life, [f64; 6])> {
    particles
        .sim
        .life
        .iter()
        .zip(&particles.sim.points)
        .map(|(life, p)| (*life, [p.x, p.y, p.vx, p.vy, p.heading, p.factor]))
        .chain(std::iter::once((
            Life::Absent,
            [particles.sim.orbit_phase; 6],
        )))
        .collect()
}

fn values_from(fractions: &[f64]) -> ParticleValues {
    let bounds = ParticleBounds::default();
    let mut values = ParticleValues::for_bounds(&bounds);
    for (parameter, fraction) in P::ALL.iter().zip(fractions) {
        let spec = parameter.spec(&bounds);
        let value = spec.min + fraction * (spec.max - spec.min);
        values.set(
            *parameter,
            match parameter.axis() {
                crate::model::Axis::Continuous => value,
                _ => value.round(),
            },
        );
    }
    values
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    /// Any split of a span into windows ends with identical points: a window stretched over a
    /// gap, as a host that fell behind renders, reaches the state the ticks it replaced would
    /// have. (The values stay put; a window reads them at its end.)
    #[test]
    fn one_window_or_many_reach_the_same_state(
        fractions in proptest::collection::vec(0.0..=1.0f64, P::ALL.len()),
        seed in any::<u64>(),
        cuts in proptest::collection::vec(1..=1000u64, 1..12),
    ) {
        let mut device = ParticlesDevice::default();
        device.settings.seed = seed;
        device.values = values_from(&fractions);
        let end: u64 = cuts.iter().sum();
        let run = |ends: Vec<u64>| {
            let mut rig = Rig::new(&device);
            rig.render(RunTime(0));
            for to in ends {
                rig.render(ms(to));
            }
            state(&rig.particles)
        };
        let mut at = 0;
        let many: Vec<u64> = cuts.iter().map(|cut| { at += cut; at }).collect();
        // The same span in as few windows as a window's length allows (a second at most).
        let few: Vec<u64> = (1..=end.div_ceil(1000)).map(|i| (i * 1000).min(end)).collect();
        prop_assert_eq!(run(many), run(few));
    }
}

#[test]
fn the_step_is_aligned_to_run_time() {
    // A window ending mid-step has run only the steps before it: two ends in one step agree.
    let mut a = Rig::new(&device());
    let mut b = Rig::new(&device());
    a.render(RunTime(0));
    b.render(RunTime(0));
    a.render(RunTime(STEP_NANOS * 10));
    b.render(RunTime(STEP_NANOS * 10 + STEP_NANOS - 1));
    assert_eq!(state(&a.particles), state(&b.particles));
    // One step later they differ.
    b.render(RunTime(STEP_NANOS * 11));
    assert_ne!(state(&a.particles), state(&b.particles));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever Count, Clear and the two times do, the points that show stand in the slots from 0 with
    /// none left out, so a client can tell a point's slot, and so its id, by its place in the view.
    #[test]
    fn a_points_place_in_the_view_is_its_slot(
        changes in proptest::collection::vec((40..=400u64, 0..4usize, 0.0..=1.0f64), 1..20),
    ) {
        let mut rig = Rig::new(&device());
        let mut at = 0;
        for (after, which, value) in changes {
            at += after;
            let (parameter, value) = [
                (P::Count, (value * 12.0).round()),
                (P::Clear, value.round()),
                (P::ExpandIn, value),
                (P::ShrinkOut, value),
            ][which];
            rig = rig.set(at, parameter, value);
        }
        for i in 0..=(at + 1200) / 40 {
            rig.render(ms(i * 40));
            let shows = |life: &Life| matches!(life, Life::Live | Life::Leaving);
            let slots: Vec<bool> = rig.particles.sim.life.iter().map(shows).collect();
            let count = slots.iter().filter(|shown| **shown).count();
            prop_assert!(slots[..count].iter().all(|shown| *shown), "{} ms: {slots:?}", i * 40);
        }
    }
}

// ---- Count, Clear, Expand in and Shrink out ----

#[test]
fn raising_the_count_adds_points_in_the_new_slots_and_lowering_removes_the_highest() {
    let mut rig = Rig::new(&device())
        .set(200, P::Count, 5.0)
        .set(600, P::Count, 2.0);
    let blocks = rig.run(1000);
    let starts: Vec<(u64, Vec<i32>)> = blocks
        .iter()
        .map(|b| {
            (
                b.at.0,
                of_output(b, START)
                    .into_iter()
                    .map(id)
                    .collect::<Vec<i32>>(),
            )
        })
        .filter(|(_, ids)| !ids.is_empty())
        .collect();
    assert_eq!(starts, [(0, vec![0, 1, 2]), (200_000_000, vec![3, 4])]);
    let ends: Vec<(u64, Vec<i32>)> = blocks
        .iter()
        .map(|b| {
            (
                b.at.0,
                of_output(b, END).into_iter().map(id).collect::<Vec<i32>>(),
            )
        })
        .filter(|(_, ids)| !ids.is_empty())
        .collect();
    assert_eq!(ends, [(600_000_000, vec![2, 3, 4])]);
    let last = blocks.last().unwrap();
    assert_eq!(of_output(last, UPDATE).len(), 2);
}

#[test]
fn expand_in_grows_a_new_point_from_nothing_to_its_size_over_the_time() {
    let mut device = device();
    device.values.expand_in = 0.4;
    device.values.size = 2.0;
    device.values.motion = 1.0;
    device.values.bounce_speed = 0.0;
    let blocks = Rig::new(&device).run(1000);
    // Each tick that sends: the field goes still, and quiet, once the points are full size.
    let sizes: Vec<f32> = blocks
        .iter()
        .filter_map(|b| of_output(b, UPDATE).first().map(|m| size(m)))
        .collect();
    assert_eq!(sizes[0], 0.0, "it appears at nothing");
    assert!(
        sizes.windows(2).all(|w| w[1] >= w[0]),
        "it only grows: {sizes:?}"
    );
    // 0.4 s is ten ticks: full size by then, and not before the half.
    assert!(
        sizes[5] > 0.9 && sizes[5] < 1.1,
        "halfway at 0.2 s: {}",
        sizes[5]
    );
    assert_eq!(sizes[10], 2.0);
    assert_eq!(*sizes.last().unwrap(), 2.0);
}

#[test]
fn shrink_out_shrinks_a_leaving_point_to_nothing_before_its_end() {
    let mut device = device();
    device.values.shrink_out = 0.4;
    device.values.size = 2.0;
    let mut rig = Rig::new(&device).set(200, P::Count, 2.0);
    let blocks = rig.run(1000);
    let leaving: Vec<(u64, f32)> = blocks
        .iter()
        .filter_map(|b| {
            of_output(b, UPDATE)
                .into_iter()
                .find(|m| id(m) == 2)
                .map(|m| (b.at.0, size(m)))
        })
        .collect();
    // Full size until the count drops at 200 ms, then down in 0.4 s.
    assert_eq!(leaving.first().unwrap().1, 2.0);
    let shrinking: Vec<f32> = leaving
        .iter()
        .filter(|(at, _)| *at >= 200_000_000)
        .map(|p| p.1)
        .collect();
    assert!(shrinking.windows(2).all(|w| w[1] <= w[0]), "{shrinking:?}");
    assert!(*shrinking.last().unwrap() < 0.3, "{shrinking:?}");
    let end_at = blocks
        .iter()
        .find(|b| of_output(b, END).iter().any(|m| id(m) == 2))
        .map(|b| b.at.0)
        .expect("point 2 ends");
    assert!(
        (590_000_000..=650_000_000).contains(&end_at),
        "ended at {end_at}"
    );
    assert!(
        blocks
            .iter()
            .filter(|b| b.at.0 >= end_at)
            .all(|b| of_output(b, UPDATE).iter().all(|m| id(m) != 2)),
        "no Update follows the End"
    );
    // The others never shrank.
    assert!(
        of_output(blocks.last().unwrap(), UPDATE)
            .iter()
            .all(|m| size(m) == 2.0)
    );
}

#[test]
fn a_point_wanted_again_while_it_shrinks_out_keeps_its_one_life() {
    let mut device = device();
    device.values.shrink_out = 1.0;
    device.values.expand_in = 1.0;
    let mut rig = Rig::new(&device)
        .set(1_200, P::Count, 2.0)
        .set(1_600, P::Count, 3.0);
    let blocks = rig.run(3_000);
    let count = |output| -> usize {
        blocks
            .iter()
            .flat_map(|b| of_output(b, output))
            .filter(|m| id(m) == 2)
            .count()
    };
    assert_eq!(count(START), 1, "one Start");
    assert_eq!(count(END), 0, "and no End: it never left");
    let last = size(
        of_output(blocks.last().unwrap(), UPDATE)
            .into_iter()
            .find(|m| id(m) == 2)
            .unwrap(),
    );
    assert_eq!(last, 1.0, "it grew back to full size");
}

#[test]
fn clear_turns_every_point_out_and_back_in_with_new_starts() {
    let mut device = device();
    device.values.shrink_out = 0.2;
    let mut rig = Rig::new(&device)
        .set(400, P::Clear, 1.0)
        .set(1_200, P::Clear, 0.0);
    let blocks = rig.run(2_000);
    let ends: Vec<_> = blocks
        .iter()
        .flat_map(|b| of_output(b, END))
        .map(id)
        .collect();
    assert_eq!(ends, [0, 1, 2], "every point ended once");
    let quiet = blocks
        .iter()
        .filter(|b| b.at.0 > 700_000_000 && b.at.0 < 1_200_000_000);
    assert!(quiet.clone().count() > 5 && quiet.into_iter().all(|b| b.messages.is_empty()));
    let starts: Vec<_> = blocks
        .iter()
        .flat_map(|b| of_output(b, START))
        .map(id)
        .collect();
    assert_eq!(starts, [0, 1, 2, 0, 1, 2], "and came back as new points");
}

#[test]
fn a_template_that_is_off_sends_nothing_for_its_event() {
    let mut device = device();
    device.settings.start = None;
    device.settings.end = None;
    let mut rig = Rig::new(&device).set(200, P::Count, 1.0);
    let blocks = rig.run(600);
    assert!(
        blocks
            .iter()
            .flat_map(|b| &b.messages)
            .all(|m| m.output == UPDATE)
    );
    assert_eq!(blocks[0].messages.len(), 3, "three Updates, and no Starts");
    // Count falls to 1 at 200 ms: two points go with no End, and only the one left is updated.
    assert_eq!(blocks[5].messages.len(), 1);
    assert_eq!(blocks.last().unwrap().faults, Faults::default());
}

// ---- Motion and edges ----

#[test]
fn orbit_points_circle_the_centre_at_the_radius_once_a_period() {
    let mut device = device();
    device.values.motion = 2.0;
    device.values.orbit_radius = 2.0;
    device.values.orbit_period = 2.0;
    device.values.orbit_centre_x = 5.0;
    device.values.orbit_centre_y = 4.0;
    let blocks = Rig::new(&device).run(4_000);
    for block in &blocks {
        for message in of_output(block, UPDATE) {
            let (x, y) = position(message);
            let radius = ((x - 5.0).powi(2) + (y - 4.0).powi(2)).sqrt();
            assert!(
                (radius - 2.0).abs() < 1e-3,
                "radius {radius} at {}",
                block.at.0
            );
        }
    }
    let at = |ms: usize| position(of_output(&blocks[ms / 40], UPDATE)[0]);
    let (start, after_a_period, half) = (at(0), at(2_000), at(1_000));
    assert!((start.0 - after_a_period.0).abs() < 1e-3 && (start.1 - after_a_period.1).abs() < 1e-3);
    assert!(
        (start.0 + half.0 - 10.0).abs() < 1e-3,
        "opposite after half a period"
    );
}

#[test]
fn bounce_turns_a_point_back_at_the_wall() {
    let mut device = device();
    device.values.count = 1.0;
    device.values.motion = 1.0;
    device.values.edges = 1.0;
    device.values.bounce_speed = 6.0;
    device.values.bounce_heading_spread = 0.0;
    device.values.spread = 0.0;
    let blocks = Rig::new(&device).run(4_000);
    let xs: Vec<f32> = blocks
        .iter()
        .map(|b| position(of_output(b, UPDATE)[0]).0)
        .collect();
    assert!(xs.iter().all(|x| (0.0..=10.0).contains(x)));
    let turns = xs
        .windows(3)
        .filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0)
        .count();
    assert!(
        turns >= 2,
        "it should have turned at a wall at least twice: {turns}"
    );
}

#[test]
fn wrap_brings_a_point_in_on_the_other_side() {
    let mut device = device();
    device.values.count = 1.0;
    device.values.motion = 1.0;
    device.values.edges = 0.0;
    device.values.bounce_speed = 6.0;
    device.values.bounce_heading_spread = 0.0;
    let blocks = Rig::new(&device).run(4_000);
    let xs: Vec<f32> = blocks
        .iter()
        .map(|b| position(of_output(b, UPDATE)[0]).0)
        .collect();
    assert!(xs.iter().all(|x| (0.0..=10.0).contains(x)));
    let jumps = xs.windows(2).filter(|w| (w[1] - w[0]).abs() > 5.0).count();
    assert!(jumps >= 1, "a wrap is a jump across the room: {xs:?}");
}

#[test]
fn clamp_holds_a_point_at_the_wall_and_a_held_field_goes_quiet() {
    let mut device = device();
    device.values.motion = 1.0;
    device.values.edges = 2.0;
    device.values.bounce_speed = 6.0;
    device.values.keep_alive = 0.0;
    let blocks = Rig::new(&device).run(8_000);
    let last = of_output(blocks.last().unwrap(), UPDATE);
    // Whichever way it faced, a point in a corner or on a wall stops there; once every point has,
    // the field is still and silent at Keep-alive 0.
    let still_since = blocks.iter().rposition(|b| !b.messages.is_empty()).unwrap();
    assert!(still_since < blocks.len() - 5, "the field never settled");
    let _ = last;
}

#[test]
fn drift_gathers_round_its_centre_within_about_its_spread_while_it_wanders() {
    let farthest = |spread: f64| {
        let mut device = device();
        device.values.motion = 0.0;
        device.values.spread = spread;
        device.values.drift_speed = 2.0;
        device.values.drift_wander = 1.0;
        device.values.edges = 0.0;
        let blocks = Rig::new(&device).run(20_000);
        let mut farthest = 0.0f32;
        for block in blocks.iter().filter(|b| b.at.0 > 1_000_000_000) {
            for message in of_output(block, UPDATE) {
                let (x, y) = position(message);
                farthest = farthest.max(((x - 5.0).powi(2) + (y - 4.0).powi(2)).sqrt());
            }
        }
        let moved =
            of_output(&blocks[100], UPDATE)[0].args != of_output(&blocks[200], UPDATE)[0].args;
        assert!(moved, "and it does move");
        farthest
    };
    let (tight, loose) = (farthest(1.0), farthest(4.0));
    assert!(tight < 2.5, "spread 1 strayed {tight} from the centre");
    assert!(
        loose > tight + 1.0,
        "spread 4 should roam wider: {loose} against {tight}"
    );
}

/// The least distance between any two points sent in one tick.
fn closest(block: &Block) -> f32 {
    let points: Vec<_> = of_output(block, UPDATE).into_iter().map(position).collect();
    let mut least = f32::MAX;
    for (i, a) in points.iter().enumerate() {
        for b in &points[i + 1..] {
            least = least.min(((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt());
        }
    }
    least
}

#[test]
fn flock_separation_keeps_points_further_apart_and_the_speed_limit_holds() {
    let mean_closest = |separation: f64| {
        let mut device = device();
        device.values.count = 12.0;
        device.values.motion = 3.0;
        device.values.spread = 0.5;
        device.values.flock_separation = separation;
        device.values.flock_cohesion = 1.0;
        device.values.flock_speed_limit = 1.5;
        device
            .settings
            .update
            .arguments
            .push(TemplateArgument::point(PointField::Vx));
        device
            .settings
            .update
            .arguments
            .push(TemplateArgument::point(PointField::Vy));
        let blocks = Rig::new(&device).run(10_000);
        for block in &blocks {
            for message in of_output(block, UPDATE) {
                let (OscArgument::Float(vx), OscArgument::Float(vy)) =
                    (&message.args[5], &message.args[6])
                else {
                    panic!("velocities are Floats")
                };
                assert!(
                    (vx * vx + vy * vy).sqrt() <= 1.5 + 1e-4,
                    "over the speed limit"
                );
            }
        }
        let late: Vec<f32> = blocks[200..].iter().map(closest).collect();
        late.iter().sum::<f32>() / late.len() as f32
    };
    let (none, wide) = (mean_closest(0.0), mean_closest(1.0));
    assert!(
        wide > none + 0.2,
        "separation 1 should keep points apart: {wide} against {none}"
    );
}

#[test]
fn a_size_spread_gives_each_point_its_own_size_and_never_a_negative_one() {
    let mut device = device();
    device.values.size = 1.0;
    device.values.size_spread = 3.0;
    device.values.count = 8.0;
    let blocks = Rig::new(&device).run(200);
    let sizes: Vec<f32> = of_output(&blocks[0], UPDATE)
        .into_iter()
        .map(size)
        .collect();
    assert!(sizes.iter().all(|s| *s >= 0.0));
    assert!(
        sizes.contains(&0.0),
        "a wide spread clamps some at 0: {sizes:?}"
    );
    assert!(sizes.windows(2).any(|w| w[0] != w[1]));
}

// ---- Timing: Rate, Keep-alive, ticks ----

#[test]
fn the_period_is_the_inverse_of_the_rate() {
    for rate in [1.0, 10.0, 25.0, 60.0] {
        let mut device = device();
        device.values.rate = rate;
        let mut rig = Rig::new(&device);
        let block = rig.render(RunTime(0));
        let period = block.next.0 - block.at.0;
        let wanted = (1.0e9 / rate) as i64;
        assert!(
            (period as i64 - wanted).abs() <= 1,
            "rate {rate}: period {period}"
        );
    }
}

// ---- Edits, carry and farewell ----

#[test]
fn a_template_edit_keeps_the_points_where_they_were_and_resends_them() {
    let device = device();
    let mut rig = Rig::new(&device);
    let before = rig.run(1_000);
    let mut edited = device.clone();
    edited.settings.update.address = OscAddress::Relative("/moved".into());
    let carried: Box<dyn Generator> = Box::new(std::mem::replace(
        &mut rig.particles,
        Particles::build(&edited, None),
    ));
    rig.particles = Particles::build(&edited, Some(carried));
    let after = rig.render(ms(1_040));
    assert!(
        of_output(&after, START).is_empty(),
        "no new Starts: the points live on"
    );
    let was: Vec<_> = of_output(before.last().unwrap(), UPDATE)
        .iter()
        .map(|m| position(m))
        .collect();
    let now: Vec<_> = of_output(&after, UPDATE)
        .iter()
        .map(|m| position(m))
        .collect();
    assert_eq!(now.len(), 3);
    for (was, now) in was.iter().zip(&now) {
        assert!(
            (was.0 - now.0).abs() < 0.2 && (was.1 - now.1).abs() < 0.2,
            "{was:?} to {now:?}"
        );
    }
}

#[test]
fn moving_the_bounds_keeps_each_point_at_its_place_in_units_inside_the_new_room() {
    let device = device();
    let mut rig = Rig::new(&device);
    rig.run(400);
    let was: Vec<_> = of_output(&rig.render(ms(440)), UPDATE)
        .iter()
        .map(|m| position(m))
        .collect();
    let mut edited = device.clone();
    edited.settings.bounds = ParticleBounds {
        x_min: 0.0,
        x_max: 20.0,
        y_min: 0.0,
        y_max: 16.0,
    };
    let carried: Box<dyn Generator> = Box::new(std::mem::replace(
        &mut rig.particles,
        Particles::build(&edited, None),
    ));
    rig.particles = Particles::build(&edited, Some(carried));
    let now: Vec<_> = of_output(&rig.render(ms(480)), UPDATE)
        .iter()
        .map(|m| position(m))
        .collect();
    for (was, now) in was.iter().zip(&now) {
        assert!(
            (was.0 - now.0).abs() < 0.2 && (was.1 - now.1).abs() < 0.2,
            "{was:?} to {now:?}"
        );
    }
}

#[test]
fn farewell_ends_every_live_point_once_and_sends_no_update() {
    let mut rig = Rig::new(&device());
    rig.run(400);
    let window = Window {
        index: 99,
        from: ms(400),
        to: ms(400),
    };
    let values = initial(&ParticleValues::default());
    let mut random = Random::new(1);
    let mut tick = Tick::new(window, &values, &mut random, 3);
    rig.particles.farewell(&mut tick);
    let (messages, faults) = tick.finish();
    assert_eq!(faults, Faults::default());
    let ends: Vec<_> = messages
        .iter()
        .map(|m| (m.output, m.args.clone()))
        .collect();
    assert_eq!(
        ends,
        (0..3)
            .map(|i| (END, vec![OscArgument::Int(i)]))
            .collect::<Vec<_>>()
    );
    // Said once: a second farewell has nothing left to say.
    let mut tick = Tick::new(window, &values, &mut random, 3);
    rig.particles.farewell(&mut tick);
    assert!(tick.finish().0.is_empty());
}

#[test]
fn farewell_covers_a_point_shrinking_out_and_one_whose_end_is_still_to_go() {
    let mut device = device();
    device.values.shrink_out = 5.0;
    let mut rig = Rig::new(&device).set(100, P::Count, 1.0);
    rig.run(200);
    let window = Window {
        index: 99,
        from: ms(200),
        to: ms(200),
    };
    let mut values = initial(&device.values);
    values[P::Count.index()] = 1.0;
    let mut random = Random::new(1);
    let mut tick = Tick::new(window, &values, &mut random, 3);
    rig.particles.farewell(&mut tick);
    assert_eq!(
        tick.finish().0.len(),
        3,
        "the two shrinking and the one standing"
    );
}

// ---- Frame form ----

#[test]
fn the_frame_form_sends_a_count_then_every_point_and_a_last_empty_frame_when_all_have_gone() {
    let mut device = device();
    device.settings.form = ParticleForm::Frame;
    let mut rig = Rig::new(&device).set(400, P::Clear, 1.0);
    let blocks = rig.run(1_000);
    let first = of_output(&blocks[0], UPDATE);
    assert_eq!(first.len(), 1, "one frame");
    assert_eq!(first[0].args.len(), 1 + 3 * 5);
    assert_eq!(first[0].args[0], OscArgument::Int(3));
    let frames: Vec<_> = blocks.iter().flat_map(|b| of_output(b, UPDATE)).collect();
    let last = frames.last().unwrap();
    assert_eq!(
        last.args,
        [OscArgument::Int(0)],
        "an empty frame empties the receiver"
    );
    assert!(
        frames[..frames.len() - 1]
            .iter()
            .all(|f| f.args[0] != OscArgument::Int(0))
    );
    // And then nothing.
    assert!(blocks.last().unwrap().messages.is_empty());
}

// ---- Robustness ----

#[test]
fn nonsense_values_are_taken_in_and_never_put_out() {
    let mut device = device();
    device.settings.start = None;
    let mut rig = Rig::new(&device);
    for (i, bad) in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -1.0e300,
        1.0e300,
    ]
    .into_iter()
    .enumerate()
    {
        let mut values = initial(&device.values);
        for (slot, value) in values.iter_mut().enumerate() {
            if (slot + i) % 2 == 0 {
                *value = bad;
            }
        }
        let blocks: Vec<_> = (0..10)
            .map(|k| {
                let window = Window {
                    index: 0,
                    from: ms(i as u64 * 400 + k * 40),
                    to: ms(i as u64 * 400 + k * 40 + 40),
                };
                let mut random = Random::new(1);
                let mut tick = Tick::new(window, &values, &mut random, 2);
                rig.particles.render(&mut tick);
                tick.finish()
            })
            .collect();
        for (messages, faults) in blocks {
            assert_eq!(
                faults.count(Fault::NonFinite),
                0,
                "a non-finite float was emitted"
            );
            for message in messages {
                for arg in message.args {
                    if let OscArgument::Float(v) = arg {
                        assert!(v.is_finite());
                    }
                }
            }
        }
    }
}

// ---- Ids: an edit of the offset ----

/// Swap the generator for one built from `edited`, carrying the old one over, as a host does
/// when a device's settings change.
fn rebuild(rig: &mut Rig, edited: &ParticlesDevice) {
    let carried: Box<dyn Generator> = Box::new(std::mem::replace(
        &mut rig.particles,
        Particles::build(edited, None),
    ));
    rig.particles = Particles::build(edited, Some(carried));
}

#[test]
fn changing_the_id_offset_ends_each_live_point_under_its_old_id_and_starts_it_under_the_new_one() {
    let mut device = device();
    device.values.shrink_out = 1.0;
    // Count falls at 300 ms, so slot 2 is shrinking out when the offset changes at 440 ms.
    let mut rig = Rig::new(&device)
        .set(300, P::Count, 2.0)
        .set(1_500, P::Clear, 1.0);
    let mut blocks = rig.run(400);
    let mut edited = device.clone();
    edited.settings.id_offset = 10;
    rebuild(&mut rig, &edited);
    let change = rig.render(ms(440));
    let ids = |output| {
        of_output(&change, output)
            .into_iter()
            .map(id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(END),
        [0, 1, 2],
        "each live point ends under the id the receiver has"
    );
    assert_eq!(ids(START), [10, 11, 12], "and starts under its new one");
    assert_eq!(ids(UPDATE), [10, 11, 12], "and is updated under it");
    // End, Start, Update, in that order within the tick.
    let order: Vec<u8> = change.messages.iter().map(|m| m.output).collect();
    assert_eq!(
        order,
        [END, END, END, START, START, START, UPDATE, UPDATE, UPDATE]
    );
    blocks.push(change);
    blocks.extend((12..=100).map(|i| rig.render(ms(i * 40))));
    // The receiver's view: it is told of an id by a Start, hears Updates only for an id it has,
    // and every id that got a Start gets an End exactly once.
    let mut alive = std::collections::BTreeSet::new();
    let mut started = std::collections::BTreeMap::new();
    let mut ended = std::collections::BTreeMap::new();
    for block in &blocks {
        for message in &block.messages {
            let id = id(message);
            match message.output {
                START => {
                    assert!(alive.insert(id), "id {id} started twice");
                    *started.entry(id).or_insert(0) += 1;
                }
                UPDATE => assert!(alive.contains(&id), "id {id} updated without a Start"),
                _ => {
                    assert!(alive.remove(&id), "id {id} ended without being alive");
                    *ended.entry(id).or_insert(0) += 1;
                }
            }
        }
    }
    assert_eq!(started, ended, "every Start has its one End");
    assert!(alive.is_empty());
    assert_eq!(
        started.keys().copied().collect::<Vec<_>>(),
        [0, 1, 2, 10, 11, 12]
    );
}

#[test]
fn an_offset_edited_twice_before_a_render_ends_the_ids_the_receiver_has() {
    let device = device();
    let mut rig = Rig::new(&device);
    rig.run(200);
    for offset in [10, 20] {
        let mut edited = device.clone();
        edited.settings.id_offset = offset;
        rebuild(&mut rig, &edited);
    }
    let change = rig.render(ms(240));
    let ids = |output| {
        of_output(&change, output)
            .into_iter()
            .map(id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(END), [0, 1, 2]);
    assert_eq!(ids(START), [20, 21, 22]);
}

// ---- Values that changed before the span ----

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    /// Windows still do not matter when points were leaving as the span began (Count to 0 or
    /// Clear on shortly before it, so they end part-way through a window) and, maybe, came back:
    /// the Orbit phase and every point are the same however the span is cut.
    #[test]
    fn windows_do_not_matter_after_the_values_changed_before_the_span(
        fractions in proptest::collection::vec(0.0..=1.0f64, P::ALL.len()),
        seed in any::<u64>(),
        leave_before in 1..=600u64,
        shrink in 0.2..2.0f64,
        by_clear in any::<bool>(),
        back in any::<bool>(),
        cuts in proptest::collection::vec(1..=1000u64, 1..8),
    ) {
        let mut device = ParticlesDevice::default();
        device.settings.seed = seed;
        device.values = values_from(&fractions);
        device.values.motion = 2.0;
        device.values.count = device.values.count.max(3.0);
        device.values.clear = 0.0;
        device.values.shrink_out = shrink;
        const PREFIX_MS: u64 = 1_000;
        let run = |ends: Vec<u64>| {
            let mut rig = Rig::new(&device);
            let (leave, value, home) = if by_clear {
                (P::Clear, 1.0, 0.0)
            } else {
                (P::Count, 0.0, device.values.count)
            };
            rig = rig.set(PREFIX_MS - leave_before, leave, value);
            if back {
                rig = rig.set(PREFIX_MS, leave, home);
            }
            for i in 0..=PREFIX_MS / 40 {
                rig.render(ms(i * 40));
            }
            rig.render(ms(PREFIX_MS));
            for to in ends {
                rig.render(ms(PREFIX_MS + to));
            }
            state(&rig.particles)
        };
        let end: u64 = cuts.iter().sum();
        let mut at = 0;
        let many: Vec<u64> = cuts.iter().map(|cut| { at += cut; at }).collect();
        let few: Vec<u64> = (1..=end.div_ceil(1000)).map(|i| (i * 1000).min(end)).collect();
        prop_assert_eq!(run(many), run(few));
    }
}

// ---- The edges, on the simulation's own state ----

/// Run the simulation by itself, one fixed step at a time, `steps` of them, handing each step's
/// state to `check`. This is before anything is sent, so a send-side clamp hides nothing.
fn drive(
    values: &ParticleValues,
    seed: u64,
    steps: u64,
    mut check: impl FnMut(&Sim, &Params, u64),
) {
    let space = Space::new(&ParticleBounds::default());
    let params = Params::read(|parameter| values.get(parameter), &space);
    let mut sim = Sim::new(space);
    let mut random = Random::new(seed);
    sim.retarget(&params);
    for slot in 0..params.target {
        sim.spawn(slot, &params, &mut || random.next_f64());
    }
    for step in 1..=steps {
        sim.advance(RunTime(step * STEP_NANOS), &params, &mut || {
            random.next_f64()
        });
        check(&sim, &params, step);
    }
}

fn live(sim: &Sim) -> impl Iterator<Item = (usize, &sim::Point)> {
    sim.life
        .iter()
        .enumerate()
        .filter(|(_, life)| matches!(life, Life::Live | Life::Leaving))
        .map(|(slot, _)| (slot, &sim.points[slot]))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever the motion, under each Edges mode every point stays inside the room.
    #[test]
    fn every_edges_mode_keeps_every_point_in_the_room(
        fractions in proptest::collection::vec(0.0..=1.0f64, P::ALL.len()),
        seed in any::<u64>(),
        edges in 0..3usize,
        motion in 0..4usize,
    ) {
        let mut values = values_from(&fractions);
        values.edges = edges as f64;
        values.motion = motion as f64;
        let mut failure = None;
        drive(&values, seed, 600, |sim, _, step| {
            for (slot, p) in live(sim) {
                let inside = (0.0..=sim.space.width).contains(&p.x)
                    && (0.0..=sim.space.height).contains(&p.y);
                if !inside && failure.is_none() {
                    failure = Some(format!("slot {slot} at ({}, {}) after step {step}", p.x, p.y));
                }
            }
        });
        prop_assert!(failure.is_none(), "{:?}", failure);
    }

    /// What each mode does to a straight-line mover: Wrap leaves its velocity alone, Bounce
    /// reflects it exactly when the step would have left the room, Clamp never leaves it pointing
    /// out of the room from an edge.
    #[test]
    fn the_edges_act_on_a_points_velocity_as_they_say(
        fractions in proptest::collection::vec(0.0..=1.0f64, P::ALL.len()),
        seed in any::<u64>(),
        edges in 0..3usize,
    ) {
        let mut values = values_from(&fractions);
        values.edges = edges as f64;
        values.motion = 1.0;
        values.bounce_speed = values.bounce_speed.max(2.0);
        let mut previous: Vec<Option<(f64, f64, f64, f64)>> = vec![None; MAX_POINTS];
        let mut failure = None;
        drive(&values, seed, 800, |sim, _, step| {
            let (width, height) = (sim.space.width, sim.space.height);
            for (slot, p) in live(sim) {
                if let Some((x, y, vx, vy)) = previous[slot] {
                    let (ex, ey) = (x + vx * STEP, y + vy * STEP);
                    let same = |a: f64, b: f64| (a - b).abs() < 1e-9;
                    let ok = match edges {
                        // Wrap: the velocity is untouched.
                        0 => same(p.vx, vx) && same(p.vy, vy),
                        // Bounce: reflected on exactly the axes the step would have left.
                        1 => {
                            let flip = |out: bool, was: f64, now: f64| {
                                if out { same(now, -was) } else { same(now, was) }
                            };
                            flip(!(0.0..=width).contains(&ex), vx, p.vx)
                                && flip(!(0.0..=height).contains(&ey), vy, p.vy)
                        }
                        // Clamp: at an edge, never moving out of the room.
                        _ => {
                            (p.x != 0.0 || p.vx >= 0.0)
                                && (p.x != width || p.vx <= 0.0)
                                && (p.y != 0.0 || p.vy >= 0.0)
                                && (p.y != height || p.vy <= 0.0)
                        }
                    };
                    if !ok && failure.is_none() {
                        failure = Some(format!(
                            "edges {edges}, slot {slot}, step {step}: ({x}, {y}) v ({vx}, {vy}) became ({}, {}) v ({}, {})",
                            p.x, p.y, p.vx, p.vy
                        ));
                    }
                }
                previous[slot] = Some((p.x, p.y, p.vx, p.vy));
            }
        });
        prop_assert!(failure.is_none(), "{:?}", failure);
    }
}

// ---- The view ----

/// After every render, the view holds each point the tick's Update carried, in order, at the x,
/// y and size it carried (the default templates: id, x, y, size), Leaving points included. Before
/// the first render it is empty.
#[test]
fn the_view_shows_what_the_ticks_updates_carry() {
    let mut device = ParticlesDevice::default();
    device.values.size_spread = 0.5;
    device.values.expand_in = 0.2;
    device.values.shrink_out = 0.3;
    let mut rig = Rig::new(&device)
        .set(600, P::Count, 5.0)
        .set(1200, P::Count, 2.0)
        .set(1700, P::Clear, 1.0)
        .set(2300, P::Clear, 0.0);
    let mut view = PointsView::EMPTY;
    assert!(rig.particles.view(&mut view), "Particles has a view");
    assert!(
        view.points().is_empty(),
        "no points before the first render"
    );
    let (mut compared, mut leaving) = (0, 0);
    for i in 0..=3000 / 40 {
        let block = rig.render(ms(i * 40));
        view.clear(block.tick);
        assert!(rig.particles.view(&mut view));
        let shown = view.points().to_vec();
        leaving += rig
            .particles
            .sim
            .life
            .iter()
            .filter(|l| **l == Life::Leaving)
            .count();
        let updates = of_output(&block, UPDATE);
        if updates.is_empty() {
            continue;
        }
        let carried: Vec<ViewPoint> = updates
            .iter()
            .map(|message| match message.args[..] {
                [
                    OscArgument::Int(_),
                    OscArgument::Float(x),
                    OscArgument::Float(y),
                    OscArgument::Float(size),
                    ..,
                ] => ViewPoint { x, y, size },
                ref other => panic!("an Update of id, x, y, size, not {other:?}"),
            })
            .collect();
        assert_eq!(shown, carried, "tick {}", block.tick);
        compared += 1;
    }
    assert!(compared > 40, "only {compared} ticks carried an Update");
    assert!(leaving > 0, "no point was ever leaving");
}
