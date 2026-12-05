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
use crate::control::points_display::{Dot, Guide, Room, Scene};
use crate::parameter_gesture::shown_value;
use qtable_engine::generator::{PointsView, StreamId};
use qtable_engine::model::{
    Device, DeviceId, ParticleMotion, ParticleParameter as P, ParticlesDevice, Project, TrackId,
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

/// What the display draws for `device`: its room, its points, and the guides for the mode shown
/// (`motion`), from the values the face's controls show, so they move as a slider is dragged.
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
    let value = |parameter: P| {
        shown_value(app, &super::reference(track, device.id, parameter))
            .unwrap_or(particles.values.get(parameter)) as f32
    };
    Scene {
        room: Room {
            x_min: bounds.x_min as f32,
            y_min: bounds.y_min as f32,
            x_max: bounds.x_max as f32,
            y_max: bounds.y_max as f32,
        },
        dots: app.points.dots(device.id),
        guides: guides(motion, value),
        active,
    }
}

/// A cross at the centre and a ring at the spread; in Orbit, the orbit's own centre and radius.
pub(super) fn guides(motion: ParticleMotion, value: impl Fn(P) -> f32) -> Vec<Guide> {
    let (x, y, radius) = match motion {
        ParticleMotion::Orbit => (P::OrbitCentreX, P::OrbitCentreY, P::OrbitRadius),
        _ => (P::CentreX, P::CentreY, P::Spread),
    };
    let (x, y) = (value(x), value(y));
    vec![
        Guide::Cross { x, y },
        Guide::Ring {
            x,
            y,
            radius: value(radius),
        },
    ]
}
