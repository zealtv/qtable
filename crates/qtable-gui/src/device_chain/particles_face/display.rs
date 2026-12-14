//! The View cell: the display of the room the points move in, the state word that names why they
//! aren't moving, and the stream's health counts beneath.
//!
//! The display is a fixed box, so the cell never changes shape; the control layer draws it
//! (`control::points_display`) from the scene `points` builds. The state word comes from the
//! engine's one valve rule (`Project::stream_valve_on`), with Device On as the switch shows it
//! (as playback has it), so the face and the scheduler agree on what Off and Muted mean, an
//! envelope's off included.
use super::readout;
use crate::app::App;
use crate::control::rule::{Axis, Level, rule};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::column;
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
    /// What the strip says at the View cell's right end.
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
        crate::parameter_gesture::shown_value(
            app,
            &super::reference(track, device.id, ParticleParameter::Clear),
        )
        .unwrap_or(particles.values.clear)
            != 0.0,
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

/// The state word for the strip, empty while the points move.
pub(super) fn state_word(standing: Option<Standing>) -> &'static str {
    standing.map_or("", Standing::word)
}

/// The display's size: fixed, so the cell never changes shape.
pub(super) fn display_size() -> Size {
    Size::new(
        detail::PARTICLES_DISPLAY_WIDTH,
        detail::PARTICLES_DISPLAY_HEIGHT,
    )
}

/// The View cell's body: the display, a rule with 4 px on each side, and the health lines.
pub(super) fn body<'a>(
    app: &'a App,
    device: &Device,
    particles: &ParticlesDevice,
    track: TrackId,
    motion: ParticleMotion,
    standing: Option<Standing>,
) -> Element<'a, Message> {
    use crate::control::help::Help;
    let scene = super::points::scene(app, device, particles, track, motion, moving(standing));
    column![
        crate::control::points_display::view::<Message>(&app.theme, scene, display_size())
            .info(Id::ParticlesDisplay, Message::Info),
        rule(&app.theme, Axis::Horizontal, Level::Group),
        readout::lines(app, readout::counts(app, device.id))
            .info(Id::ParticlesHealth, Message::Info),
    ]
    .spacing(detail::CONTROL_GAP)
    .into()
}
