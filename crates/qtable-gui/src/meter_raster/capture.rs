//! Unattended screenshots of Raster and scope: simulated sends held on the strips and run
//! through the real reading (`Rasters::read`, so the rows scale their numbers as they do live),
//! without playing a set. Illustrative traffic, not measured. `QTABLE_CAPTURE_METER_RASTER=<scene>`
//! also makes the meters draw the raster, without touching the saved Settings choice.
//!
//! Scenes, each given to every strip:
//!
//! - `events`: five addresses of ticks: a cue, a hat, a kick and snare in turn, and a rare one.
//! - `ramp`: parameters beside a cue: a sawtooth, a slow ramp in MIDI's 0 to 127, a sine, a steady
//!   value and a stair of held values.
//! - `many`: 24 addresses, so sixteen rows and "other" (the engine's bound).
//! - `dense`: sixteen busy addresses and "other" on Groups, Outputs and Main; tracks keep the
//!   `events` and `ramp` mix.
//!
//! The states captures (`QTABLE_CAPTURE_METER_STATES`) hold a raster for each strip's traffic when
//! this variable is set to anything (`from_pattern`).
use super::Rasters;
use crate::app::App;
use crate::meter_flow::Pattern::{self, Hits, Stream};
use qtable_engine::meter::{Band, Mark, StripMeter};
use qtable_engine::model::TrackId;
use qtable_engine::sent::MessageKind::{self, Event, Parameter};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The scene `QTABLE_CAPTURE_METER_RASTER` names, if the variable is set.
pub(crate) fn scene() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_METER_RASTER").ok()
}

/// What an address sent over the window: its ages (seconds ago) and numbers, newest last.
#[derive(Clone, Debug)]
enum Shape {
    /// Events at `rate` a second, the newest `offset` seconds ago.
    Ticks { rate: f32, offset: f32 },
    /// Events at these ages.
    At(&'static [f32]),
    /// A sawtooth from `low` to `high` every `period` seconds, sampled `rate` times a second.
    Saw {
        period: f32,
        rate: f32,
        low: f32,
        high: f32,
    },
    /// One ramp from `low` to `high` across the whole window.
    Ramp { rate: f32, low: f32, high: f32 },
    /// A sine of `freq` cycles a second between `low` and `high`.
    Sine {
        freq: f32,
        rate: f32,
        low: f32,
        high: f32,
    },
    /// The same number `rate` times a second.
    Steady { value: f32, rate: f32 },
    /// Plateaus: each of these values, held for an equal part of the window, sent at `rate`.
    Stairs { values: &'static [f32], rate: f32 },
}

/// The ages a stream of `rate` a second has in the window, newest `offset` ago, newest first.
fn ages(rate: f32, offset: f32) -> Vec<f32> {
    let rate = rate.max(0.01);
    (0..)
        .map(|n| offset + n as f32 / rate)
        .take_while(|age| *age < 2.0)
        .collect()
}

impl Shape {
    /// Each send as (age, number), oldest first. A tick has no number.
    fn sends(&self) -> Vec<(f32, Option<f32>)> {
        let mut sends: Vec<(f32, Option<f32>)> = match self {
            Self::Ticks { rate, offset } => ages(*rate, *offset)
                .into_iter()
                .map(|a| (a, None))
                .collect(),
            Self::At(at) => at.iter().map(|a| (*a, None)).collect(),
            Self::Saw {
                period,
                rate,
                low,
                high,
            } => ages(*rate, 0.0)
                .into_iter()
                .map(|a| {
                    let phase = (2.0 - a) / period;
                    (a, Some(low + (high - low) * phase.fract()))
                })
                .collect(),
            Self::Ramp { rate, low, high } => ages(*rate, 0.0)
                .into_iter()
                .map(|a| (a, Some(low + (high - low) * (2.0 - a) / 2.0)))
                .collect(),
            Self::Sine {
                freq,
                rate,
                low,
                high,
            } => ages(*rate, 0.0)
                .into_iter()
                .map(|a| {
                    let wave = 0.5 + 0.5 * ((2.0 - a) * freq * TAU).sin();
                    (a, Some(low + (high - low) * wave))
                })
                .collect(),
            Self::Steady { value, rate } => ages(*rate, 0.0)
                .into_iter()
                .map(|a| (a, Some(*value)))
                .collect(),
            Self::Stairs { values, rate } => ages(*rate, 0.0)
                .into_iter()
                .map(|a| {
                    let step = (((2.0 - a) / 2.0) * values.len() as f32) as usize;
                    (a, Some(values[step.min(values.len() - 1)]))
                })
                .collect(),
        };
        sends.reverse();
        sends
    }
}

/// One address of a scene.
#[derive(Clone, Debug)]
struct Row {
    address: &'static str,
    kind: MessageKind,
    shape: Shape,
}

fn row(address: &'static str, kind: MessageKind, shape: Shape) -> Row {
    Row {
        address,
        kind,
        shape,
    }
}

/// The scene's addresses, sorted as the engine lists them. `other` rows (the folded rest) come
/// last and have no address.
fn scene_rows(scene: &str, index: usize, heavy: bool) -> (Vec<Row>, Vec<Row>) {
    let events = vec![
        row("/cue/go", Event, Shape::At(&[1.45])),
        row(
            "/hit/hat",
            Event,
            Shape::Ticks {
                rate: 8.0,
                offset: 0.05,
            },
        ),
        row(
            "/hit/kick",
            Event,
            Shape::Ticks {
                rate: 2.0,
                offset: 0.1,
            },
        ),
        row(
            "/hit/snare",
            Event,
            Shape::Ticks {
                rate: 2.0,
                offset: 0.6,
            },
        ),
        row("/scene/next", Event, Shape::At(&[0.2, 1.7])),
    ];
    let ramp = vec![
        row("/cue/go", Event, Shape::At(&[0.8])),
        row(
            "/fader/1",
            Parameter,
            Shape::Saw {
                period: 1.0,
                rate: 30.0,
                low: 0.0,
                high: 1.0,
            },
        ),
        row(
            "/fx/blur",
            Parameter,
            Shape::Ramp {
                rate: 24.0,
                low: 0.0,
                high: 127.0,
            },
        ),
        row(
            "/layer/opacity",
            Parameter,
            Shape::Sine {
                freq: 1.5,
                rate: 40.0,
                low: 0.0,
                high: 1.0,
            },
        ),
        row(
            "/level",
            Parameter,
            Shape::Steady {
                value: 0.5,
                rate: 20.0,
            },
        ),
        row(
            "/video/speed",
            Parameter,
            Shape::Stairs {
                values: &[0.25, 0.5, 1.0, 2.0],
                rate: 6.0,
            },
        ),
    ];
    match scene {
        "events" => (events, Vec::new()),
        "ramp" => (ramp, Vec::new()),
        "many" => (many(index, 16), many(index, 24).split_off(16)),
        "dense" if heavy => (many(index, 16), many(index, 24).split_off(16)),
        "dense" if index.is_multiple_of(2) => (events, Vec::new()),
        _ => (ramp, Vec::new()),
    }
}

/// `count` addresses (of a fixed list of 24, sorted), events as ticks and parameters as traces,
/// with traffic that varies from one to the next.
fn many(salt: usize, count: usize) -> Vec<Row> {
    const NAMES: [(&str, MessageKind); 24] = [
        ("/cue/go", Event),
        ("/cue/stop", Event),
        ("/fader/1", Parameter),
        ("/fader/2", Parameter),
        ("/fx/blur", Parameter),
        ("/fx/glow", Parameter),
        ("/layer/1/opacity", Parameter),
        ("/layer/1/scale", Parameter),
        ("/layer/2/opacity", Parameter),
        ("/layer/2/rotate", Parameter),
        ("/light/1/dim", Parameter),
        ("/light/2/dim", Parameter),
        ("/mix/crossfade", Parameter),
        ("/scene/next", Event),
        ("/scene/prev", Event),
        ("/text/title", Event),
        ("/video/seek", Event),
        ("/video/speed", Parameter),
        ("/zoom/in", Parameter),
        ("/zoom/out", Parameter),
        ("/zone/1/on", Event),
        ("/zone/2/on", Event),
        ("/zone/3/on", Event),
        ("/zone/4/on", Event),
    ];
    NAMES
        .iter()
        .enumerate()
        .take(count)
        .map(|(n, (address, kind))| {
            let step = (n + salt) % 5;
            let shape = match kind {
                Event => Shape::Ticks {
                    rate: [1.0, 3.0, 5.0, 8.0, 2.0][step],
                    offset: 0.05 + 0.07 * n as f32 % 0.4,
                },
                Parameter => match step {
                    0 => Shape::Saw {
                        period: 0.7,
                        rate: 30.0,
                        low: 0.0,
                        high: 1.0,
                    },
                    1 => Shape::Sine {
                        freq: 1.0,
                        rate: 30.0,
                        low: 20.0,
                        high: 90.0,
                    },
                    2 => Shape::Ramp {
                        rate: 20.0,
                        low: 0.0,
                        high: 1.0,
                    },
                    3 => Shape::Sine {
                        freq: 2.5,
                        rate: 40.0,
                        low: 0.0,
                        high: 1.0,
                    },
                    _ => Shape::Steady {
                        value: 0.3,
                        rate: 12.0,
                    },
                },
            };
            row(address, *kind, shape)
        })
        .collect()
}

/// A strip's meter as the engine would hand it: `rows` sorted, then `other` folded, all sent at
/// ages inside the window as of `now`.
fn strip(strip: TrackId, rows: &[Row], other: &[Row], now: Instant) -> StripMeter {
    let at = |age: f32| now.checked_sub(Duration::from_secs_f32(age)).unwrap_or(now);
    let band = |address: &str, kind: MessageKind, last: Option<f32>| Band {
        address: address.into(),
        kind,
        count: 1,
        rate: 0.0,
        last_send: last.map_or(now, at),
        last_value: None,
        last_args: Default::default(),
        source: qtable_engine::source::Source::Output(qtable_engine::model::TrackId(0)),
    };
    let mut marks = Vec::new();
    let mut bands = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let sends = row.shape.sends();
        bands.push(band(row.address, row.kind, sends.last().map(|s| s.0)));
        for (age, value) in sends {
            marks.push(Mark {
                at: at(age),
                row: index,
                kind: row.kind,
                value,
            });
        }
    }
    let folded = (!other.is_empty()).then(|| {
        for row in other {
            for (age, value) in row.shape.sends() {
                marks.push(Mark {
                    at: at(age),
                    row: rows.len(),
                    kind: row.kind,
                    value,
                });
            }
        }
        Band {
            address: Arc::from(""),
            ..band("", Parameter, Some(0.0))
        }
    });
    marks.sort_by_key(|mark| mark.at);
    StripMeter {
        strip,
        events: 1,
        parameters: 1,
        recent: 0,
        recent_events: 0,
        last_send: Some(now),
        dropped: 0,
        last_dropped: None,
        bands,
        other: folded,
        marks,
    }
}

/// The raster the engine's marks give, read as the GUI reads them.
fn raster(strip_id: TrackId, rows: &[Row], other: &[Row]) -> crate::control::meter_raster::Raster {
    let now = Instant::now();
    Rasters::read(&strip(strip_id, rows, other, now), HashMap::new(), now).0
}

/// What a strip's traffic looks like as a raster: a stream is a cue, a sine and a ramp; hits are
/// ticks at that rate and half of it, and a level. None (a quiet strip) has nothing in the window.
pub(crate) fn from_pattern(
    strip_id: TrackId,
    pattern: Option<Pattern>,
) -> crate::control::meter_raster::Raster {
    let (rows, other): (Vec<Row>, Vec<Row>) = match pattern {
        None => (Vec::new(), Vec::new()),
        Some(Stream(rate)) => (
            vec![
                row("/cue/go", Event, Shape::At(&[1.2])),
                row(
                    "/fader/1",
                    Parameter,
                    Shape::Sine {
                        freq: (rate / 40.0).clamp(0.5, 3.0),
                        rate: rate.clamp(10.0, 60.0),
                        low: 0.0,
                        high: 1.0,
                    },
                ),
                row(
                    "/fader/2",
                    Parameter,
                    Shape::Ramp {
                        rate: (rate / 3.0).clamp(8.0, 40.0),
                        low: 0.0,
                        high: 1.0,
                    },
                ),
                row("/scene/next", Event, Shape::At(&[0.3])),
            ],
            Vec::new(),
        ),
        Some(Hits(rate)) => (
            vec![
                row("/hit/kick", Event, Shape::Ticks { rate, offset: 0.1 }),
                row(
                    "/hit/snare",
                    Event,
                    Shape::Ticks {
                        rate: rate / 2.0,
                        offset: 0.4,
                    },
                ),
                row(
                    "/level",
                    Parameter,
                    Shape::Steady {
                        value: 0.5,
                        rate: 3.0,
                    },
                ),
            ],
            Vec::new(),
        ),
    };
    if rows.is_empty() {
        return crate::control::meter_raster::Raster::new(0, false, Vec::new());
    }
    raster(strip_id, &rows, &other)
}

/// Hold the scene on every strip: tracks, Outputs, then Main. Heavy strips (Groups, Outputs and
/// Main) take the dense scene's full load.
pub(crate) fn hold(app: &mut App, scene: &str) {
    let project = app.project();
    let strips: Vec<(TrackId, bool)> = project
        .tracks
        .iter()
        .map(|track| {
            (
                track.id,
                project.descendant_clip_track_ids(track.id).is_some(),
            )
        })
        .chain(project.outputs.iter().map(|output| (output.id, true)))
        .chain(std::iter::once((project.main.id, true)))
        .collect();
    for (index, (id, heavy)) in strips.into_iter().enumerate() {
        let (rows, other) = scene_rows(scene, index, heavy);
        app.meter_rasters.hold(id, raster(id, &rows, &other));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_many_scene_holds_the_engine_s_bound_and_other() {
        let (rows, other) = scene_rows("many", 0, false);
        assert_eq!(rows.len(), qtable_engine::meter::MAX_ADDRESSES);
        assert_eq!(rows.len() + other.len(), 24);
        let raster = raster(TrackId(1), &rows, &other);
        assert_eq!(raster.rows, qtable_engine::meter::MAX_ADDRESSES + 1);
        assert!(raster.other);
    }

    #[test]
    fn the_scenes_list_addresses_sorted_as_the_engine_does() {
        for scene in ["events", "ramp", "many", "dense"] {
            let (rows, _) = scene_rows(scene, 1, true);
            let named: Vec<_> = rows.iter().map(|r| r.address).collect();
            assert!(
                named.windows(2).all(|pair| pair[0] <= pair[1]),
                "{scene}: {named:?}"
            );
        }
    }

    #[test]
    fn every_send_of_a_shape_is_inside_the_window_oldest_first() {
        let (rows, _) = scene_rows("ramp", 0, false);
        for row in rows {
            let sends = row.shape.sends();
            assert!(!sends.is_empty(), "{}", row.address);
            assert!(sends.iter().all(|(age, _)| (0.0..2.0).contains(age)));
            assert!(
                sends.windows(2).all(|pair| pair[0].0 >= pair[1].0),
                "{}",
                row.address
            );
        }
    }

    #[test]
    fn a_quiet_strip_holds_nothing_and_traffic_holds_some() {
        assert!(from_pattern(TrackId(1), None).marks.is_empty());
        assert!(
            !from_pattern(TrackId(1), Some(Stream(40.0)))
                .marks
                .is_empty()
        );
        assert!(!from_pattern(TrackId(1), Some(Hits(3.0))).marks.is_empty());
    }
}
