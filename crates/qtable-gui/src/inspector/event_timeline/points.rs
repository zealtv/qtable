//! The glue between the canvas and `point_gesture`: an envelope row's plot, the keys held,
//! and the readout text. The gestures themselves live in the pure module so the one-lane
//! view reuses them unchanged.
use super::*;
use crate::inspector::lane_row::paint;
use crate::inspector::point_gesture::{Hit, Keys, Lane, Plot, Readout};

/// Space above and below the curve's extremes within a lane.
pub(super) const CURVE_PAD: f32 = 6.0;
/// The same of a strip of colour, whose room above and below takes a time selection.
const STRIP_PAD: f32 = 8.0;

impl Timeline {
    pub(super) fn keys(&self) -> Keys {
        Keys {
            alt: self.context.alt_down,
            shift: self.context.shift_down,
            command: self.context.command_down,
        }
    }

    /// The plot of an envelope row, in canvas coordinates.
    pub(super) fn plot(&self, row: usize, layout: &Layout) -> Plot {
        let lane = &self.model.rows[row];
        Plot {
            left: layout.label,
            width: layout.span(),
            top: RULER_HEIGHT + lane.top + CURVE_PAD,
            height: lane.height - 2.0 * CURVE_PAD,
        }
    }

    /// An envelope row as the gestures see it; `None` for an event row. A lane of several numbers
    /// gives its first.
    pub(super) fn lane(&self, row: usize, layout: &Layout) -> Option<Lane> {
        self.number_lane(row, 0, layout)
    }

    /// An envelope row as the gestures see `number` of it; the one after a span's last is its band.
    pub(super) fn number_lane(&self, row: usize, number: usize, layout: &Layout) -> Option<Lane> {
        let envelope = self.envelope(row)?;
        let band = envelope.row.banded() && number == envelope.row.rows();
        let envelope = match number {
            _ if band => std::borrow::Cow::Borrowed(envelope),
            0 => std::borrow::Cow::Borrowed(envelope),
            _ => std::borrow::Cow::Owned(envelope.on(number)),
        };
        let held = match self.context.held.get(row) {
            Some(held) if !held.is_empty() => held.clone(),
            _ => self
                .live
                .get(row)
                .copied()
                .flatten()
                .map(|l| l.value)
                .into_iter()
                .collect(),
        };
        let painted = envelope.row.painted();
        let mut plot = self.plot(row, layout);
        if painted {
            plot.top += STRIP_PAD - CURVE_PAD;
            plot.height -= 2.0 * (STRIP_PAD - CURVE_PAD);
        }
        let lane = envelope
            .lane(
                plot,
                crate::inspector::clip_markers::extent(&self.clip, self.signature),
                self.grid.ticks(),
            )
            .with_time(layout.axis)
            .with_default(held);
        Some(match (painted, band) {
            (true, _) => lane.on_strip(),
            (_, true) => lane.on_band(),
            _ => lane,
        })
    }

    /// Every number's lane of an envelope row, which they share; of a colour's, its one strip.
    pub(super) fn number_lanes(&self, row: usize, layout: &Layout) -> Vec<Lane> {
        let numbers = self.envelope(row).map_or(0, |e| match e.row.painted() {
            true => 1,
            false => e.row.rows(),
        });
        (0..numbers)
            .filter_map(|n| self.number_lane(row, n, layout))
            .collect()
    }

    /// What is under `at` in an envelope row, and which number's line it is on.
    pub(super) fn under(&self, row: usize, layout: &Layout, at: Point) -> Option<(usize, Hit)> {
        self.envelope(row)?;
        Some(paint::nearest(&self.number_lanes(row, layout), at))
    }

    /// `action`, saying which number's line it was asked on where the row has several.
    pub(super) fn on_row(&self, at: Option<(usize, usize)>, action: Action) -> Action {
        match at.and_then(|(row, number)| Some((self.envelope(row)?, number))) {
            Some((lane, number)) if lane.row.lane.kind.is_some() => {
                let number = if number < lane.row.rows() { number } else { 0 };
                Action::OnRow(number, Box::new(action))
            }
            _ => action,
        }
    }

    /// What a gesture's start is checked against when it releases.
    pub(super) fn point_target(&self, row: usize) -> Option<PointTarget> {
        Some(PointTarget {
            key: self.key,
            revision: self.context.revision,
            target: self.envelope(row)?.target.clone(),
        })
    }

    pub(super) fn readout(
        &self,
        (row, number): (usize, usize),
        readout: Readout,
    ) -> Option<String> {
        Some(match readout {
            Readout::Value(value) => self.envelope(row)?.on(number).value_text(value),
            Readout::Ends(ends) => self.envelope(row)?.values_text(&ends),
            Readout::Curve(curve) => format!("Curve {curve:.2}"),
            Readout::Time(time) => {
                crate::inspector::musical_time::format_position(time, self.signature)
            }
        })
    }
}
