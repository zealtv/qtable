//! The late and fault readout: the one place the face shows how its stream is doing. It sits
//! under the display in the View cell, so it shows without expanding the device.
//!
//! The engine's snapshot carries each generator device's stream counts (`Snapshot::generators`),
//! counted by the scheduler's ingress and the generator's host, and `counts` reads them for the
//! device. A device with no live stream has no entry, and the lines then show dashes: it keeps
//! its place so the cell does not jump when a stream starts, and a zero would claim the stream
//! was healthy when nothing has measured it.
//!
//! What the cell leaves out, and why. The scheduler also counts blocks thrown away stale, messages
//! a removed route held, messages discarded when a valve closed or a declaration changed, and
//! messages that could not resolve to an output. The first three follow from the user's own edits
//! (an edit, a mute, a route change) and are expected; an unresolved output already says so in
//! the status bar. A silent stream is a stall, which the status bar reports once and the late
//! count already includes. Errors and notices go to the status bar alone; the lines only count.
use crate::app::App;
use crate::messages::Message;
use crate::style::detail;
use iced::Element;
use iced::widget::column;
use qtable_engine::generator::Fault;
use qtable_engine::model::DeviceId;

/// How a device's stream has done, counted by the scheduler and the generator's host. Every count
/// only grows and an edit of the device doesn't reset it: late, skipped and lost count from when
/// the stream began (the device was added or the set opened; a deleted device that is restored
/// begins a new stream); overruns count the device's faults over the whole session, so a restored
/// device keeps them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::device_chain) struct StreamCounts {
    /// Ticks that fell due before their block arrived.
    pub late: u64,
    /// Value messages not sent because a newer tick was ready or the output's Budget had no
    /// room.
    pub skipped: u64,
    /// Renders that took longer than their period.
    pub overruns: u64,
    /// Messages thrown away because an output could not keep up: the one loss a receiver can
    /// miss.
    pub lost: u64,
    /// The generator stopped after a fault and stays silent until its device is edited.
    pub faulted: bool,
}

/// The counts for `device`, or None while its stream isn't running.
pub(in crate::device_chain) fn counts(app: &App, device: DeviceId) -> Option<StreamCounts> {
    app.snapshot
        .generators
        .iter()
        .find(|status| status.device == device)
        .map(|status| StreamCounts {
            late: status.late,
            skipped: status.skipped,
            overruns: u64::from(status.faults.count(Fault::Overrun)),
            lost: status.lost,
            faulted: status.failed,
        })
}

/// A count as the cell shows it, short enough for a 118 px cell at the density of a stream:
/// "842", "9.9k", "120k", "1.2M". Rounds down, so a count never reads higher than it is.
pub(in crate::device_chain) fn short(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..10_000 => format!("{}.{}k", count / 1_000, count % 1_000 / 100),
        10_000..1_000_000 => format!("{}k", count / 1_000),
        _ => format!("{}.{}M", count / 1_000_000, count % 1_000_000 / 100_000),
    }
}

/// The readout cell's rows: one line for what ran late, one for what was lost. Two 20 px rows.
#[cfg(test)]
pub(in crate::device_chain) const ROWS_HEIGHT: f32 =
    2.0 * detail::CONTROL_HEIGHT + detail::DEVICE_ROW_GAP;

/// The readout's two lines for `counts`, dashes where there are none: the View cell's foot.
pub(in crate::device_chain) fn lines<'a>(
    app: &'a App,
    counts: Option<StreamCounts>,
) -> Element<'a, Message> {
    let controls = app.controls();
    let state = crate::control::State::default();
    let line = |text: String| {
        iced::widget::container(
            controls
                .readout(text, state)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .height(detail::CONTROL_HEIGHT)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true)
    };
    let (first, second) = match counts {
        None => (
            "Late \u{2013}  Skipped \u{2013}".to_owned(),
            "Overruns \u{2013}  Lost \u{2013}".to_owned(),
        ),
        Some(counts) => (
            format!(
                "Late {}  Skipped {}",
                short(counts.late),
                short(counts.skipped)
            ),
            if counts.faulted {
                "Faulted: silent".to_owned()
            } else {
                format!(
                    "Overruns {}  Lost {}",
                    short(counts.overruns),
                    short(counts.lost)
                )
            },
        ),
    };
    column![line(first), line(second)]
        .spacing(detail::DEVICE_ROW_GAP)
        .into()
}
