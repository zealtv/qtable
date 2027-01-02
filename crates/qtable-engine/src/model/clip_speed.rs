//! Half Speed and Double Speed: a clip with every time in it scaled.
//!
//! Speed is an edit and not a setting (decided 2026-12-30): the clip that comes out is an ordinary
//! one, and nothing in it says that it was scaled. Times scale about beat 0, markers included,
//! since a time can't go below it.
//!
//! Each type of the clip is taken apart here field by field, with no `..`, so that a field added to
//! one of them doesn't compile until this file says whether it moves.
use super::region::Region;
use super::*;

/// The latest time that a scaled clip may hold, in ticks. A set stores beats as an `f64`, and past
/// this the tick that is read back can be farther from the grid than loading allows.
const LAST: u64 = 1 << 43;

/// Which way a clip's speed goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedChange {
    /// Every time doubles: the clip takes twice as long. Always exact.
    Half,
    /// Every time halves: the clip takes half as long.
    Double,
}

impl SpeedChange {
    /// What the edit is called, in the undo history and wherever a client names it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Half => "Half Speed",
            Self::Double => "Double Speed",
        }
    }

    /// How many times the clip's times double: -1 where they halve.
    pub(crate) const fn doublings(self) -> i32 {
        match self {
            Self::Half => 1,
            Self::Double => -1,
        }
    }

    fn scale(self) -> Scale {
        let (numerator, denominator) = match self {
            Self::Half => (2, 1),
            Self::Double => (1, 2),
        };
        Scale {
            about: BeatTime::ZERO,
            numerator,
            denominator,
        }
    }
}

/// A marker of a clip or of an Unlinked envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
    Start,
    End,
    LoopStart,
    LoopEnd,
}

/// Why a clip's speed can't change. The clip is then left as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SpeedRefusal {
    /// The marker would fall between two ticks: a loop a part of a tick short would drift against
    /// the bar on every pass. `lane` is the Unlinked envelope whose marker it is; None for the
    /// clip's own.
    Marker {
        marker: Marker,
        lane: Option<ArgumentRef>,
    },
    /// Two points of this lane that stand at different times would meet, which would make a jump of
    /// the line between them.
    Points { lane: ArgumentRef },
    /// A time would pass the latest a set can hold.
    OutOfRange,
}

impl SpeedRefusal {
    /// What a client shows, with each lane as `name` calls it.
    pub(crate) fn text(&self, name: impl Fn(&ArgumentRef) -> String) -> String {
        match self {
            Self::Marker { marker, lane } => {
                let marker = match marker {
                    Marker::Start => "Start",
                    Marker::End => "End",
                    Marker::LoopStart => "Loop Start",
                    Marker::LoopEnd => "Loop End",
                };
                let whose = lane.as_ref().map_or("the clip's".into(), |lane| {
                    format!("the {} envelope's", name(lane))
                });
                format!("{whose} {marker} can't be halved exactly")
            }
            Self::Points { lane } => {
                format!("two points of the {} envelope would meet", name(lane))
            }
            Self::OutOfRange => "the clip would be too long".into(),
        }
    }
}

/// How many times fell between two ticks and moved down to the earlier one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rounded {
    pub hits: usize,
    pub points: usize,
}

impl Clip {
    /// This clip with every time in it scaled: its hits, its envelopes' points, its markers and
    /// loop, and those of its Unlinked envelopes. A Linked follow action follows the loop by itself.
    pub(crate) fn at_speed(&self, change: SpeedChange) -> Result<(Self, Rounded), SpeedRefusal> {
        let scale = change.scale();
        let mut scaled = self.clone();
        let mut rounded = Rounded::default();
        let markers = scale.region(self.region(), None)?;
        let Clip {
            start,
            end,
            loop_start,
            loop_end,
            looping,
            lanes,
            events,
            follow_actions,
            id: _,
            name: _,
            colour: _,
            quantisation: _,
            launch_mode: _,
            legato: _,
            active: _,
            // Its text stays as typed, as a message's does, and goes on counting real beats.
            script: _,
        } = &mut scaled;
        // Its time counts set beats from the launch, and no content.
        let ClipFollowActions {
            actions: _,
            linked: _,
            multiplier: _,
            time: _,
        } = follow_actions;
        Region {
            start: *start,
            end: *end,
            loop_start: *loop_start,
            loop_end: *loop_end,
            looping: *looping,
        } = markers;
        rounded.hits = scale.hits(events)?;
        for lane in lanes {
            match lane {
                Lane::Events(EventLane { definition: _ }) => {}
                // Its text stays as typed: `clip.beat` in it goes on counting real beats.
                Lane::Message(MessageLane { key: _, block: _ }) => {}
                Lane::Envelope(AutomationEnvelope {
                    target,
                    points,
                    region,
                }) => {
                    if let Some(region) = region {
                        *region = scale.region(*region, Some(target))?;
                    }
                    rounded.points += scale.points(points, target)?;
                }
            }
        }
        Ok((scaled, rounded))
    }
}

/// A scale of times by an exact ratio about a point that stays where it is.
#[derive(Clone, Copy)]
struct Scale {
    about: BeatTime,
    numerator: u32,
    /// Never 0.
    denominator: u32,
}

impl Scale {
    /// Where `time` goes, and whether that was rounded down to a tick. Down and never up, so that
    /// what stands before a marker stays before it; and rounding down composes, so that repeated
    /// halving drifts no further than one rounding does.
    fn time(self, time: BeatTime) -> Result<(BeatTime, bool), SpeedRefusal> {
        let about = i128::from(self.about.0);
        let denominator = i128::from(self.denominator);
        let from = (i128::from(time.0) - about) * i128::from(self.numerator);
        let ticks = u64::try_from(about + from.div_euclid(denominator))
            .ok()
            .filter(|ticks| *ticks <= LAST)
            .ok_or(SpeedRefusal::OutOfRange)?;
        Ok((BeatTime(ticks), from.rem_euclid(denominator) != 0))
    }

    /// The markers of the clip, or of the Unlinked envelope `lane`, each exactly.
    fn region(self, region: Region, lane: Option<&ArgumentRef>) -> Result<Region, SpeedRefusal> {
        let exactly = |marker, time| match self.time(time)? {
            (time, false) => Ok(time),
            (_, true) => Err(SpeedRefusal::Marker {
                marker,
                lane: lane.cloned(),
            }),
        };
        let Region {
            start,
            end,
            loop_start,
            loop_end,
            looping,
        } = region;
        Ok(Region {
            start: exactly(Marker::Start, start)?,
            end: exactly(Marker::End, end)?,
            loop_start: exactly(Marker::LoopStart, loop_start)?,
            loop_end: exactly(Marker::LoopEnd, loop_end)?,
            looping,
        })
    }

    /// Moves the hits, and says how many were rounded. Hits may meet, and all are sent.
    fn hits(self, hits: &mut [Event]) -> Result<usize, SpeedRefusal> {
        let mut rounded = 0;
        for hit in hits.iter() {
            rounded += usize::from(self.time(hit.position)?.1);
        }
        if rounded > 0 {
            // Hits of one lane on one tick play in stored order, which need not be time's: those
            // that meet go on playing in the order they did.
            hits.sort_by_key(|hit| hit.position);
        }
        for hit in hits {
            let Event {
                position,
                definition: _,
                arguments: _,
                variables: _,
                chance: _,
            } = hit;
            *position = self.time(*position)?.0;
        }
        Ok(rounded)
    }

    /// Moves the points of `lane`, and says how many were rounded. The line between them keeps its
    /// shape: it reads how far along a stretch a time stands, and a smooth point takes its
    /// direction from its neighbours' values alone.
    fn points(self, points: &mut [Breakpoint], lane: &ArgumentRef) -> Result<usize, SpeedRefusal> {
        let mut rounded = 0;
        // Where the point before stood, and where it stands now.
        let mut before = None;
        for point in points {
            let Breakpoint {
                time,
                value: _,
                curve: _,
                rest: _,
                way: _,
            } = point;
            let was = *time;
            let (now, moved_down) = self.time(was)?;
            if before.is_some_and(|(stood, stands)| stood != was && stands == now) {
                return Err(SpeedRefusal::Points { lane: lane.clone() });
            }
            before = Some((was, now));
            rounded += usize::from(moved_down);
            *time = now;
        }
        Ok(rounded)
    }
}

#[cfg(test)]
mod tests;
