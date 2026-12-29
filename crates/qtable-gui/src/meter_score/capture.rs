//! Simulated traffic for pictures of Score, held on the strips and run through the real reading
//! (`super::read`) tick by tick, without playing a set. Illustrative, not measured.
//! `QTABLE_CAPTURE_METER_SCORE=<scene>` also makes the meters draw Score, without touching the
//! saved Settings choice.
//!
//! The traffic is a port of the one the design's mock-up was drawn with (2026-12-29), message for
//! message, so the two can be laid side by side: 120 beats a minute, every message a pure function of
//! the seed and the time.
//!
//! Scenes:
//!
//! - `set`: eight strips, each with a job of its own: a kick, a kit, a sweep, a pad with a colour,
//!   cues, a layer of everything light, a busy strip of sixteen addresses, and a silent one.
//! - `light`, `drums`, `heavy`, `sixteen`, `all`: that mix on every strip.
//!
//! The states captures (`QTABLE_CAPTURE_METER_STATES`) hold a Score for each strip's traffic when this
//! variable is set to anything (`from_pattern`).
use super::{Strip, read};
use crate::app::App;
use crate::control::meter_score::Score;
use crate::meter_flow::Pattern;
use crate::meter_kinds::{Kind, Range};
use qtable_engine::meter::{Band, LastArgs, MAX_ADDRESSES, Mark, Numbers, StripMeter};
use qtable_engine::model::{ColourModel, TrackId};
use qtable_engine::sent::{MessageKind, OscType};
use qtable_engine::source::Source;
use std::f64::consts::{PI, TAU};
use std::time::{Duration, Instant};

/// The scene `QTABLE_CAPTURE_METER_SCORE` names, if the variable is set.
pub(crate) fn scene() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_METER_SCORE").ok()
}

/// The moment every picture shows, in seconds of the traffic, as the mock-up's stills do.
const SHOWN: f64 = 16.9;
/// The ticks that lead up to it, and what they are apart: long enough for a switch turned on
/// before the window to be known.
const LEAD: f64 = 4.0;
const TICK: f64 = 1.0 / 30.0;

const UNIT: Range = Range {
    low: 0.0,
    high: 1.0,
};

/// Every address there is: its name, whether it sends events, and what it carries.
fn addresses() -> [(&'static str, Kind); 20] {
    let number = Kind::Number {
        at: 0,
        range: Some(UNIT),
    };
    let colour = Kind::Colour {
        at: 0,
        model: ColourModel::Rgb,
        ranges: [UNIT; 3],
    };
    let pad = Kind::Pad {
        at: 0,
        ranges: [UNIT; 2],
    };
    let hit = |ranges| Kind::Hit { ranges };
    let velocity = hit([None, Some(UNIT), None, None]);
    let pan = Range {
        low: -1.0,
        high: 1.0,
    };
    [
        ("/kick", velocity),
        ("/filter/cutoff", number),
        ("/pad/xy", pad),
        ("/light/rgb", colour),
        ("/cue/say", Kind::Word),
        ("/fx/freeze", Kind::Switch { at: 0 }),
        (
            "/synth/voice",
            Kind::Numbers {
                count: 4,
                ranges: [None; 4],
            },
        ),
        ("/hat", velocity),
        ("/macro/3", Kind::Number { at: 0, range: None }),
        (
            "/swarm/p",
            Kind::Numbers {
                count: 3,
                ranges: [None, Some(UNIT), Some(UNIT), None],
            },
        ),
        ("/filter/res", number),
        ("/pad/b", pad),
        ("/light/b", colour),
        ("/loop/window", Kind::Span { at: 0, range: UNIT }),
        ("/snare", hit([None, Some(UNIT), Some(pan), None])),
        ("/clap", hit([None; 4])),
        ("/synth/a", number),
        ("/synth/b", number),
        ("/synth/c", number),
        ("/synth/d", number),
    ]
}

/// The strips of the scene `set`: what each sends.
const SET: [&str; 8] = [
    "hits",
    "hits events",
    "slider",
    "xy colour",
    "text",
    "hits slider xy colour text",
    "hits slider xy colour text pairs events dials",
    "",
];

fn mix(scene: &str) -> &'static str {
    match scene {
        "light" => SET[5],
        "drums" => "hits events mix",
        "heavy" => "hits slider xy colour text mix flood",
        "sixteen" => SET[6],
        "all" => "hits slider xy colour text pairs events dials mix flood stray",
        _ => "",
    }
}

// ---- the mock-up's traffic ----

/// From 0 to 1, always the same for the same two numbers.
fn hash(n: i32, seed: i32) -> f64 {
    let mut x = (n as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((seed as u32).wrapping_mul(668_265_263));
    x = (x ^ (x >> 13)).wrapping_mul(1_274_126_177);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

/// A number that wanders from one `hash` to the next.
fn wander(x: f64, seed: i32) -> f64 {
    let (i, f) = (x.floor(), x - x.floor());
    let u = f * f * (3.0 - 2.0 * f);
    hash(i as i32, seed) * (1.0 - u) + hash(i as i32 + 1, seed) * u
}

fn hsv(hue: f64, s: f64, v: f64) -> [f64; 3] {
    let i = (hue * 6.0).floor();
    let f = hue * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    match (i as i32).rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// One message: when, the address among `addresses`, and its arguments.
type Sent = (f64, usize, Vec<OscType>);

fn floats(values: &[f64]) -> Vec<OscType> {
    values.iter().map(|v| OscType::Float(*v as f32)).collect()
}

/// What `on` sends from `from` to before `to`, in time order.
fn traffic(on: &str, s: i32, from: f64, to: f64) -> Vec<Sent> {
    let mut out: Vec<Sent> = Vec::new();
    let has = |part: &str| on.split(' ').any(|p| p == part);
    // `send` at each `k / rate`, where it has something to say.
    let mut ticks = |rate: f64, send: &dyn Fn(i32, f64) -> Vec<(usize, Vec<OscType>)>| {
        let mut k = (from * rate - 1e-7).ceil();
        while k / rate < to - 1e-7 {
            let t = k / rate;
            out.extend(send(k as i32, t).into_iter().map(|(a, args)| (t, a, args)));
            k += 1.0;
        }
    };
    let hit = |note: i32, rest: &[f64]| {
        let mut args = vec![OscType::Int(note)];
        args.extend(floats(rest));
        args
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    if has("hits") {
        const KICKS: [&[u8; 16]; 4] = [
            b"x...x..x..x.x...",
            b"x..x..x.x...x.x.",
            b"x...x...x...x.xx",
            b"x.x...x...x.x...",
        ];
        ticks(8.0, &|k, _| {
            let (step, bar) = (k.rem_euclid(16), k.div_euclid(16));
            let pattern = KICKS[s.rem_euclid(4) as usize];
            let kicks = pattern[step as usize] == b'x' || (bar.rem_euclid(4) == 3 && step >= 13);
            let velocity = 0.55 + 0.45 * hash(k, s + 1);
            kicks
                .then(|| (0, hit(36, &[velocity])))
                .into_iter()
                .collect()
        });
    }
    // A hand on a control: `rate` messages a second but for a rest in each cycle.
    let rests = |t: f64, cycle: f64, from: f64, to: f64| (from..to).contains(&t.rem_euclid(cycle));
    if has("slider") {
        ticks(30.0, &|_, t| {
            if rests(t, 8.0, 5.0, 6.5) {
                return vec![];
            }
            let wave = 0.36 * (TAU * t / 4.0 + f64::from(s)).sin();
            let v = 0.5 + wave + 0.32 * (wander(t * 2.3, s + 11) - 0.5);
            vec![(1, floats(&[v.clamp(0.0, 1.0)]))]
        });
    }
    if has("xy") {
        ticks(30.0, &|_, t| {
            if rests(t, 10.0, 7.0, 8.2) {
                return vec![];
            }
            let x = (TAU * t / 3.0 + 2.0 * wander(t * 0.5, s + 21)).sin();
            let y = (TAU * t / 2.0 + 1.3 + 2.0 * wander(t * 0.4, s + 22)).sin();
            vec![(2, floats(&[0.5 + 0.4 * x, 0.5 + 0.4 * y]))]
        });
    }
    if has("colour") {
        ticks(15.0, &|_, t| {
            let base = hash((t / 4.0).floor() as i32, s + 31);
            let hue = (base + 0.05 * (TAU * t / 4.0).sin()).rem_euclid(1.0);
            let value = 0.55 + 0.2 * (1.0 + (TAU * t / 2.0).cos());
            vec![(3, floats(&hsv(hue, 0.9, value)))]
        });
    }
    if has("text") {
        const WORDS: [&str; 8] = [
            "intro", "verse", "lift", "drop", "break", "outro", "hold", "fill",
        ];
        // When in eight seconds, and which word.
        const SAYS: [(f64, i32); 7] = [
            (0.0, 0),
            (1.5, 0),
            (2.0, 1),
            (4.0, 2),
            (5.0, 2),
            (5.5, 2),
            (6.0, 3),
        ];
        ticks(2.0, &|_, t| {
            let (at, cycle) = (t.rem_euclid(8.0), t.div_euclid(8.0) as i32);
            let said = SAYS.iter().filter(|(when, _)| near(at, *when));
            said.map(|(_, word)| {
                let word = WORDS[(cycle * 3 + word + s).rem_euclid(8) as usize];
                (4, vec![OscType::String(word.into())])
            })
            .collect()
        });
        ticks(4.0, &|_, t| {
            let at = t.rem_euclid(4.0);
            if near(at, 1.0) || near(at, 3.0) {
                vec![(5, vec![OscType::Bool(true)])]
            } else if near(at, 2.5) || near(at, 3.25) {
                vec![(5, vec![OscType::Bool(false)])]
            } else {
                vec![]
            }
        });
    }
    if has("mix") {
        const SCALE: [i32; 8] = [45, 52, 57, 60, 64, 67, 69, 72];
        ticks(8.0, &|k, t| {
            let octave = (hash(k.div_euclid(4), s + 41) * 3.0) as i32;
            let degree = (k * 3 + k.div_euclid(8)).rem_euclid(8);
            let note = SCALE[degree as usize] + 12 * octave - 12;
            let hertz = 440.0 * 2f64.powf(f64::from(note - 69) / 12.0);
            let mut args = floats(&[hertz]);
            args.push(OscType::Int(note));
            args.extend(floats(&[
                0.25 + 0.7 * hash(k, s + 42),
                (TAU * t / 5.0).sin(),
            ]));
            vec![(6, args)]
        });
        ticks(8.0, &|k, _| {
            let hats = if k.rem_euclid(2) == 0 {
                hash(k, s + 7) < 0.92
            } else {
                hash(k, s + 8) < 0.4
            };
            let velocity = 0.3 + 0.4 * hash(k, s + 9);
            hats.then(|| (7, hit(42, &[velocity])))
                .into_iter()
                .collect()
        });
        ticks(10.0, &|_, t| {
            let step = (t.rem_euclid(4.0) / 4.0 * 16.0) as i32;
            vec![(8, vec![OscType::Int(step * 8)])]
        });
    }
    if has("flood") {
        ticks(240.0, &|k, t| {
            let p = k.rem_euclid(48);
            let g = f64::from(p % 2);
            let centre = [
                0.5 + 0.27 * (TAU * t / 7.0 + g * PI).sin(),
                0.5 + 0.24 * (TAU * t / 5.0 + g * 1.7).sin(),
            ];
            let r = 0.04 + 0.14 * hash(p, s + 51);
            let turn = (1.5 + 2.0 * hash(p, s + 52)) * if p % 2 == 1 { 1.0 } else { -1.0 };
            let angle = turn * t + TAU * hash(p, s + 53);
            let at = [
                (centre[0] + r * angle.cos()).clamp(0.0, 1.0),
                (centre[1] + r * 0.9 * angle.sin()).clamp(0.0, 1.0),
            ];
            vec![(9, hit(p, &at))]
        });
    }
    if has("pairs") {
        ticks(30.0, &|_, t| {
            if rests(t, 8.0, 2.0, 3.2) {
                return vec![];
            }
            let wave = 0.4 * (TAU * t / 6.0 + 1.0 + f64::from(s)).sin();
            let v = 0.45 + wave + 0.2 * (wander(t * 1.1, s + 61) - 0.5);
            vec![(10, floats(&[v.clamp(0.0, 1.0)]))]
        });
        ticks(30.0, &|_, t| {
            if rests(t, 10.0, 2.5, 4.0) {
                return vec![];
            }
            let x = 0.5 + 0.38 * (TAU * t / 5.0 + f64::from(s)).sin();
            let y = 0.5 + 0.38 * (TAU * t / 3.5 + 0.6).cos();
            vec![(11, floats(&[x, y]))]
        });
        ticks(15.0, &|_, t| {
            let base = hash(((t + 2.0) / 4.0).floor() as i32, s + 62);
            let hue = (base + 0.5 + 0.04 * (TAU * t / 3.0).sin()).rem_euclid(1.0);
            let value = 0.5 + 0.4 * (0.5 + 0.5 * (TAU * t / 4.0).sin());
            vec![(12, floats(&hsv(hue, 0.55, value)))]
        });
        ticks(20.0, &|_, t| {
            if rests(t, 9.0, 6.0, 7.5) {
                return vec![];
            }
            let low = 0.22 + 0.18 * (TAU * t / 6.0 + f64::from(s)).sin();
            let high = low + 0.15 + 0.3 * (0.5 + 0.5 * (TAU * t / 3.3).sin());
            vec![(13, floats(&[low.clamp(0.0, 1.0), high.clamp(0.0, 1.0)]))]
        });
    }
    if has("events") {
        ticks(8.0, &|k, t| {
            let (step, bar) = (k.rem_euclid(16), k.div_euclid(16));
            let mut hits = vec![];
            if step == 4 || step == 12 {
                let velocity = 0.5 + 0.5 * hash(k, s + 71);
                hits.push((14, hit(38, &[velocity, (TAU * t / 3.0).sin() * 0.8])));
            }
            if (step == 4 && bar.rem_euclid(2) == 1)
                || step == 10
                || (step == 15 && hash(k, s + 72) < 0.5)
            {
                hits.push((15, vec![]));
            }
            hits
        });
    }
    if has("dials") {
        for d in 0..4 {
            let n = f64::from(d);
            ticks(20.0, &|_, t| {
                let cycle = 7.0 + 2.0 * n;
                if (t + n * 1.7).rem_euclid(cycle) >= cycle - 2.2 {
                    return vec![];
                }
                let wave = (TAU * t / (3.0 + n * 1.3) + n + f64::from(s)).sin();
                let v = (0.5 + 0.45 * wave).clamp(0.0, 1.0);
                vec![(16 + d as usize, floats(&[v]))]
            });
        }
    }
    if has("stray") {
        // Every six seconds, from the fourth.
        ticks(0.5, &|k, _| {
            let strays = k.rem_euclid(3) == 2;
            strays
                .then(|| (1, floats(&[40_000.0])))
                .into_iter()
                .collect::<Vec<_>>()
        });
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out
}

// ---- the strip ----

/// `sent` as the engine hands it at `t`: the addresses sorted, sixteen of them and the rest folded,
/// and one mark for each of them and each 1/64 s, the newest.
fn meter(strip: TrackId, sent: &[Sent], t: f64, epoch: Instant) -> StripMeter {
    let all = addresses();
    let instant = |t: f64| epoch + Duration::from_secs_f64(t);
    let known = &sent[..sent.partition_point(|m| m.0 <= t)];
    let mut listed: Vec<usize> = (0..all.len())
        .filter(|a| sent.iter().any(|m| m.1 == *a))
        .collect();
    let folded = listed.split_off(listed.len().min(MAX_ADDRESSES));
    listed.sort_by_key(|a| all[*a].0);
    let band = |address: &str, own: &dyn Fn(usize) -> bool| {
        let last = known.iter().rev().find(|m| own(m.1));
        let lately = known.iter().rev().take_while(|m| m.0 > t - 1.0);
        Band {
            address: address.into(),
            kind: MessageKind::Parameter,
            count: 1,
            rate: lately.filter(|m| own(m.1)).count() as f32,
            last_send: instant(last.map_or(0.0, |m| m.0)),
            last_value: None,
            last_args: LastArgs::of(last.map_or(&[], |m| &m.2)),
            source: Source::Output(strip),
        }
    };
    let row = |a: usize| listed.iter().position(|l| *l == a).unwrap_or(listed.len());
    let window = known.partition_point(|m| m.0 <= t - crate::control::meter_score::WINDOW);
    let mut marks: Vec<Mark> = Vec::new();
    let mut slots: Vec<Option<(i64, usize)>> = vec![None; listed.len() + 1];
    for (at, a, args) in &known[window..] {
        let row = row(*a);
        let mark = Mark {
            at: instant(*at),
            row,
            kind: if matches!(all[*a].1, Kind::Hit { .. }) {
                MessageKind::Event
            } else {
                MessageKind::Parameter
            },
            numbers: Numbers::of(args),
        };
        let slot = (at * 64.0).floor() as i64;
        match slots[row] {
            Some((held, index)) if held == slot => marks[index] = mark,
            _ => {
                slots[row] = Some((slot, marks.len()));
                marks.push(mark);
            }
        }
    }
    marks.sort_by_key(|mark| mark.at);
    StripMeter {
        strip,
        events: 1,
        parameters: 1,
        recent: 0,
        recent_events: 0,
        last_send: None,
        dropped: 0,
        last_dropped: None,
        bands: listed
            .iter()
            .map(|a| band(all[*a].0, &|b| b == *a))
            .collect(),
        other: (!folded.is_empty()).then(|| band("", &|b| folded.contains(&b))),
        marks,
    }
}

/// What a strip that sends `on` draws at `SHOWN`, after the ticks that lead up to it.
fn drawn(on: &str, seed: i32) -> Score {
    let strip = TrackId(1);
    let sent = traffic(on, seed, SHOWN - LEAD - 2.0, SHOWN);
    if sent.is_empty() {
        return Score::default();
    }
    let kind = |band: &Band| {
        let of = |(name, _): &&(&str, Kind)| **name == *band.address;
        addresses()
            .iter()
            .find(of)
            .expect("an address of its own")
            .1
    };
    let epoch = Instant::now();
    let mut held = Strip::default();
    let ticks = (LEAD / TICK) as i32;
    for tick in (0..=ticks).rev() {
        let t = SHOWN - f64::from(tick) * TICK;
        let now = epoch + Duration::from_secs_f64(t);
        held = read(
            &meter(strip, &sent, t, epoch),
            &held,
            0,
            &kind,
            [epoch, now],
        );
    }
    held.score
}

/// What a strip's traffic looks like as Score: a stream is a slider and a colour, hits are a drum.
pub(crate) fn from_pattern(strip: TrackId, pattern: Option<Pattern>) -> Score {
    let seed = strip.0 as i32 % 1000;
    match pattern {
        None => Score::default(),
        Some(Pattern::Stream(_)) => drawn("slider colour hits", seed),
        Some(Pattern::Hits(_)) => drawn("hits", seed),
    }
}

/// Hold the scene on every strip: tracks, Outputs, then Main.
pub(crate) fn hold(app: &mut App, scene: &str) {
    let project = app.project();
    let strips: Vec<TrackId> = project
        .tracks
        .iter()
        .map(|track| track.id)
        .chain(project.outputs.iter().map(|output| output.id))
        .chain(std::iter::once(project.main.id))
        .collect();
    for (index, id) in strips.into_iter().enumerate() {
        let on = match scene {
            "set" => SET[index % SET.len()],
            scene => mix(scene),
        };
        let score = drawn(on, index as i32 % 8 + 1);
        app.meter_scores.hold(id, score);
    }
}
