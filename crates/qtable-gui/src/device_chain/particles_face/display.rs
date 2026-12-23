//! The picture: the room the points move in, with the cross and ring that a hand can
//! move, and on it the state word that names why they aren't moving.
//!
//! The display is a fixed box, so nothing beside it moves; the control layer draws it
//! (`control::points_display`) from the scene `points` builds. The state word comes from the
//! engine's one valve rule (`Project::stream_valve_on`), with Device On as the switch shows it
//! (as playback has it), so the face and the scheduler agree on what Off and Muted mean, an
//! envelope's off included.
use super::{Action, msg, readout};
use crate::app::App;
use crate::control::points_display::{self, Handles};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::{Element, Size};
use qtable_engine::model::{
    Device, ParticleMotion, ParticleParameter, ParticlesDevice, TrackId, Valve,
};

/// Why the points aren't moving: the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// The generator failed; its last points stay.
    Faulted,
    /// The device's Activator is off.
    Off,
    /// The track doesn't send: its Activator is off, or another track is soloed.
    Muted,
    /// The transport is stopped (also before the first Play of a set).
    Held,
    /// Clear is on: the points shrink out, then none.
    Cleared,
}

impl Standing {
    /// What the plate on the display says.
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Faulted => "Faulted",
            Self::Off => "Off",
            Self::Muted => "Muted",
            Self::Held => "Held",
            Self::Cleared => "Cleared",
        }
    }
}

/// Whether the points are moving as far as the display is concerned, so it draws them in the
/// active ink: while the stream runs, and while Clear shrinks them out.
pub(super) fn moving(standing: Option<Standing>) -> bool {
    matches!(standing, None | Some(Standing::Cleared))
}

/// The device's standing as the app shows it now: none while the stream runs.
pub(super) fn standing(
    app: &App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
) -> Option<Standing> {
    let faulted = readout::counts(app, device.id).is_some_and(|counts| counts.faulted);
    standing_of(
        faulted,
        app.project().stream_valve_on(track, device.id, |device| {
            super::super::shown_on(app, device)
        }),
        app.snapshot.playing,
        // Clear as the face shows it, so an envelope that turns it on reads Cleared too.
        super::shown(app, track, device.id, particles, ParticleParameter::Clear) != 0.0,
    )
}

/// The rule behind `standing`, from the four facts it reads: a failed generator first, then the
/// valve (the device's own switch before its track), then the transport, then Clear.
pub(super) fn standing_of(
    faulted: bool,
    valve: Valve,
    playing: bool,
    cleared: bool,
) -> Option<Standing> {
    if faulted {
        Some(Standing::Faulted)
    } else if valve == Valve::DeviceOff {
        Some(Standing::Off)
    } else if valve == Valve::TrackSilent {
        Some(Standing::Muted)
    } else if !playing {
        Some(Standing::Held)
    } else if cleared {
        Some(Standing::Cleared)
    } else {
        None
    }
}

/// The state word, empty while the points move.
pub(super) fn state_word(standing: Option<Standing>) -> &'static str {
    standing.map_or("", Standing::word)
}

/// The display's size: fixed, so the face never changes shape.
pub(super) fn display_size() -> Size {
    Size::new(
        detail::PARTICLES_DISPLAY_WIDTH,
        detail::PARTICLES_DISPLAY_HEIGHT,
    )
}

/// The display, whose cross and ring a hand can move.
pub(super) fn body<'a>(
    app: &'a App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
    motion: ParticleMotion,
    standing: Option<Standing>,
) -> Element<'a, Message> {
    let id = device.id;
    let mut scene = super::points::scene(app, device, particles, track, motion, moving(standing));
    scene.word = state_word(standing);
    let word = points_display::plate(scene.word, display_size());
    let handles = Handles {
        live: !app.map_mode.on,
        points: !crate::gesture_steps::pointer_down(app),
        about: usize::from(motion == ParticleMotion::Orbit),
        on_drag: Box::new(move |drag| msg(Action::Handle(id, drag))),
        on_point: Box::new(move |point| msg(Action::Point(id, point))),
    };
    crate::info::region_about(
        points_display::view(&app.theme, scene, display_size(), Some(handles)),
        move |at, _| {
            let on_word = word.is_some_and(|word| word.contains(at));
            Some(if on_word {
                (Id::ParticlesState, None)
            } else {
                (Id::ParticlesDisplay, None)
            })
        },
        Message::Info,
    )
}
