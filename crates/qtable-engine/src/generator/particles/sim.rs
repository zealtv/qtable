//! The simulation's state and its life cycle: the points in their fixed slots, how they appear
//! (Expand in) and leave (Shrink out), and the fixed step that moves them on.
//!
//! State is a function of the seed, the parameter values at each window's end and the windows. The
//! step is `motion::STEP`, aligned to run time, so a window of any length reaches the same points
//! as the shorter windows it replaces (while the values stay put). Nothing here allocates: the
//! slots are one array, and a step's scratch lives on the stack.
use super::motion::{self, Motion, STEP, STEP_NANOS};
use crate::generator::RunTime;
use crate::model::{
    MAX_POINTS, ParticleBounds, ParticleEdges, ParticleMotion, ParticleParameter as P,
};

/// The largest magnitude a parameter value is read at: the bounds' own limit, far past any room
/// and well inside an OSC float.
const MAX_VALUE: f64 = 1.0e9;

/// The most steps one render runs. A window is at most a second (200 steps) by the contract; a
/// longer gap (a caller outside it) runs the last of it only, so a stray instant cannot stall.
const MAX_STEPS: u64 = 400;

/// The bounds as the simulation sees them: the origin, the one scale both axes share (the larger
/// span) and the room that leaves, `0..width` by `0..height`, one of them 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub x_min: f64,
    pub y_min: f64,
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    /// The bounds as sent, in single precision, so a position never goes out past one.
    pub x_range: (f32, f32),
    pub y_range: (f32, f32),
}

impl Space {
    pub fn new(bounds: &ParticleBounds) -> Self {
        let scale = bounds.size_scale();
        Self {
            x_min: bounds.x_min,
            y_min: bounds.y_min,
            scale,
            width: bounds.x_span() / scale,
            height: bounds.y_span() / scale,
            x_range: (bounds.x_min as f32, bounds.x_max as f32),
            y_range: (bounds.y_min as f32, bounds.y_max as f32),
        }
    }

    pub fn x_units(&self, x: f64) -> f64 {
        self.x_min + x * self.scale
    }

    pub fn y_units(&self, y: f64) -> f64 {
        self.y_min + y * self.scale
    }

    pub fn x_normal(&self, units: f64) -> f64 {
        (units - self.x_min) / self.scale
    }

    pub fn y_normal(&self, units: f64) -> f64 {
        (units - self.y_min) / self.scale
    }
}

/// Where a slot is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    /// No point.
    Absent,
    /// A point, appearing or full size.
    Live,
    /// A point shrinking out; its End goes when it reaches nothing.
    Leaving,
    /// A point gone whose End has not yet been sent.
    Ended,
}

/// One point, in the simulation's space.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    /// Where it faces, in radians: Drift and Bounce move along it, and a mode that moves another
    /// way keeps it pointing where the point goes, so a change of mode carries on.
    pub heading: f64,
    /// Its own draw for Size Spread, in `[-1, 1)`: a size is Size plus this times the spread.
    pub size_draw: f64,
    /// How much of its size it shows: 0 appearing or gone, 1 full.
    pub factor: f64,
    /// What the last Update said (NaN before any), to tell whether anything has moved since.
    pub sent_x: f64,
    pub sent_y: f64,
    pub sent_size: f64,
}

impl Point {
    const NONE: Self = Self {
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: 0.0,
        heading: 0.0,
        size_draw: 0.0,
        factor: 0.0,
        sent_x: f64::NAN,
        sent_y: f64::NAN,
        sent_size: f64::NAN,
    };

    /// Whether the point differs from what its last Update said.
    pub fn moved(&self, size: f64) -> bool {
        // NaN (never sent) is never equal, so a new point always counts as moved.
        self.x != self.sent_x || self.y != self.sent_y || size != self.sent_size
    }
}

/// The parameters of one render, read at its window's end and put in the simulation's space.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// How many points there should be: Count, or none while Clear is on.
    pub target: usize,
    pub size: f64,
    pub size_spread: f64,
    pub expand_in: f64,
    pub shrink_out: f64,
    pub motion: Motion,
    pub rate: f64,
    pub keep_alive: f64,
}

impl Params {
    /// Read the parameters through `value` (the tick's `value`, by parameter).
    pub fn read(value: impl Fn(P) -> f64, space: &Space) -> Self {
        // A value outside any range the device allows (the host sanitises, but a generator
        // trusts nothing it reads) is held to a magnitude an OSC float can carry.
        let get = |parameter: P| {
            let v = value(parameter);
            if v.is_finite() {
                v.clamp(-MAX_VALUE, MAX_VALUE)
            } else {
                0.0
            }
        };
        let length = |parameter: P| (get(parameter) / space.scale).max(0.0);
        let clear = get(P::Clear) >= 0.5;
        let count = get(P::Count).round().clamp(0.0, MAX_POINTS as f64) as usize;
        Self {
            target: if clear { 0 } else { count },
            size: get(P::Size).max(0.0),
            size_spread: get(P::SizeSpread).max(0.0),
            expand_in: get(P::ExpandIn).max(0.0),
            shrink_out: get(P::ShrinkOut).max(0.0),
            motion: Motion {
                mode: ParticleMotion::from_value(get(P::Motion)),
                edges: ParticleEdges::from_value(get(P::Edges)),
                centre_x: space.x_normal(get(P::CentreX)),
                centre_y: space.y_normal(get(P::CentreY)),
                spread: length(P::Spread),
                drift_speed: length(P::DriftSpeed),
                drift_wander: get(P::DriftWander).clamp(0.0, 1.0),
                bounce_speed: length(P::BounceSpeed),
                bounce_heading_spread: get(P::BounceHeadingSpread).clamp(0.0, 1.0),
                orbit_centre_x: space.x_normal(get(P::OrbitCentreX)),
                orbit_centre_y: space.y_normal(get(P::OrbitCentreY)),
                orbit_radius: length(P::OrbitRadius),
                orbit_period: get(P::OrbitPeriod).max(0.1),
                orbit_phase_spread: get(P::OrbitPhaseSpread).clamp(0.0, 1.0),
                flock_speed_limit: length(P::FlockSpeedLimit),
                flock_separation: length(P::FlockSeparation),
                flock_alignment: get(P::FlockAlignment).clamp(0.0, 1.0),
                flock_cohesion: get(P::FlockCohesion).clamp(0.0, 1.0),
                flock_heading: get(P::FlockHeading),
            },
            rate: get(P::Rate).clamp(1.0, 60.0),
            keep_alive: get(P::KeepAlive).max(0.0),
        }
    }

    /// A point's size now, in the device's units: Size and its share of the spread, shrunk or
    /// grown by how much of it shows. Never negative.
    pub fn size_of(&self, point: &Point) -> f64 {
        ((self.size + self.size_spread * point.size_draw).max(0.0)) * point.factor
    }
}

/// The points and the clocks that move them.
#[derive(Clone, Debug)]
pub struct Sim {
    pub space: Space,
    pub points: [Point; MAX_POINTS],
    pub life: [Life; MAX_POINTS],
    /// The last fixed step run, counted from run time zero.
    stepped: u64,
    /// How far round the orbit the shared phase has come, in turns.
    pub orbit_phase: f64,
    /// When the last Update went out; None before the first.
    pub last_update: Option<RunTime>,
}

impl Sim {
    pub fn new(space: Space) -> Self {
        Self {
            space,
            points: [Point::NONE; MAX_POINTS],
            life: [Life::Absent; MAX_POINTS],
            stepped: 0,
            orbit_phase: 0.0,
            last_update: None,
        }
    }

    /// This simulation in a new space (a settings edit moved the bounds): each point keeps its
    /// place in the device's units, pulled inside the new room, and every one counts as unsent so
    /// the next Update tells the receiver where it stands.
    pub fn rebased(mut self, space: Space) -> Self {
        let old = self.space;
        for (point, life) in self.points.iter_mut().zip(self.life) {
            if life == Life::Absent {
                continue;
            }
            let ratio = old.scale / space.scale;
            point.x = space.x_normal(old.x_units(point.x)).clamp(0.0, space.width);
            point.y = space
                .y_normal(old.y_units(point.y))
                .clamp(0.0, space.height);
            point.vx *= ratio;
            point.vy *= ratio;
            point.sent_x = f64::NAN;
            point.sent_y = f64::NAN;
            point.sent_size = f64::NAN;
        }
        self.space = space;
        self
    }

    /// The slots holding a point that moves and shows: Live or Leaving.
    pub fn active(&self, out: &mut [usize; MAX_POINTS]) -> usize {
        let mut count = 0;
        for (slot, life) in self.life.iter().enumerate() {
            if matches!(life, Life::Live | Life::Leaving) {
                out[count] = slot;
                count += 1;
            }
        }
        count
    }

    /// Decide who stays and who goes for the target count: the highest slots leave first, one
    /// that has begun to leave and is wanted again turns back. A leaver with no Shrink out ends
    /// at once.
    pub fn retarget(&mut self, params: &Params) {
        for (slot, life) in self.life.iter_mut().enumerate() {
            let wanted = slot < params.target;
            match (*life, wanted) {
                (Life::Live, false) => {
                    *life = if params.shrink_out > 0.0 {
                        Life::Leaving
                    } else {
                        Life::Ended
                    }
                }
                (Life::Leaving, true) => *life = Life::Live,
                _ => {}
            }
        }
    }

    /// Run the fixed steps from the last one up to the one `to` reaches. `draw` gives the next
    /// number in `[0, 1)` from the stream, in an order that depends only on the steps.
    pub fn advance(&mut self, to: RunTime, params: &Params, draw: &mut impl FnMut() -> f64) {
        let due = to.0 / STEP_NANOS;
        if due <= self.stepped {
            return;
        }
        let mut active = [0usize; MAX_POINTS];
        if self.active(&mut active) == 0 {
            // Nothing to move: only the clock catches up.
            self.stepped = due;
            return;
        }
        let first = self.stepped.max(due.saturating_sub(MAX_STEPS)) + 1;
        self.stepped = due;
        for _ in first..=due {
            self.step(params, &mut active, draw);
        }
    }

    fn step(
        &mut self,
        params: &Params,
        active: &mut [usize; MAX_POINTS],
        draw: &mut impl FnMut() -> f64,
    ) {
        let count = self.active(active);
        if count == 0 {
            // Nothing is moving, as in the steps `advance` skips: the orbit stands still too, so
            // the phase never depends on whether a window ran such a step or skipped it.
            return;
        }
        // Where the orbit has got to, shared by every point.
        self.orbit_phase = (self.orbit_phase + STEP / params.motion.orbit_period).rem_euclid(1.0);
        let space = self.space;
        for &slot in &active[..count] {
            let point = &mut self.points[slot];
            if self.life[slot] == Life::Leaving {
                point.factor -= STEP / params.shrink_out.max(STEP);
                if point.factor <= 0.0 {
                    point.factor = 0.0;
                    self.life[slot] = Life::Ended;
                }
            } else if point.factor < 1.0 {
                point.factor = if params.expand_in > 0.0 {
                    (point.factor + STEP / params.expand_in).min(1.0)
                } else {
                    1.0
                };
            }
        }
        // A point that ended this step does not move on it.
        let count = self.active(active);
        match params.motion.mode {
            ParticleMotion::Flock => {
                motion::step_flock(&mut self.points, &active[..count], &params.motion, &space)
            }
            _ => {
                for &slot in &active[..count] {
                    motion::step_point(
                        &mut self.points[slot],
                        slot,
                        self.orbit_phase,
                        &params.motion,
                        &space,
                        draw,
                    );
                }
            }
        }
    }
}

impl Sim {
    /// Start a point in `slot`: somewhere within Spread of the centre, facing a way the mode
    /// picks, showing nothing yet if it expands in. Five draws, whatever the mode, so the stream
    /// a spawn takes never depends on it.
    pub fn spawn(&mut self, slot: usize, params: &Params, draw: &mut impl FnMut() -> f64) {
        let motion = &params.motion;
        let (near, around) = (draw(), draw());
        let (face, size, speed) = (draw(), draw(), draw());
        let radius = near.sqrt() * motion.spread;
        let (sin, cos) = motion::sin_cos(around * std::f64::consts::TAU);
        let mut point = Point {
            x: (motion.centre_x + radius * cos).clamp(0.0, self.space.width),
            y: (motion.centre_y + radius * sin).clamp(0.0, self.space.height),
            heading: match motion.mode {
                // Straight lines start in one direction, 45 degrees down and right, scattered
                // by the Heading Spread (all the way round at 1).
                ParticleMotion::Bounce => {
                    std::f64::consts::TAU * (0.125 + (face - 0.5) * motion.bounce_heading_spread)
                }
                _ => std::f64::consts::TAU * face,
            },
            size_draw: 2.0 * size - 1.0,
            factor: if params.expand_in > 0.0 { 0.0 } else { 1.0 },
            ..Point::NONE
        };
        let (sin, cos) = motion::sin_cos(point.heading);
        let speed = motion::spawn_speed(motion, speed);
        point.vx = speed * cos;
        point.vy = speed * sin;
        if motion.mode == ParticleMotion::Orbit {
            motion::place_on_orbit(&mut point, slot, self.orbit_phase, motion, &self.space);
        }
        self.points[slot] = point;
        self.life[slot] = Life::Live;
    }
}
