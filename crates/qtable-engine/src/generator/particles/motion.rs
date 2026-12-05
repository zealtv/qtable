//! How a point moves in one fixed step, in each motion mode, and what the edges do to it.
//!
//! Everything here works in the simulation's own space: the bounds scaled by their larger span, so
//! the room is `0..width` by `0..height` with one of them 1, and a length in the device's units is
//! that length over the scale (one scale for both axes, so a circle stays a circle). Every
//! transcendental function comes from `libm`, so a recorded stream matches on every platform.
use super::sim::{Point, Space};
use crate::model::{MAX_POINTS, ParticleEdges, ParticleMotion};
use std::f64::consts::{PI, TAU};

/// The length of the fixed step, in run time. Each step ends on a multiple of it, so where the
/// points are depends on the run time reached and never on how the windows fell.
pub const STEP_NANOS: u64 = 5_000_000;
/// The step, in seconds.
pub const STEP: f64 = STEP_NANOS as f64 / 1.0e9;

/// How fast a Drift point's heading wanders at Drift Wander 1, in radians a second at a step.
const DRIFT_TURN: f64 = 6.0;
/// How fast a Drift point beyond its Spread turns back toward the centre, in radians a second.
const DRIFT_GATHER: f64 = 8.0;
/// The golden-ratio conjugate: spreads orbit phases and clones evenly for any count.
const GOLDEN: f64 = 0.618_033_988_749_894_9;
/// The least a Flock point's speed, as a fraction of the speed limit, so a flock never stalls.
const FLOCK_MIN_SPEED: f64 = 0.3;
/// Flock's gains: how hard the three rules and the heading pull, per second.
const FLOCK_SEPARATION_GAIN: f64 = 10.0;
const FLOCK_ALIGNMENT_GAIN: f64 = 3.0;
const FLOCK_COHESION_GAIN: f64 = 1.0;
const FLOCK_HEADING_PULL: f64 = 0.05;

/// The parameters a step reads, in the simulation's space (lengths over the scale).
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub mode: ParticleMotion,
    pub edges: ParticleEdges,
    pub centre_x: f64,
    pub centre_y: f64,
    pub spread: f64,
    pub drift_speed: f64,
    pub drift_wander: f64,
    pub bounce_speed: f64,
    pub bounce_heading_spread: f64,
    pub orbit_centre_x: f64,
    pub orbit_centre_y: f64,
    pub orbit_radius: f64,
    pub orbit_period: f64,
    pub orbit_phase_spread: f64,
    pub flock_speed_limit: f64,
    pub flock_separation: f64,
    pub flock_alignment: f64,
    pub flock_cohesion: f64,
    pub flock_heading: f64,
}

pub fn sin_cos(angle: f64) -> (f64, f64) {
    libm::sincos(angle)
}

pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// The even offset, in turns, that slot `slot` takes round an orbit at Phase Spread 1.
pub fn orbit_offset(slot: usize) -> f64 {
    (slot as f64 * GOLDEN).fract()
}

/// The speed a freshly spawned point starts at, in the mode chosen, given `draw` in `[0, 1)`.
pub fn spawn_speed(motion: &Motion, draw: f64) -> f64 {
    match motion.mode {
        ParticleMotion::Drift => motion.drift_speed,
        ParticleMotion::Bounce => motion.bounce_speed,
        ParticleMotion::Orbit => orbit_speed(motion),
        ParticleMotion::Flock => motion.flock_speed_limit * (FLOCK_MIN_SPEED + 0.7 * draw),
    }
}

/// The speed round the orbit, in space units a second.
fn orbit_speed(motion: &Motion) -> f64 {
    TAU * motion.orbit_radius / motion.orbit_period
}

/// Put a point on its orbit, at the orbit's phase now.
pub fn place_on_orbit(point: &mut Point, slot: usize, phase: f64, motion: &Motion, space: &Space) {
    let angle = TAU * (phase + motion.orbit_phase_spread * orbit_offset(slot));
    let (sin, cos) = sin_cos(angle);
    point.x = motion.orbit_centre_x + motion.orbit_radius * cos;
    point.y = motion.orbit_centre_y + motion.orbit_radius * sin;
    let speed = orbit_speed(motion);
    point.vx = -sin * speed;
    point.vy = cos * speed;
    point.heading = angle + PI / 2.0;
    edges(point, space, motion.edges);
}

/// Move one point on by a step. `draw` yields the next number in `[0, 1)` from the stream.
pub fn step_point(
    point: &mut Point,
    slot: usize,
    orbit_phase: f64,
    motion: &Motion,
    space: &Space,
    draw: &mut impl FnMut() -> f64,
) {
    match motion.mode {
        ParticleMotion::Drift => {
            let turn = (2.0 * draw() - 1.0) * motion.drift_wander * DRIFT_TURN * STEP.sqrt();
            point.heading += turn;
            let (dx, dy) = (motion.centre_x - point.x, motion.centre_y - point.y);
            let distance = (dx * dx + dy * dy).sqrt();
            if distance > motion.spread {
                // Beyond its Spread a point turns back toward the centre, harder the farther out.
                let want = atan2(dy, dx);
                let difference = wrap_pi(want - point.heading);
                let pull = ((distance - motion.spread) / motion.spread.max(1.0e-3)).min(1.0);
                point.heading += difference * pull * (DRIFT_GATHER * STEP).min(1.0);
            }
            run_straight(point, motion.drift_speed, motion.edges, space);
        }
        ParticleMotion::Bounce => run_straight(point, motion.bounce_speed, motion.edges, space),
        ParticleMotion::Orbit => place_on_orbit(point, slot, orbit_phase, motion, space),
        // Flock moves in `step_flock`, which sees every point at once.
        ParticleMotion::Flock => {}
    }
    point.heading = point.heading.rem_euclid(TAU);
}

/// A point on its heading at `speed`, then the edges.
fn run_straight(point: &mut Point, speed: f64, mode: ParticleEdges, space: &Space) {
    let (sin, cos) = sin_cos(point.heading);
    point.vx = speed * cos;
    point.vy = speed * sin;
    point.x += point.vx * STEP;
    point.y += point.vy * STEP;
    edges(point, space, mode);
}

/// The flock's step: every point in `active` (slot numbers, ascending, indices into `all`) feels
/// the others as they stood at the start of the step.
pub fn step_flock(all: &mut [Point], active: &[usize], motion: &Motion, space: &Space) {
    let count = active.len();
    let limit = motion.flock_speed_limit;
    let floor = limit * FLOCK_MIN_SPEED;
    let (heading_sin, heading_cos) = sin_cos(motion.flock_heading * TAU);
    // The others as they stood at the start of the step, so the order points are visited in
    // changes nothing.
    let mut start = [(0.0, 0.0, 0.0, 0.0); MAX_POINTS];
    let (mut sum_vx, mut sum_vy) = (0.0, 0.0);
    for (place, &index) in active.iter().enumerate() {
        let point = &all[index];
        start[place] = (point.x, point.y, point.vx, point.vy);
        sum_vx += point.vx;
        sum_vy += point.vy;
    }
    let others = count.saturating_sub(1) as f64;
    for (place, &index) in active.iter().enumerate() {
        let (me_x, me_y, me_vx, me_vy) = start[place];
        let (mut push_x, mut push_y) = (0.0, 0.0);
        let (mut toward_x, mut toward_y) = (0.0, 0.0);
        for (other_place, &(x, y, _, _)) in start[..count].iter().enumerate() {
            if other_place == place {
                continue;
            }
            let (mut dx, mut dy) = (x - me_x, y - me_y);
            if motion.edges == ParticleEdges::Wrap {
                dx = nearest(dx, space.width);
                dy = nearest(dy, space.height);
            }
            toward_x += dx;
            toward_y += dy;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance < motion.flock_separation {
                let weight = 1.0 - distance / motion.flock_separation;
                if distance > 1.0e-9 {
                    push_x -= dx / distance * weight;
                    push_y -= dy / distance * weight;
                } else {
                    // Two points on one spot part along a direction their slots fix.
                    let (sin, cos) = sin_cos(index as f64 * 2.4);
                    push_x += cos * weight;
                    push_y += sin * weight;
                }
            }
        }
        let (mut ax, mut ay) = (
            push_x * limit * FLOCK_SEPARATION_GAIN,
            push_y * limit * FLOCK_SEPARATION_GAIN,
        );
        if others > 0.0 {
            let (mean_vx, mean_vy) = ((sum_vx - me_vx) / others, (sum_vy - me_vy) / others);
            ax += motion.flock_alignment * (mean_vx - me_vx) * FLOCK_ALIGNMENT_GAIN;
            ay += motion.flock_alignment * (mean_vy - me_vy) * FLOCK_ALIGNMENT_GAIN;
            ax += motion.flock_cohesion * toward_x / others * FLOCK_COHESION_GAIN;
            ay += motion.flock_cohesion * toward_y / others * FLOCK_COHESION_GAIN;
        }
        ax += (limit * heading_cos - me_vx) * FLOCK_HEADING_PULL;
        ay += (limit * heading_sin - me_vy) * FLOCK_HEADING_PULL;
        let mut vx = me_vx + ax * STEP;
        let mut vy = me_vy + ay * STEP;
        let speed = (vx * vx + vy * vy).sqrt();
        if speed > limit {
            vx *= limit / speed;
            vy *= limit / speed;
        } else if speed < floor {
            if speed > 1.0e-12 {
                vx *= floor / speed;
                vy *= floor / speed;
            } else {
                // Standing still: go where the heading says.
                vx = floor * heading_cos;
                vy = floor * heading_sin;
            }
        }
        let point = &mut all[index];
        point.vx = vx;
        point.vy = vy;
        point.x += vx * STEP;
        point.y += vy * STEP;
        edges(point, space, motion.edges);
        point.heading = atan2(point.vy, point.vx).rem_euclid(TAU);
    }
}

/// `delta` as the shortest way round a space `size` wide.
fn nearest(delta: f64, size: f64) -> f64 {
    if delta > size / 2.0 {
        delta - size
    } else if delta < -size / 2.0 {
        delta + size
    } else {
        delta
    }
}

fn wrap_pi(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// What the edges do to a point that has moved: wrap it round, fold it back (the velocity turning
/// with it), or hold it at the edge.
pub fn edges(point: &mut Point, space: &Space, mode: ParticleEdges) {
    let (x, vx, flipped_x) = along(point.x, point.vx, space.width, mode);
    let (y, vy, flipped_y) = along(point.y, point.vy, space.height, mode);
    point.x = x;
    point.y = y;
    point.vx = vx;
    point.vy = vy;
    if flipped_x {
        point.heading = PI - point.heading;
    }
    if flipped_y {
        point.heading = -point.heading;
    }
}

/// One axis of `edges`: the position and velocity back inside `0..size`, and whether the
/// velocity's sign turned.
fn along(position: f64, velocity: f64, size: f64, mode: ParticleEdges) -> (f64, f64, bool) {
    if size.is_nan() || size <= 0.0 {
        return (0.0, 0.0, false);
    }
    match mode {
        ParticleEdges::Wrap => {
            let wrapped = position.rem_euclid(size);
            (if wrapped >= size { 0.0 } else { wrapped }, velocity, false)
        }
        ParticleEdges::Bounce => {
            if (0.0..=size).contains(&position) {
                return (position, velocity, false);
            }
            // Fold the line into the room: an even number of room-widths out keeps the
            // direction, an odd number mirrors it.
            let laps = (position / size).floor();
            let rest = position - laps * size;
            if laps.rem_euclid(2.0) == 0.0 {
                (rest.min(size), velocity, false)
            } else {
                ((size - rest).clamp(0.0, size), -velocity, true)
            }
        }
        ParticleEdges::Clamp => {
            let held = position.clamp(0.0, size);
            let pressing =
                (position < 0.0 && velocity < 0.0) || (position > size && velocity > 0.0);
            (held, if pressing { 0.0 } else { velocity }, false)
        }
    }
}
