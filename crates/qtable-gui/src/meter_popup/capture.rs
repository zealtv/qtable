//! Unattended screenshots of the meter popup: simulated addresses held on the first track and
//! in the snapshot's meters (so the popup reads the numbers it would read from the engine), and
//! the popup opened on it at startup. Illustrative traffic, not measured.
//! `QTABLE_CAPTURE_METER_POPUP=<scene>` also makes the meters draw the scene's kind, without
//! touching the saved Settings choice; `QTABLE_CAPTURE_METER_POPUP_AT=<x>,<y>` moves the click.
//!
//! Scenes:
//!
//! - `band`: Address bands, the popup on the band of `/fader/1`.
//! - `other`: Address bands with sixteen addresses and "other", the popup on "other".
//! - `overview-flow`: Peak and flow, the strip's overview: the addresses it has sent to since
//!   the popup opened (the engine keeps the table for the open popup's strip).
//! - `overview-many`: the same with sixteen addresses and "other".
//! - `overview-score`: Score, the strip's overview (its feed holds the addresses).
//! - `overview-bands`: Address bands, a click beside the bands: the same overview.
use super::{Open, Target};
use crate::app::App;
use crate::meter_bands::Held;
use crate::meter_flow::{Flow, Pattern};
use crate::meter_setting::MeterChoice;
use iced::Point;
use qtable_engine::meter::{Band, LastArgs, StripMeter};
use qtable_engine::model::TrackId;
use qtable_engine::sent::{MessageKind, OscType};
use qtable_engine::source::Source;
use std::time::{Duration, Instant};

/// The scene `QTABLE_CAPTURE_METER_POPUP` names, if the variable is set.
pub(crate) fn scene() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_METER_POPUP").ok()
}

/// One address of a scene: what the engine would report of it.
struct Spec {
    address: String,
    kind: MessageKind,
    rate: f32,
    /// Seconds since its last send.
    age: f32,
    count: u64,
    args: Vec<OscType>,
}

fn spec(
    address: &str,
    kind: MessageKind,
    rate: f32,
    age: f32,
    count: u64,
    args: Vec<OscType>,
) -> Spec {
    Spec {
        address: address.to_owned(),
        kind,
        rate,
        age,
        count,
        args,
    }
}

fn few() -> Vec<Spec> {
    use MessageKind::{Event, Parameter};
    vec![
        spec("/cue/go", Event, 0.0, 3.2, 12, vec![OscType::Int(1)]),
        spec(
            "/fader/1",
            Parameter,
            38.0,
            0.02,
            5210,
            vec![OscType::Float(0.62)],
        ),
        spec(
            "/fader/2",
            Parameter,
            12.5,
            0.05,
            1904,
            vec![OscType::Float(0.31), OscType::Int(2)],
        ),
        spec(
            "/scene/next",
            Event,
            2.0,
            0.3,
            88,
            vec![OscType::String("intro".into())],
        ),
    ]
}

/// The mockups' closer look (6 Pad), so the overview can be read against it.
fn pad() -> Vec<Spec> {
    use MessageKind::{Event, Parameter};
    vec![
        spec(
            "/stage/pad/cue",
            Event,
            0.0,
            4.0,
            12,
            vec![OscType::String("go".into())],
        ),
        spec(
            "/stage/pad/cutoff",
            Parameter,
            7.3,
            0.1,
            1204,
            vec![OscType::Float(0.35)],
        ),
        spec(
            "/stage/pad/note",
            Event,
            3.6,
            0.2,
            310,
            vec![OscType::Int(60), OscType::Int(100), OscType::Float(0.7)],
        ),
        spec(
            "/stage/pad/pan",
            Parameter,
            3.3,
            0.2,
            700,
            vec![OscType::Float(0.39)],
        ),
        spec(
            "/stage/pad/xy",
            Parameter,
            5.6,
            0.1,
            980,
            vec![OscType::Float(0.55), OscType::Float(0.2)],
        ),
        spec(
            "/synth/voice/3/filter/resonance/amount",
            Parameter,
            1.2,
            0.6,
            90,
            vec![OscType::Float(0.8)],
        ),
    ]
}

fn many() -> Vec<Spec> {
    use MessageKind::{Event, Parameter};
    (0..16)
        .map(|n| {
            let kind = if n % 4 == 0 { Event } else { Parameter };
            spec(
                &format!("/ch/{:02}/level", n + 1),
                kind,
                (n as f32 + 1.0) * 2.0,
                0.05 * n as f32,
                100 * (n as u64 + 1),
                vec![OscType::Float(n as f32 / 16.0)],
            )
        })
        .collect()
}

fn pattern(spec: &Spec) -> Option<Pattern> {
    match (spec.kind, spec.rate > 0.0) {
        (_, false) => None,
        (MessageKind::Parameter, true) => Some(Pattern::Stream(spec.rate)),
        (MessageKind::Event, true) => Some(Pattern::Hits(spec.rate)),
    }
}

/// What the scene's addresses are sent by, from the shown project's first track so the popup
/// can name them: its clips for events, its parameters' controls for parameter sends (the
/// Output's own send where it has none of either). Each address takes the next, in turn.
fn sources(app: &App, strip: TrackId) -> (Vec<Source>, Vec<Source>) {
    let project = app.project();
    let Some(track) = project.track(strip) else {
        return (Vec::new(), Vec::new());
    };
    let clips = track
        .slots
        .iter()
        .enumerate()
        .filter_map(|(slot, s)| Some(Source::clip(strip, s.clip.as_ref()?.id, slot)))
        .collect();
    let parameters = track
        .parameters(&project.definitions)
        .map(|p| p.source())
        .collect();
    (clips, parameters)
}

fn band(spec: &Spec, now: Instant, other: bool, source: Source) -> Band {
    Band {
        address: if other { "" } else { spec.address.as_str() }.into(),
        kind: spec.kind,
        count: spec.count,
        rate: spec.rate,
        last_send: now - Duration::from_secs_f32(spec.age),
        last_value: spec.args.iter().find_map(|arg| match arg {
            OscType::Float(v) => Some(*v),
            OscType::Int(v) => Some(*v as f32),
            _ => None,
        }),
        last_args: LastArgs::of(&spec.args),
        source,
    }
}

/// The first track, which every scene is about.
fn strip(app: &App) -> Option<TrackId> {
    app.project().tracks.first().map(|track| track.id)
}

/// What the scene draws and which address or band it opens.
fn contents(scene: &str) -> (MeterChoice, Vec<Spec>, Option<Spec>, Target) {
    let folded = || {
        spec(
            "",
            MessageKind::Parameter,
            21.0,
            0.04,
            3400,
            vec![OscType::Float(0.5), OscType::Float(0.25)],
        )
    };
    match scene {
        "band" => (
            MeterChoice::AddressBands,
            few(),
            None,
            Target::Address("/fader/1".into()),
        ),
        "other" => (
            MeterChoice::AddressBands,
            many(),
            Some(folded()),
            Target::Other,
        ),
        "overview-score" => (MeterChoice::RasterScope, pad(), None, Target::Overview),
        "overview-bands" => (MeterChoice::AddressBands, pad(), None, Target::Overview),
        "overview-many" => (
            MeterChoice::PeakFlow,
            many(),
            Some(folded()),
            Target::Overview,
        ),
        _ => (MeterChoice::PeakFlow, pad(), None, Target::Overview),
    }
}

/// At startup: draw the scene's kind and open the popup on the first track's meter.
pub(crate) fn apply(app: &mut App) {
    let Some(scene) = scene() else {
        return;
    };
    let (choice, _, _, target) = contents(&scene);
    app.remote.hold_meter(choice);
    crate::settings_pane::apply_meter(app);
    let at = std::env::var("QTABLE_CAPTURE_METER_POPUP_AT")
        .ok()
        .and_then(|value| {
            let (x, y) = value.split_once(',')?;
            Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .unwrap_or(Point::new(52.0, 345.0));
    if let Some(strip) = strip(app) {
        app.open_overlay(crate::overlay::Overlay::MeterPopup(Open {
            at,
            strip,
            target,
        }));
    }
}

/// Every tick: hold the scene's traffic where the engine's snapshot would carry it.
pub(crate) fn hold(app: &mut App) {
    let Some(scene) = scene() else {
        return;
    };
    let Some(strip) = strip(app) else {
        return;
    };
    let (choice, specs, other, _) = contents(&scene);
    let now = Instant::now();
    let (clips, parameters) = sources(app, strip);
    let fallback = Source::Output(strip);
    let source_of = |index: usize, spec: &Spec| -> Source {
        let pool = if spec.kind == MessageKind::Event {
            &clips
        } else {
            &parameters
        };
        if pool.is_empty() {
            fallback
        } else {
            pool[index % pool.len()]
        }
    };
    let meter = StripMeter {
        strip,
        events: specs
            .iter()
            .filter(|s| s.kind == MessageKind::Event)
            .map(|s| s.count)
            .sum(),
        parameters: specs
            .iter()
            .filter(|s| s.kind == MessageKind::Parameter)
            .map(|s| s.count)
            .sum::<u64>()
            + other.as_ref().map_or(0, |o| o.count),
        recent: specs
            .iter()
            .chain(other.iter())
            .map(|s| s.rate.round() as u64)
            .sum::<u64>()
            .max(if choice == MeterChoice::PeakFlow {
                40
            } else {
                0
            }),
        recent_events: specs
            .iter()
            .filter(|s| s.kind == MessageKind::Event)
            .map(|s| s.rate.round() as u64)
            .sum(),
        last_send: Some(now - Duration::from_millis(20)),
        dropped: 0,
        last_dropped: None,
        bands: specs
            .iter()
            .enumerate()
            .map(|(index, s)| band(s, now, false, source_of(index, s)))
            .collect(),
        other: other.as_ref().map(|s| band(s, now, true, fallback)),
        marks: Vec::new(),
    };
    app.snapshot.meters.strips = vec![meter];
    let held = specs
        .iter()
        .map(|s| (s, false))
        .chain(other.iter().map(|s| (s, true)))
        .map(|(s, folded)| Held {
            address: s.address.clone(),
            other: folded,
            kind: s.kind,
            pattern: pattern(s),
            age: s.age,
            sent: None,
        })
        .collect();
    app.meter_bands.hold(strip, held);
    app.meter_flows
        .hold(strip, Flow::simulated(Pattern::Stream(40.0)));
    app.meter_scores.hold(
        strip,
        crate::meter_score::capture::from_pattern(strip, Some(Pattern::Stream(40.0))),
    );
}

/// The first row of the open popup that a click would reveal, a parameter's before any other, for
/// `QTABLE_CAPTURE_REVEAL`.
pub(crate) fn first_reveal(app: &App, open: &Open) -> Option<Source> {
    let revealing: Vec<Source> = super::open_lines(app, open, Instant::now())
        .into_iter()
        .filter_map(|line| match line {
            super::Line::Address(row) => row.reveal,
            _ => None,
        })
        .collect();
    revealing
        .iter()
        .find(|source| matches!(source, Source::Parameter { .. }))
        .or(revealing.first())
        .copied()
}
