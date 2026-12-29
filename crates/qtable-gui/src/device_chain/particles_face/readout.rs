//! The late and fault readout: the one place the face shows how its stream is doing. It stands at
//! the right end of the line at the face's foot (`foot`), so it shows without expanding the device.
//!
//! The engine's snapshot carries each generator device's stream counts (`Snapshot::generators`),
//! counted by the scheduler's ingress and the generator's host, and `counts` reads them for the
//! device. A device with no live stream has no entry, and the line then shows dashes: it keeps
//! its place so nothing jumps when a stream starts, and a zero would claim the stream
//! was healthy when nothing has measured it.
//!
//! What the cell leaves out, and why. The scheduler also counts blocks thrown away stale, messages
//! a removed route held, messages discarded when a valve closed or a declaration changed, and
//! messages that could not resolve to an output. The first three follow from the user's own edits
//! (an edit, a mute, a route change) and are expected; an unresolved output already says so in
//! the status bar. A silent stream is a stall, which the status bar reports once and the late
//! count already includes. Errors and notices go to the status bar alone; the line only counts. That a
//! stream faulted, the state word and the foot line say.
use crate::app::App;
use crate::control::measure::Face;
use crate::control::steady::{Room, Steady};
use crate::messages::Message;
use crate::style::detail;
use iced::Element;
use iced::widget::{container, row, text};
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

/// A count as the line shows it, short enough for a face's foot at the density of a stream:
/// "842", "9.9k", "120k", "1.2M". Rounds down, so a count never reads higher than it is.
pub(in crate::device_chain) fn short(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..10_000 => format!("{}.{}k", count / 1_000, count % 1_000 / 100),
        10_000..1_000_000 => format!("{}k", count / 1_000),
        _ => format!("{}.{}M", count / 1_000_000, count % 1_000_000 / 100_000),
    }
}

/// The four counts at the right end of the face's foot, behind a thin line: dashes where there are none.
/// Each figure has room for two, so the words keep their places from 0 to 99, and past that they move only as
/// a count gains a figure.
pub(in crate::device_chain) fn line<'a>(
    app: &'a App,
    counts: Option<StreamCounts>,
) -> Element<'a, Message> {
    let theme = app.theme;
    let size = iced::Pixels(detail::TEXT_SIZE as f32);
    let count = |word: &'static str, of: fn(&StreamCounts) -> u64| {
        let count = counts.map(|counts| of(&counts));
        let figures = count.map_or_else(|| "\u{2013}".to_owned(), short);
        // Only a count that says something went wrong stands out.
        let ink = if count.unwrap_or(0) > 0 {
            theme.control_foreground
        } else {
            theme.path_parent
        };
        let face = Face::canvas(size.0);
        let figures = Room::Widest(vec!["00".into()]).lay(&figures, face);
        let word = (text(word).size(size).color(ink)).wrapping(text::Wrapping::None);
        row![word, Element::from(Steady::new(figures, face, ink))].spacing(4)
    };
    let divider = container(
        iced::widget::Space::new()
            .width(theme.pixels.line(1.0))
            .height(12),
    )
    .style(move |_| container::background(theme.foot_divider));
    row![
        divider,
        iced::widget::Space::new().width(DIVIDER_GAP),
        row![
            count("Late", |c| c.late),
            count("Skipped", |c| c.skipped),
            count("Overruns", |c| c.overruns),
            count("Lost", |c| c.lost),
        ]
        .spacing(8),
    ]
    .align_y(iced::Alignment::Center)
    .into()
}

/// Between the thin line and the first count.
const DIVIDER_GAP: f32 = 6.0;
