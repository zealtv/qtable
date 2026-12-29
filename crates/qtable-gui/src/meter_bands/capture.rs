//! Unattended screenshots of Address bands: simulated addresses held on the strips and run
//! through the real ballistics (`Bands::hold`), without playing a set. Illustrative traffic, not
//! measured. `QTABLE_CAPTURE_METER_BANDS=<scene>` also makes the meters draw bands, without
//! touching the saved Settings choice.
//!
//! Scenes, each given to every strip:
//!
//! - `few`: four addresses, a cue, two parameters and a rare one that last sent a while ago.
//! - `kinds`: three events and three parameters side by side, so segmented and solid read against
//!   each other at several rates.
//! - `colours`: two colours, in front of a word, a level and a cue.
//! - `many`: 24 addresses, so sixteen bands and "other" (the engine's bound).
//! - `dense`: 16 addresses all sending, and "other" too, on Outputs, Main and Groups; tracks keep
//!   a few.
//!
//! The states captures (`QTABLE_CAPTURE_METER_STATES`) hold bands for each strip's traffic when
//! this variable is set to anything (`from_pattern`).
use super::Held;
use crate::app::App;
use crate::meter_flow::Pattern::{self, Hits, Stream};
use qtable_engine::model::{PickedColour, TrackId};
use qtable_engine::sent::MessageKind::{self, Event, Parameter};

/// The scene `QTABLE_CAPTURE_METER_BANDS` names, if the variable is set.
pub(crate) fn scene() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_METER_BANDS").ok()
}

fn held(address: &str, kind: MessageKind, pattern: Option<Pattern>, age: f32, other: bool) -> Held {
    Held {
        address: address.to_owned(),
        other,
        kind,
        pattern,
        age,
        sent: None,
    }
}

/// What a strip's traffic looks like as bands: a stream is a few parameters and a cue, hits are
/// events at that rate and half of it. None (a quiet strip) has no bands, as one that has sent
/// nothing has none.
pub(crate) fn from_pattern(pattern: Option<Pattern>) -> Vec<Held> {
    match pattern {
        None => Vec::new(),
        Some(Stream(rate)) => vec![
            held("/cue/go", Event, None, 3.0, false),
            held("/fader/1", Parameter, Some(Stream(rate)), 0.0, false),
            held("/fader/2", Parameter, Some(Stream(rate / 3.0)), 0.0, false),
            held("/scene/next", Event, Some(Hits(2.0)), 0.3, false),
        ],
        Some(Hits(rate)) => vec![
            held("/hit/kick", Event, Some(Hits(rate)), 0.3, false),
            held("/hit/snare", Event, Some(Hits(rate / 2.0)), 0.6, false),
            held("/level", Parameter, None, 5.0, false),
        ],
    }
}

/// Twenty-four addresses, sorted, with the kind each sends and traffic that varies from one to
/// the next: events as hits, parameters as streams, some quiet since a while.
fn addresses(salt: usize) -> Vec<Held> {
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
    let hits = [1.0, 3.0, 0.5, 6.0, 2.0];
    let streams = [8.0, 30.0, 100.0, 60.0, 15.0, 240.0];
    NAMES
        .iter()
        .enumerate()
        .map(|(n, (address, kind))| {
            let step = n + salt;
            match kind {
                Event if step % 7 == 3 => {
                    held(address, Event, None, 2.0 + (n % 4) as f32 * 3.0, false)
                }
                Event => held(
                    address,
                    Event,
                    Some(Hits(hits[step % hits.len()])),
                    0.3,
                    false,
                ),
                Parameter if step % 9 == 4 => held(address, Parameter, None, 6.0, false),
                Parameter => held(
                    address,
                    Parameter,
                    Some(Stream(streams[step % streams.len()])),
                    0.0,
                    false,
                ),
            }
        })
        .collect()
}

/// `count` of those addresses (the first, which sort first) and, if there are more, "other"
/// standing for the rest as the engine would fold them.
fn bounded(salt: usize, count: usize, all_moving: bool) -> Vec<Held> {
    let mut all = addresses(salt);
    if all_moving {
        for band in &mut all {
            band.pattern = match band.kind {
                Event => Some(Hits(4.0)),
                Parameter => Some(Stream(60.0 + (band.address.len() * 17 % 200) as f32)),
            };
            band.age = if band.kind == Event { 0.3 } else { 0.0 };
        }
    }
    let rest = all.split_off(count.min(all.len()));
    if !rest.is_empty() {
        all.push(held("", Parameter, Some(Stream(60.0)), 0.0, true));
    }
    all
}

fn scene_bands(scene: &str, index: usize, heavy: bool) -> Vec<Held> {
    match scene {
        "few" => vec![
            held("/cue/go", Event, Some(Hits(1.0)), 0.3, false),
            held("/fader/1", Parameter, Some(Stream(30.0)), 0.0, false),
            held("/hue", Parameter, Some(Stream(100.0)), 0.0, false),
            held("/rare/cue", Event, None, 3.0 + index as f32 % 3.0, false),
        ],
        "kinds" => vec![
            held("/a/hit", Event, Some(Hits(1.0)), 0.3, false),
            held("/b/hit", Event, Some(Hits(4.0)), 0.3, false),
            held("/c/hit", Event, Some(Stream(100.0)), 0.0, false),
            held("/d/level", Parameter, Some(Hits(1.0)), 0.3, false),
            held("/e/level", Parameter, Some(Stream(8.0)), 0.0, false),
            held("/f/level", Parameter, Some(Stream(100.0)), 0.0, false),
        ],
        "colours" => {
            let mut bands = vec![
                held("/wash/rgb", Parameter, Some(Stream(30.0)), 0.0, false),
                held("/key/rgb", Parameter, None, 6.0, false),
                held("/fader/1", Parameter, Some(Stream(100.0)), 0.0, false),
                held("/cue/go", Event, Some(Hits(1.0)), 0.3, false),
                held("/title", Event, None, 2.0, false),
            ];
            let hue = PickedColour::new((index * 47 % 360) as f64, 0.8, 1.0);
            bands[0].sent = Some(hue.rgb().map(|part| part as f32));
            bands[1].sent = Some([1.0, 0.42, 0.1]);
            bands
        }
        "many" => bounded(index, 16, false),
        "dense" if heavy => bounded(index, 16, true),
        _ => scene_bands("few", index, false),
    }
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
    for (index, (strip, heavy)) in strips.into_iter().enumerate() {
        app.meter_bands
            .hold(strip, scene_bands(scene, index, heavy));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_many_scene_holds_the_engine_s_bound_and_other() {
        let bands = scene_bands("many", 0, false);
        assert_eq!(bands.len(), qtable_engine::meter::MAX_ADDRESSES + 1);
        assert!(bands.last().is_some_and(|band| band.other));
        assert!(bands.iter().filter(|band| band.other).count() == 1);
    }

    #[test]
    fn the_scenes_list_addresses_sorted_as_the_engine_does() {
        for scene in ["few", "kinds", "many", "dense"] {
            let bands = scene_bands(scene, 1, true);
            let named: Vec<_> = bands
                .iter()
                .filter(|b| !b.other)
                .map(|b| &b.address)
                .collect();
            assert!(
                named.windows(2).all(|pair| pair[0] <= pair[1]),
                "{scene}: {named:?}"
            );
        }
    }

    #[test]
    fn a_quiet_strip_holds_no_bands_and_traffic_holds_some() {
        assert!(from_pattern(None).is_empty());
        assert!(!from_pattern(Some(Stream(40.0))).is_empty());
        assert!(!from_pattern(Some(Hits(3.0))).is_empty());
    }
}
