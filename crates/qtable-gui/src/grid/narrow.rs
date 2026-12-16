//! What a column draws at its width: as it narrows, elements leave whole, one at a time in a set
//! order, rather than clip (the ladder decided 2026-12-16). Live 12 at a track's least width keeps
//! the launch and stop buttons, the meter, Activator and Solo (stacked) and the name's first
//! letter, and loses the routing block whole, nothing overflowing into the next column (a Live 12
//! check, 2026-12-16). The widths between were not observed in Live; the ones here are qtable's
//! own, chosen 2026-12-16 so each element leaves before it would be squeezed.
//!
//! The launch button, the stop button, the meter, Activator and Solo never leave.
use crate::control::drop_whole::keep;

/// An element of a column that leaves whole when the column is too narrow for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Track Delay's "ms" switch: the field takes its room.
    DelayUnit,
    /// The Output row's chooser (a track's routing, an output's host).
    Output,
    /// The Throughput row's messages/s figure.
    ThroughputRate,
    /// Solo beside the Activator; without it they stack, Activator above Solo.
    SoloBeside,
    /// The Path row's field.
    Path,
    /// The title's whole text; without it the title shows the name's first letter.
    Name,
    /// The status row's progress line under a playing clip.
    Progress,
    /// The Track Delay row's field.
    TrackDelay,
    /// The Throughput row's load bars.
    ThroughputBars,
    /// The clip names beside the launch buttons.
    ClipNames,
}

impl Part {
    /// The order they leave as a column narrows, first to last.
    pub(crate) const ORDER: [Self; 10] = [
        Self::DelayUnit,
        Self::Output,
        Self::ThroughputRate,
        Self::SoloBeside,
        Self::Path,
        Self::Name,
        Self::Progress,
        Self::TrackDelay,
        Self::ThroughputBars,
        Self::ClipNames,
    ];

    /// The least column width that shows it whole.
    pub(crate) const fn least(self) -> f32 {
        match self {
            Self::DelayUnit => 76.0,
            Self::Output | Self::ThroughputRate => 64.0,
            Self::SoloBeside => 60.0,
            Self::Path => 52.0,
            Self::Name | Self::Progress | Self::TrackDelay => 44.0,
            Self::ThroughputBars => 40.0,
            Self::ClipNames => 36.0,
        }
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// The parts a column of one width shows, and that width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    shown: u16,
    width: f32,
}

impl Fit {
    /// Every part, at the default width (the strip builders' tests draw at it).
    #[cfg(test)]
    pub(crate) const ALL: Self = Self {
        shown: (1 << Part::ORDER.len()) - 1,
        width: super::width::DEFAULT,
    };

    /// The parts a column `width` wide shows: they leave in `Part::ORDER` until each one left
    /// has its least width.
    pub(crate) fn at(width: f32) -> Self {
        let shown = keep(&Part::ORDER, &Part::ORDER, |shown| {
            shown.iter().all(|part| part.least() <= width)
        });
        Self {
            shown: shown.iter().fold(0, |bits, part| bits | part.bit()),
            width,
        }
    }

    pub(crate) fn shows(self, part: Part) -> bool {
        self.shown & part.bit() != 0
    }

    /// The column's width.
    pub(crate) fn width(self) -> f32 {
        self.width
    }

    /// Whether a strip row has anything to draw: the Mixer always does; the others hold one
    /// element each, and an empty cell keeps the rows level.
    pub(crate) fn shows_row(self, row: super::Row) -> bool {
        use super::Row;
        match row {
            Row::Mixer => true,
            Row::Output => self.shows(Part::Output),
            Row::Path => self.shows(Part::Path),
            Row::TrackDelay => self.shows(Part::TrackDelay),
            Row::Throughput => self.shows(Part::ThroughputBars),
        }
    }
}

/// The title a header shows: the whole of it, or from a column too narrow for it, the first
/// letter of the name with no number or ellipsis, as Live shows "M" for a narrowed "MIDI" track.
pub(crate) fn title(fit: Fit, whole: String, name: &str) -> String {
    if fit.shows(Part::Name) {
        whole
    } else {
        name.chars().next().map(String::from).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_sizes_show_everything_from_the_default_and_the_least_at_twenty_four() {
        for width in [104.0, 208.0, 292.0] {
            assert_eq!(Fit::at(width).shown, Fit::ALL.shown, "{width}");
        }
        let at_24 = Fit::at(24.0);
        assert!(Part::ORDER.iter().all(|part| !at_24.shows(*part)));
        let at_64 = Fit::at(64.0);
        assert!(!at_64.shows(Part::DelayUnit));
        assert!(
            Part::ORDER[1..].iter().all(|part| at_64.shows(*part)),
            "64 loses only the ms switch"
        );
    }

    #[test]
    fn parts_leave_one_at_a_time_in_order_and_come_back_in_reverse() {
        let mut shown_before = Part::ORDER.len();
        for width in (20..=110).rev() {
            let fit = Fit::at(width as f32);
            let shown: Vec<_> = Part::ORDER.iter().filter(|p| fit.shows(**p)).collect();
            // What is shown is always the tail of the order: nothing comes back out of turn.
            assert_eq!(
                shown,
                Part::ORDER[Part::ORDER.len() - shown.len()..]
                    .iter()
                    .collect::<Vec<_>>(),
                "{width}"
            );
            assert!(shown.len() <= shown_before);
            shown_before = shown.len();
        }
    }

    #[test]
    fn a_narrow_title_is_the_names_first_letter() {
        assert_eq!(title(Fit::at(104.0), "2 Kick".into(), "Kick"), "2 Kick");
        assert_eq!(title(Fit::at(24.0), "2 Kick".into(), "Kick"), "K");
        assert_eq!(title(Fit::at(24.0), "3".into(), ""), "");
    }
}
