//! The two Particles example sets, played by the engine to a loopback receiver: each leg of each
//! walk (a start clip, a mode clip, a stop clip, chained by follow actions) is launched at its start
//! row and the stream is read back as the receiver gets it. The walk must stay graceful:
//!
//! - **Nothing at rest.** Nothing arrives before the start clip plays, and nothing between the last
//!   End and the next leg.
//! - **No pop.** Each point's first Update has size 0, and its size moves by at most what Expand In
//!   and Shrink Out allow a tick, up to the leg's Size and back down.
//! - **No jump.** A point moves by at most what its mode's speed allows between two Updates.
//! - **Motion as the clip says.** Drift and Bounce at their speeds (Bounce in straight lines that
//!   turn only at a wall), Orbit round its centre at the radius its envelope gives, Flock within its
//!   speed limit and floor.
//! - **Nothing left behind.** Every point of the leg ends once, after shrinking to (nearly) nothing,
//!   while the stop clip plays, and no Update for it follows its End.
//!
//! The legs run in real time (12 to 20 seconds each), so each is its own test and they run side by
//! side. The checks judge the stream's values, not its timing: a gap between two Updates is
//! counted in ticks, so a late or lost tick widens what a step may cover rather than failing it.
//!
//! Set `QTABLE_PARTICLES_RECORD` to a directory to write each leg's stream there as text.
use qtable_engine::{
    engine::{Command, Engine},
    file,
    model::*,
};
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Seconds a bar takes at the sets' 120 BPM.
const BAR: f64 = 2.0;
/// The sets' room (the bopOS defaults): x 0 to 10, y 0 to 8.
const ROOM: (f32, f32) = (10.0, 8.0);

fn example(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../examples/{name}.qtable"))
}

/// One leg of a walk as the set lays it out: its start row, the bars of its three clips, the points
/// it shows, and what its mode should look like.
#[derive(Clone, Copy, Debug)]
struct Leg {
    set: &'static str,
    /// The scene of its start clip, counted from 1.
    scene: u64,
    motion: ParticleMotion,
    /// The most points it shows.
    points: i32,
    /// Bars of its mode clip (its start and stop clips are one bar each).
    mode_bars: f64,
    size: f32,
}

impl Leg {
    fn name(&self) -> String {
        format!("{}-{:02}", self.set, self.scene)
    }
    /// When the stop clip begins, after the launch.
    fn stop_at(&self) -> f64 {
        (1.0 + self.mode_bars) * BAR
    }
    /// When the next leg begins.
    fn end_at(&self) -> f64 {
        self.stop_at() + BAR
    }
}

/// The device as the set stores it, and the values its clips hold for `leg`'s mode.
struct Device {
    values: ParticleValues,
}

impl Device {
    fn of(project: &Project) -> Self {
        let DeviceKind::Particles(particles) = &project.tracks[0].devices[0].kind else {
            panic!("the set's first device is its Particles");
        };
        Self {
            values: particles.values.clone(),
        }
    }
    fn rate(&self) -> f64 {
        self.values.rate
    }
    /// The fastest a point of `leg` may move, in units a second: its mode's speed (Orbit's at the
    /// largest radius its envelope reaches, plus how fast the radius changes).
    fn top_speed(&self, leg: &Leg) -> f64 {
        let v = &self.values;
        match leg.motion {
            ParticleMotion::Drift => v.drift_speed,
            ParticleMotion::Bounce => v.bounce_speed,
            ParticleMotion::Orbit => {
                std::f64::consts::TAU * 3.0 / v.orbit_period + 1.5 / (leg.mode_bars * BAR / 2.0)
            }
            ParticleMotion::Flock => v.flock_speed_limit,
        }
    }
}

/// One message as the receiver got it, at seconds after the launch.
#[derive(Clone, Copy, Debug)]
enum Got {
    Update {
        at: f64,
        id: i32,
        x: f32,
        y: f32,
        size: f32,
    },
    End {
        at: f64,
        id: i32,
    },
}

impl Got {
    fn at(&self) -> f64 {
        match self {
            Got::Update { at, .. } | Got::End { at, .. } => *at,
        }
    }
    fn read(launched: Instant, (arrived, message): &(Instant, OscMessage)) -> Self {
        let at = arrived.saturating_duration_since(launched).as_secs_f64();
        match (message.addr.as_str(), message.args.as_slice()) {
            (
                "/pt",
                [
                    OscType::Int(id),
                    OscType::Float(x),
                    OscType::Float(y),
                    OscType::Float(size),
                    OscType::Int(1),
                ],
            ) => Got::Update {
                at,
                id: *id,
                x: *x,
                y: *y,
                size: *size,
            },
            ("/pt/clear", [OscType::Int(id)]) => Got::End { at, id: *id },
            _ => panic!("a message the bopOS form doesn't send: {message:?}"),
        }
    }
}

/// Play `leg` from its start row until `until` seconds after the launch, and return what arrived.
fn play(leg: &Leg, until: f64) -> (Device, Vec<Got>) {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = file::load(example(leg.set)).unwrap();
    let device = Device::of(&project);
    let output = project.outputs[0].output.as_mut().unwrap();
    output.destination.port = receiver.addr().port();
    let mut engine = Engine::new(project).unwrap();
    // Nothing plays: nothing is sent.
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(300))
            .is_err(),
        "{}: a message with nothing playing",
        leg.name()
    );
    let launched = Instant::now();
    engine
        .execute(Command::LaunchScene {
            scene: SceneId(leg.scene),
        })
        .unwrap();
    let deadline = launched + Duration::from_secs_f64(until);
    let mut got = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if let Ok(messages) = receiver.wait_for_messages(1, left) {
            got.extend(messages.iter().map(|m| Got::read(launched, m)));
        }
    }
    // Leave before the engine's farewell (the next leg's Ends) can arrive.
    drop(receiver);
    drop(engine);
    record(leg, &got);
    (device, got)
}

fn record(leg: &Leg, got: &[Got]) {
    let Some(dir) = std::env::var_os("QTABLE_PARTICLES_RECORD") else {
        return;
    };
    let mut text = String::from("# seconds after launch, message\n");
    for message in got {
        match message {
            Got::Update { at, id, x, y, size } => {
                writeln!(text, "{at:.3} /pt {id} {x:.3} {y:.3} {size:.3} 1")
            }
            Got::End { at, id } => writeln!(text, "{at:.3} /pt/clear {id}"),
        }
        .unwrap();
    }
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.txt", leg.name())), text).unwrap();
}

/// One point's life: its Updates, and the End that closed it (None if the capture closed first).
#[derive(Debug, Default)]
struct Life {
    updates: Vec<(f64, f32, f32, f32)>,
    end: Option<f64>,
}

/// Each id's lives, in order: a life closes at its End, and an Update after that opens a new one.
fn lives(got: &[Got]) -> BTreeMap<i32, Vec<Life>> {
    let mut lives: BTreeMap<i32, Vec<Life>> = BTreeMap::new();
    for message in got {
        match *message {
            Got::Update { at, id, x, y, size } => {
                let of = lives.entry(id).or_default();
                if of.last().is_none_or(|life| life.end.is_some()) {
                    of.push(Life::default());
                }
                of.last_mut().unwrap().updates.push((at, x, y, size));
            }
            Got::End { at, id } => {
                let life = lives
                    .get_mut(&id)
                    .and_then(|of| of.last_mut())
                    .filter(|life| life.end.is_none());
                let life = life.unwrap_or_else(|| panic!("End {id} at {at:.3} with no point live"));
                life.end = Some(at);
            }
        }
    }
    lives
}

fn median(mut values: Vec<f64>) -> f64 {
    assert!(!values.is_empty(), "no samples");
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Ticks between two messages received at `t0` and `t1` seconds after the launch (at least one).
/// Each is counted as the tick nearest its arrival, from the first message's (the launch's tick),
/// so a message that arrives late (or the newer tick sent in place of a stale one) only widens the
/// count of the pair before it, never narrows it below what the stream meant.
fn ticks(t0: f64, t1: f64, origin: f64, rate: f64) -> f64 {
    let tick = |at: f64| ((at - origin) * rate).round();
    (tick(t1) - tick(t0)).max(1.0)
}

/// Play `leg` and check it stays graceful from its launch to the next leg.
fn walk(leg: Leg) {
    let name = leg.name();
    // Into the next leg by a second, to see what follows the last End.
    let (device, got) = play(&leg, leg.end_at() + 1.0);
    let rate = device.rate();
    let (expand, shrink) = (device.values.expand_in, device.values.shrink_out);
    let top = device.top_speed(&leg);
    // A margin for when a message is received against when the scheduler meant it.
    const SLACK: f64 = 0.25;
    // How far ahead of the next leg's start its first Update may arrive (it comes a tick after):
    // anything earlier belongs to this leg.
    const EDGE: f64 = 0.05;

    assert!(!got.is_empty(), "{name}: nothing arrived");
    let first = got[0].at();
    assert!(first < SLACK, "{name}: the first message at {first:.3} s");

    let lives = lives(&got);
    let mut ends = 0;
    let mut ids = Vec::new();
    for (&id, of) in &lives {
        for (index, life) in of.iter().enumerate() {
            let (born, ..) = life.updates[0];
            // A life the next leg begins: only its first Update is ours to judge.
            let next_leg = born >= leg.end_at() - EDGE;
            if !next_leg {
                ids.push(id);
            }
            assert!(
                next_leg || index == 0,
                "{name}: id {id} lives twice in the leg ({born:.3} s)"
            );
            // No pop in: the first Update is size 0.
            let (_, _, _, size) = life.updates[0];
            assert_eq!(size, 0.0, "{name}: id {id} first Update at {born:.3} s");
            if next_leg {
                assert!(life.end.is_none(), "{name}: the next leg's id {id} ended");
                continue;
            }
            // Nothing left behind: it ends, once, within the leg.
            let end = life
                .end
                .unwrap_or_else(|| panic!("{name}: id {id} never ended"));
            // No pop on the way: a tick moves the size by at most what Expand In and Shrink Out allow.
            let full = f64::from(leg.size);
            let step = full / (rate * expand.min(shrink));
            for pair in life.updates.windows(2) {
                let ((t0, x0, y0, s0), (t1, x1, y1, s1)) = (pair[0], pair[1]);
                let n = ticks(t0, t1, first, rate);
                let grew = f64::from(s1 - s0).abs();
                assert!(
                    grew <= n * step * 1.02 + 1e-4,
                    "{name}: id {id} size {s0} to {s1} at {t1:.3} s ({n} ticks)"
                );
                assert!(
                    s1 <= leg.size * 1.0001,
                    "{name}: id {id} size {s1} past {}",
                    leg.size
                );
                // No jump.
                let moved = f64::from((x1 - x0).hypot(y1 - y0));
                assert!(
                    moved <= n / rate * top * 1.05 + 1e-3,
                    "{name}: id {id} jumped {moved:.3} from ({x0}, {y0}) to ({x1}, {y1}) at \
                     {t1:.3} s ({n} ticks, at most {top:.3} a second)"
                );
            }
            // It shrank to (nearly) nothing before its End.
            let (last, .., size) = *life.updates.last().unwrap();
            assert!(
                f64::from(size)
                    <= ticks(last, end, first, rate) * full / (rate * shrink) * 1.02 + 1e-4,
                "{name}: id {id} ended at {end:.3} s from size {size}"
            );
            assert!(
                end <= leg.end_at() + EDGE,
                "{name}: id {id} ended at {end:.3} s, after the leg"
            );
            ends += 1;
        }
    }
    assert_eq!(
        ids,
        (0..leg.points).collect::<Vec<_>>(),
        "{name}: the ids shown"
    );
    assert_eq!(ends, leg.points, "{name}: one End a point");

    // Every point full size at the end of the start clip, and gone by the stop clip's end: nothing
    // between the last End and the next leg.
    for (&id, of) in lives.iter().filter(|(id, _)| **id < leg.points) {
        let life = &of[0];
        let full_by = life
            .updates
            .iter()
            .find(|(.., size)| *size == leg.size)
            .map(|(at, ..)| *at);
        if leg.mode_bars <= 4.0 {
            let full_by = full_by.unwrap_or_else(|| panic!("{name}: id {id} never full size"));
            assert!(
                full_by <= expand + SLACK,
                "{name}: id {id} full size only at {full_by:.3} s"
            );
        }
        let end = life.end.unwrap();
        assert!(
            end >= leg.stop_at() + shrink - SLACK || leg.mode_bars > 4.0,
            "{name}: id {id} ended at {end:.3} s, before shrinking out"
        );
    }
    let last_end = got
        .iter()
        .filter(|m| matches!(m, Got::End { .. }))
        .map(Got::at)
        .fold(0.0, f64::max);
    let stray: Vec<_> = got
        .iter()
        .filter(|m| m.at() > last_end && m.at() < leg.end_at() - EDGE)
        .collect();
    assert!(
        stray.is_empty(),
        "{name}: sent after the last End: {stray:?}"
    );

    // The motion, while the mode clip plays and every point is full size.
    let window = (BAR + 0.5, leg.stop_at() - 0.5);
    motion(&name, &leg, &device, &lives, window, first);
}

/// Check the mode clip's motion between `window`'s seconds.
fn motion(
    name: &str,
    leg: &Leg,
    device: &Device,
    lives: &BTreeMap<i32, Vec<Life>>,
    window: (f64, f64),
    origin: f64,
) {
    let rate = device.rate();
    let v = &device.values;
    let mut speeds = Vec::new();
    let mut turns = Vec::new();
    let mut radii = Vec::new();
    for (_, of) in lives.iter().filter(|(id, _)| **id < leg.points) {
        let updates: Vec<_> = of[0]
            .updates
            .iter()
            .filter(|(at, ..)| (window.0..window.1).contains(at))
            .copied()
            .collect();
        for pair in updates.windows(2) {
            let ((t0, x0, y0, _), (t1, x1, y1, _)) = (pair[0], pair[1]);
            let n = ticks(t0, t1, origin, rate);
            if n == 1.0 {
                speeds.push(f64::from((x1 - x0).hypot(y1 - y0)) * rate);
            }
        }
        for triple in updates.windows(3) {
            let [(_, x0, y0, _), (_, x1, y1, _), (_, x2, y2, _)] = triple else {
                unreachable!()
            };
            let (a, b) = ((x1 - x0, y1 - y0), (x2 - x1, y2 - y1));
            let turn = f64::from((a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1)).abs();
            let near_wall = [*x1, ROOM.0 - x1, *y1, ROOM.1 - y1]
                .into_iter()
                .any(|d| d < 0.1);
            turns.push((turn, near_wall));
        }
        radii.extend(updates.iter().map(|(at, x, y, _)| {
            let r = f64::from((x - 5.0).hypot(y - 4.0));
            (*at, r)
        }));
    }
    assert!(!speeds.is_empty(), "{name}: no motion in the mode clip");
    let speed = median(speeds.clone());
    let close = |want: f64| (speed - want).abs() <= want * 0.05;
    match leg.motion {
        ParticleMotion::Drift => {
            assert!(
                close(v.drift_speed),
                "{name}: Drift at {speed:.3}, not {}",
                v.drift_speed
            );
            // A drift wanders: its heading turns away from any wall.
            assert!(
                turns.iter().any(|(turn, wall)| !wall && *turn > 0.01),
                "{name}: Drift never turned"
            );
        }
        ParticleMotion::Bounce => {
            assert!(
                close(v.bounce_speed),
                "{name}: Bounce at {speed:.3}, not {}",
                v.bounce_speed
            );
            // Straight lines: a turn only at a wall.
            let bent: Vec<_> = turns
                .iter()
                .filter(|(t, wall)| !wall && *t > 1e-3)
                .collect();
            assert!(
                bent.is_empty(),
                "{name}: Bounce turned away from a wall: {bent:?}"
            );
        }
        ParticleMotion::Orbit => {
            // Round (5, 4), at the radius the envelope gives: 3 at the clip's start, 1.5 halfway,
            // 3 again at its end, never outside that.
            let radius_at = |at: f64| {
                let half = leg.mode_bars * BAR / 2.0;
                let into = (at - BAR) / half;
                if into <= 1.0 {
                    3.0 - 1.5 * into
                } else {
                    1.5 + 1.5 * (into - 1.0)
                }
            };
            for (at, r) in &radii {
                // The radius moves 0.375 a second: a quarter second either way.
                assert!(
                    (r - radius_at(*at)).abs() <= 0.1,
                    "{name}: radius {r:.3} at {at:.3} s, not {:.3}",
                    radius_at(*at)
                );
            }
            let tangential = std::f64::consts::TAU * 1.5 / v.orbit_period;
            assert!(speed >= tangential * 0.9, "{name}: Orbit at {speed:.3}");
        }
        ParticleMotion::Flock => {
            let (floor, limit) = (0.3 * v.flock_speed_limit, v.flock_speed_limit);
            let outside: Vec<_> = speeds
                .iter()
                .filter(|s| **s < floor * 0.95 || **s > limit * 1.05)
                .collect();
            // A wall stops part of a step: a few slower ticks there.
            assert!(
                outside.len() * 20 <= speeds.len(),
                "{name}: Flock speeds outside {floor}..{limit}: {} of {}",
                outside.len(),
                speeds.len()
            );
        }
    }
}

// ---- The small groups: bopOS defaults, at most four points. ----

fn small(scene: u64, motion: ParticleMotion, points: i32, mode_bars: f64) -> Leg {
    Leg {
        set: "particles-small-groups",
        scene,
        motion,
        points,
        mode_bars,
        size: 1.0,
    }
}

#[test]
fn small_groups_drift_one_point() {
    walk(small(1, ParticleMotion::Drift, 1, 4.0));
}

#[test]
fn small_groups_bounce_two_points() {
    walk(small(4, ParticleMotion::Bounce, 2, 4.0));
}

#[test]
fn small_groups_orbit_three_points() {
    walk(small(7, ParticleMotion::Orbit, 3, 4.0));
}

#[test]
fn small_groups_flock_four_points() {
    walk(small(10, ParticleMotion::Flock, 4, 4.0));
}

#[test]
fn small_groups_drift_one_to_four_and_back() {
    walk(small(13, ParticleMotion::Drift, 4, 8.0));
}

// ---- The larger groups: 16 points, then 64. ----

fn large(scene: u64, motion: ParticleMotion, points: i32) -> Leg {
    Leg {
        set: "particles-large-groups",
        scene,
        motion,
        points,
        mode_bars: 4.0,
        size: if points == 16 { 0.6 } else { 0.35 },
    }
}

#[test]
fn large_groups_drift_16() {
    walk(large(1, ParticleMotion::Drift, 16));
}

#[test]
fn large_groups_bounce_16() {
    walk(large(4, ParticleMotion::Bounce, 16));
}

#[test]
fn large_groups_orbit_16() {
    walk(large(7, ParticleMotion::Orbit, 16));
}

#[test]
fn large_groups_flock_16() {
    walk(large(10, ParticleMotion::Flock, 16));
}

#[test]
fn large_groups_drift_64() {
    walk(large(13, ParticleMotion::Drift, 64));
}

#[test]
fn large_groups_bounce_64() {
    walk(large(16, ParticleMotion::Bounce, 64));
}

#[test]
fn large_groups_orbit_64() {
    walk(large(19, ParticleMotion::Orbit, 64));
}

#[test]
fn large_groups_flock_64() {
    walk(large(22, ParticleMotion::Flock, 64));
}

// ---- The capture clip: each set ends with a scene holding a Capture to Clip of the device. ----

/// The set's last scene, which holds the capture clip, and the clip.
fn capture_of(set: &str) -> (Project, SceneId, Clip) {
    let project = file::load(example(set)).unwrap();
    let scene = project.scenes.last().unwrap().id;
    let clip = project.tracks[0]
        .slots
        .last()
        .unwrap()
        .clip
        .clone()
        .unwrap();
    (project, scene, clip)
}

/// What the capture clip holds is what Capture to New Clip writes: one flat envelope for every
/// argument of the device, Loop off, one bar, the device's name or a rename of it. It sets Clear
/// off and Orbit with the group's count, and it follows nothing, so it plays once and its
/// points stay until a stop clip or Clear ends them.
fn the_capture_clip_holds_the_device_as_a_flat_envelope_per_argument(
    set: &str,
    count: f64,
    size: f64,
) {
    let (project, scene, clip) = capture_of(set);
    project.validate().unwrap();
    let track = &project.tracks[0];
    assert_eq!(
        project.scenes.last().unwrap().name,
        clip.name,
        "{set}: the scene is named for its clip"
    );
    assert!(
        !clip.looping
            && clip.end == BeatTime(4 * TICKS_PER_BEAT)
            && !clip.follow_actions.actions.enabled
    );
    let device = track.devices[0].id;
    let arguments = qtable_engine::edit::device_arguments(&project, track.id, device);
    assert_eq!(
        clip.lanes.len(),
        arguments.len(),
        "{set}: a lane per argument"
    );
    let value_of = |parameter: &str| {
        let lane = clip
            .lanes
            .iter()
            .filter_map(Lane::envelope)
            .find(|lane| lane.target.parameter.0 == parameter)
            .unwrap_or_else(|| panic!("{set}: no envelope for {parameter}"));
        assert_eq!(lane.points.len(), 1, "{set}: {parameter} is flat");
        lane.points[0].value
    };
    assert_eq!(value_of("device_on"), 1.0);
    assert_eq!(value_of("count"), count);
    assert_eq!(value_of("size"), size);
    assert_eq!(value_of("motion"), 2.0, "Orbit");
    assert_eq!(value_of("clear"), 0.0, "points expand in and stay");
    // The set's other scenes are untouched: the capture's scene is the one after the walk.
    assert_eq!(scene, project.scenes.last().unwrap().id);
    assert!(
        project.tracks[0].slots[..project.scenes.len() - 1]
            .iter()
            .all(|slot| slot.clip.as_ref().is_some_and(|c| c.name != clip.name))
    );
}

/// Launching the capture scene brings the group in: `points` ids arrive, expanding to `size`,
/// and nothing ends while it plays.
fn the_capture_clip_brings_the_group_in(set: &'static str, points: i32, size: f32) {
    let (project, scene, _) = capture_of(set);
    let leg = Leg {
        set,
        scene: scene.0,
        motion: ParticleMotion::Orbit,
        points,
        mode_bars: 1.0,
        size,
    };
    drop(project);
    let (_, got) = play(&leg, 4.0);
    let ids: std::collections::BTreeSet<i32> = got
        .iter()
        .filter_map(|m| match m {
            Got::Update { id, .. } => Some(*id),
            Got::End { .. } => None,
        })
        .collect();
    assert_eq!(
        ids.len() as i32,
        points,
        "{set}: the points the capture brings in"
    );
    assert!(
        got.iter().all(|m| matches!(m, Got::Update { .. })),
        "{set}: nothing ends while the capture clip plays"
    );
    let biggest = got
        .iter()
        .filter_map(|m| match m {
            Got::Update { size, .. } => Some(*size),
            Got::End { .. } => None,
        })
        .fold(0.0_f32, f32::max);
    assert!(
        (biggest - size).abs() < 0.01,
        "{set}: the points expand to the captured size, not {biggest}"
    );
}

#[test]
fn small_groups_capture_clip_holds_the_device() {
    the_capture_clip_holds_the_device_as_a_flat_envelope_per_argument(
        "particles-small-groups",
        3.0,
        1.0,
    );
}

#[test]
fn large_groups_capture_clip_holds_the_device() {
    the_capture_clip_holds_the_device_as_a_flat_envelope_per_argument(
        "particles-large-groups",
        16.0,
        0.6,
    );
}

#[test]
fn small_groups_capture_clip_brings_the_group_in() {
    the_capture_clip_brings_the_group_in("particles-small-groups", 3, 1.0);
}

#[test]
fn large_groups_capture_clip_brings_the_group_in() {
    the_capture_clip_brings_the_group_in("particles-large-groups", 16, 0.6);
}
