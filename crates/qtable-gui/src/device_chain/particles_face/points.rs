//! The points the View cell draws: where they come from, and the scene the display is given.
//!
//! The engine keeps each Particles stream's newest view of its points in a slot, written by the
//! generator thread only while something watches (`Engine::watch_points`). The GUI holds one
//! watch for as long as the set has any Particles device, not only while a face is on screen:
//! the generator thread sleeps while the transport is stopped or the track muted, so a watch
//! begun then would show an empty room until it next woke. With the watch held, the slot always
//! carries the newest view, and a face opened on a stopped set shows its points held.
//!
//! On each tick the GUI reads the slot of every Particles device on the shown track, without
//! waiting (a read the generator thread was writing at that instant keeps the picture it had).
//! The last picture of each device stays while its face is off screen, so selecting another
//! track and back doesn't flash an empty room; the selection changing reads the streams at once
//! (`follow_selection`), so the picture kept is replaced before the face is drawn.
//!
//! The display redraws only when the picture differs. A new view whose points equal the shown
//! ones changes nothing, whatever its tick number: the number restarts after a load, or a delete
//! and Undo, so it says nothing about whether the points moved.
use crate::app::App;
use crate::control::points_display::{Dot, Guide, Line, Room, Scene};
use qtable_engine::generator::{PointsView, StreamId};
use qtable_engine::model::{
    Device, DeviceId, ParticleMotion, ParticleParameter as P, ParticlesDevice, ParticlesSettings,
    Project, TrackId,
};
use qtable_engine::points::{PointsWatch, ViewRead};
use std::collections::HashMap;
use std::sync::Arc;

/// The watch, and the last picture read of each device.
#[derive(Default)]
pub(crate) struct Feed {
    watch: Option<PointsWatch>,
    /// The track whose devices showed when the streams were last read.
    read_for: Option<TrackId>,
    shown: HashMap<DeviceId, Shown>,
    /// What a device with no picture draws.
    none: Arc<[Dot]>,
}

struct Shown {
    view: PointsView,
    dots: Arc<[Dot]>,
}

impl Feed {
    /// Whether the GUI holds a watch on the engine's points.
    pub(crate) fn watching(&self) -> bool {
        self.watch.is_some()
    }

    /// Forget every picture, keeping the watch: a new set has none of the old one's points.
    pub(crate) fn forget_pictures(&mut self) {
        self.shown.clear();
    }

    /// Take in one read of `device`'s stream. Answers whether the picture changed: `View` with
    /// the points already shown changes nothing, `Missed` keeps the picture, and `Empty` (the
    /// stream has rendered nothing in this watch) draws no points.
    pub(super) fn absorb(&mut self, device: DeviceId, read: ViewRead) -> bool {
        match read {
            ViewRead::Missed => false,
            ViewRead::Empty => self.shown.remove(&device).is_some(),
            ViewRead::View(view) => {
                let dots: Vec<Dot> = view
                    .points()
                    .iter()
                    .map(|point| Dot {
                        x: point.x,
                        y: point.y,
                        size: point.size,
                    })
                    .collect();
                match self.shown.get_mut(&device) {
                    Some(shown) if *shown.dots == *dots => {
                        // The same points: keep the Arc the display last compared against.
                        shown.view = view;
                        false
                    }
                    Some(shown) => {
                        *shown = Shown {
                            view,
                            dots: dots.into(),
                        };
                        true
                    }
                    None => {
                        self.shown.insert(
                            device,
                            Shown {
                                view,
                                dots: dots.into(),
                            },
                        );
                        true
                    }
                }
            }
        }
    }

    /// The points `device` shows now.
    pub(super) fn dots(&self, device: DeviceId) -> Arc<[Dot]> {
        self.shown
            .get(&device)
            .map_or_else(|| Arc::clone(&self.none), |shown| Arc::clone(&shown.dots))
    }
}

/// Whether any track, output or Main holds a Particles device: what the GUI's watch follows.
pub(super) fn set_has_particles(project: &Project) -> bool {
    project
        .tracks
        .iter()
        .chain(&project.outputs)
        .chain([&project.main])
        .any(|track| track.devices.iter().any(|d| d.particles().is_some()))
}

/// On the GUI's tick: hold the watch while the set has a Particles device (and let it go when
/// the last is deleted), forget the pictures of devices that are gone, and read the stream of
/// each Particles device on the shown track.
pub(crate) fn poll(app: &mut App) {
    app.points.read_for = crate::device_chain::shown_track(app);
    let wanted = set_has_particles(app.project());
    if wanted != app.points.watching() {
        let watch = wanted.then(|| app.engine.watch_points());
        app.points.watch = watch;
    }
    if !wanted {
        app.points.shown.clear();
        return;
    }
    let gone: Vec<DeviceId> = app
        .points
        .shown
        .keys()
        .filter(|device| app.project().device(**device).is_none())
        .copied()
        .collect();
    for device in gone {
        app.points.shown.remove(&device);
    }
    for stream in shown_streams(app) {
        let read = app.engine.points_view(stream);
        app.points.absorb(stream.device, read);
    }
}

/// After any message: when the track whose devices show has changed, read its streams now, so a
/// face that comes back on screen draws the points as they are, not the picture kept from when
/// it left (the next tick would correct it, a frame late).
pub(crate) fn follow_selection(app: &mut App) {
    if crate::device_chain::shown_track(app) != app.points.read_for {
        poll(app);
    }
}

/// The streams of the Particles devices on the track whose devices show.
fn shown_streams(app: &App) -> Vec<StreamId> {
    let Some(track) = crate::device_chain::shown_track(app).and_then(|id| app.project().track(id))
    else {
        return Vec::new();
    };
    track
        .devices
        .iter()
        .filter(|device| device.particles().is_some())
        .map(|device| StreamId {
            track: track.id,
            device: device.id,
        })
        .collect()
}

/// The pointer came onto the point in `slot` of `device`'s display, or left it. Nothing changes while a
/// button is down.
pub(super) fn point(app: &mut App, device: DeviceId, slot: Option<usize>) {
    if crate::gesture_steps::pointer_down(app) {
        return;
    }
    let pointed = &mut app.device_chain.particles.pointed;
    match slot {
        Some(slot) => *pointed = Some((device, slot)),
        None => {
            pointed.take_if(|(on, _)| *on == device);
        }
    }
}

/// The point of `device` under the pointer, by its slot, and where it is now. The engine's view lists
/// the points by slot from 0 with none left out (the highest slots leave first), so a point's place in
/// it is its slot.
pub(super) fn pointed(app: &App, device: DeviceId) -> Option<(usize, Dot)> {
    let pointed = app.device_chain.particles.pointed;
    let (_, slot) = pointed.filter(|(on, _)| *on == device)?;
    Some((slot, *app.points.dots(device).get(slot)?))
}

/// The id a point in `slot` is sent under.
pub(super) fn id(settings: &ParticlesSettings, slot: usize) -> i32 {
    settings.id_offset.saturating_add(slot as i32)
}

/// What the display draws for `device`: its room, its points, and the guide for the mode shown
/// (`motion`), from the values the face's controls show, so it moves as a slider is dragged.
/// `active` draws the points in the value ink.
pub(super) fn scene(
    app: &App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
    motion: ParticleMotion,
    active: bool,
) -> Scene {
    let bounds = &particles.settings.bounds;
    let units = particles.settings.units.trim();
    let value = |parameter: P| super::shown(app, track, device.id, particles, parameter);
    let mut last = format!("{}, {}", figure(bounds.x_max), figure(bounds.y_max));
    if !units.is_empty() {
        last = format!("{last} {units}");
    }
    let pointed = pointed(app, device.id);
    Scene {
        room: Room {
            x_min: bounds.x_min as f32,
            y_min: bounds.y_min as f32,
            x_max: bounds.x_max as f32,
            y_max: bounds.y_max as f32,
        },
        dots: app.points.dots(device.id),
        guide: Some(guide(motion, value)),
        active,
        figures: [
            format!("{}, {}", figure(bounds.x_min), figure(bounds.y_min)),
            last,
        ],
        word: "",
        pointed: pointed.map(|(slot, _)| (slot, id(&particles.settings, slot).to_string())),
    }
}

/// A bound as a corner of the room says it: plain, and from a million up as `1e6`.
fn figure(bound: f64) -> String {
    if bound.abs() >= 1.0e6 {
        format!("{bound:e}")
    } else {
        bound.to_string()
    }
}

/// The parameters the cross and the ring stand for: Centre and Spread, and in Orbit the orbit's own
/// centre and radius.
pub(super) fn guided(motion: ParticleMotion) -> [P; 3] {
    match motion {
        ParticleMotion::Orbit => [P::OrbitCentreX, P::OrbitCentreY, P::OrbitRadius],
        _ => [P::CentreX, P::CentreY, P::Spread],
    }
}

/// The cross and the ring, as the engine uses them: Drift turns its points back toward the ring and
/// Orbit puts them on it, but in Bounce and Flock they only say where a new point starts, so there the
/// ring is dashed.
pub(super) fn guide(motion: ParticleMotion, value: impl Fn(P) -> f64) -> Guide {
    let [x, y, radius] = guided(motion).map(value);
    let line = match motion {
        ParticleMotion::Drift | ParticleMotion::Orbit => Line::Solid,
        ParticleMotion::Bounce | ParticleMotion::Flock => Line::Dashed("start"),
    };
    Guide { x, y, radius, line }
}
