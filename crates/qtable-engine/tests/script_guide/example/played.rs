//! What the set's scenes send, played by the real engine to a test's own receiver. They judge arrivals by the wall
//! clock, and the engine drops a message more than 50 ms late, so `.config/nextest.toml` has this module in the timing
//! group, by its name.
use super::*;
use qtable_engine::engine::{Command, Engine};
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

/// What one scene sends in `beats` beats, as `played` gives it.
fn heard(name: &str, beats: u32) -> Vec<(f64, String, f64)> {
    played(qtable_engine::file::load(path()).unwrap(), name, beats)
}

/// What the scene `name` of `set` sends in `beats` beats, at 240 BPM: beats after the first message, its address and
/// its first number.
fn played(mut set: Project, name: &str, beats: u32) -> Vec<(f64, String, f64)> {
    let receiver = TestReceiver::bind().unwrap();
    set.tempo = Tempo::new(240.0).unwrap();
    set.main.destination_mut().unwrap().port = receiver.addr().port();
    let scene = set
        .scenes
        .iter()
        .find(|scene| scene.name == name)
        .unwrap()
        .id;
    let mut engine = Engine::new(set).unwrap();
    engine.execute(Command::LaunchScene { scene }).unwrap();
    let until = Instant::now() + Duration::from_millis(u64::from(beats) * 250 + 400);
    let (mut all, mut first) = (Vec::new(), None);
    while Instant::now() < until {
        let Ok(more) = receiver.wait_for_messages(1, Duration::from_millis(50)) else {
            continue;
        };
        for (at, message) in more {
            let beat = at.duration_since(*first.get_or_insert(at)).as_secs_f64() * 4.0;
            let number = match message.args[0] {
                OscType::Int(value) => f64::from(value),
                OscType::Float(value) => f64::from(value),
                ref other => panic!("{} {other:?}", message.addr),
            };
            if beat < f64::from(beats) - 0.1 {
                all.push((beat, message.addr, number));
            }
        }
    }
    all
}

fn numbers(heard: &[(f64, String, f64)], address: &str) -> Vec<f64> {
    let of = heard.iter().filter(|(_, at, _)| at == address);
    of.map(|(.., number)| *number).collect()
}

fn addresses(heard: &[(f64, String, f64)]) -> Vec<&str> {
    let mut all: Vec<_> = heard.iter().map(|(_, at, _)| &**at).collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[test]
fn the_beat_has_its_fill() {
    let all = heard("Beat", 16);
    assert_eq!(addresses(&all), ["/hat", "/kick", "/snare"]);
    let snares = all.iter().filter(|(_, at, _)| at == "/snare");
    let last = snares.clone().filter(|(beat, ..)| *beat > 11.9).count();
    assert_eq!(
        (numbers(&all, "/kick").len(), snares.count(), last),
        (16, 12, 6)
    );
}

#[test]
fn the_notes_are_the_scripts() {
    let melody = heard("Melody", 8);
    let wanted = [62., 65., 69., 67., 65., 64., 62., 60., 64., 62.];
    assert_eq!(addresses(&melody), ["/note"]);
    assert_eq!(numbers(&melody, "/note"), wanted);
    let chords = heard("Voicings", 8);
    assert_eq!(addresses(&chords), ["/chord"]);
    assert_eq!(
        numbers(&chords, "/chord"),
        [60., 67., 72., 76., 65., 69., 72., 77.]
    );
}

#[test]
fn the_bass_counts_from_each_chord() {
    let all = heard("Chords", 8);
    assert_eq!(addresses(&all), ["/bass", "/chord"]);
    assert_eq!(numbers(&all, "/bass"), [38., 38., 45., 46., 46., 53.]);
    assert_eq!(numbers(&all, "/chord"), [62., 65., 69., 72., 70., 74., 77.]);
}

#[test]
fn five_goes_against_seven() {
    let all = heard("Five Seven", 8);
    assert_eq!(addresses(&all), ["/bell", "/wood"]);
    assert_eq!(
        (numbers(&all, "/wood").len(), numbers(&all, "/bell").len()),
        (10, 14)
    );
}

#[test]
fn busy_is_how_many_of_the_hats_play() {
    let all = heard("Busy", 16);
    assert_eq!(addresses(&all), ["/hat", "/kick"]);
    let hats = numbers(&all, "/hat").len();
    assert!((30..60).contains(&hats), "{hats} of 64");
}

#[test]
fn the_sweep_opens_over_three_bars() {
    let all = heard("Sweep", 16);
    assert_eq!(addresses(&all), ["/filter", "/note"]);
    let filter = numbers(&all, "/filter");
    assert!(filter.len() > 60, "{}", filter.len());
    let near = |beat: f64| {
        let of = all.iter().filter(|(_, at, _)| at == "/filter");
        let by = |(at, ..): &&(f64, String, f64)| (at - beat).abs();
        of.min_by(|a, b| by(a).total_cmp(&by(b))).unwrap().2
    };
    for (beat, value) in [(0.0, 0.2), (6.0, 0.55), (11.9, 0.9), (14.0, 0.55)] {
        assert!(
            (near(beat) - value).abs() < 0.08,
            "{} at {beat}",
            near(beat)
        );
    }
}

#[test]
fn the_build_fills_in() {
    let all = heard("Build", 16);
    assert_eq!(addresses(&all), ["/hat", "/kick"]);
    let hats = |from: f64, to: f64| {
        let of = all.iter().filter(|(_, at, _)| at == "/hat");
        of.filter(|(beat, ..)| (from..to).contains(beat)).count()
    };
    let (first, last) = (hats(0.0, 3.9), hats(11.9, 15.9));
    // Each launch draws its own chances: some 3 of 16 are likely at first and 14 at last, and these bounds fail
    // about once in 20,000 runs.
    assert!(first <= 10 && last >= 8, "{first}, then {last}, of 16");
}

#[test]
fn lanes_play_beside_rows() {
    let all = heard("Lanes", 4);
    assert_eq!(addresses(&all), ["/hat", "/kick"]);
    assert_eq!(numbers(&all, "/kick").len(), 4);
    let hats = numbers(&all, "/hat");
    assert_eq!(hats.len(), 16);
    // Up over three beats, as the envelope goes, and down in the last.
    assert!(
        hats[..13].is_sorted() && hats[0] < 0.15 && hats[12] > 0.85,
        "{hats:?}"
    );
    assert!(hats[15] < hats[13], "{hats:?}");
}

#[test]
fn an_lfo_moves_what_a_row_sets() {
    let all = heard("LFO", 16);
    assert_eq!(addresses(&all), ["/filter"]);
    let bars: Vec<Vec<f64>> = (0..4)
        .map(|bar| {
            let bar = f64::from(bar) * 4.0;
            let of = all
                .iter()
                .filter(|(at, ..)| (bar - 0.1..bar + 3.9).contains(at));
            of.map(|(.., value)| *value).collect()
        })
        .collect();
    for (bar, set) in bars.iter().zip([0.3, 0.7, 0.5, 0.6]) {
        assert_eq!(bar.len(), 8);
        let middle = bar.iter().sum::<f64>() / 8.0;
        let most = bar.iter().copied().fold(0.0, f64::max);
        let least = bar.iter().copied().fold(1.0, f64::min);
        assert!(
            (middle - set).abs() < 0.08,
            "round {middle}, not {set}: {bar:?}"
        );
        assert!(most - least > 0.3, "{bar:?}");
    }
}

/// The guide's count: a row sends what the rows above it set on its beat, and the value from before those below.
#[test]
fn a_row_sends_what_the_rows_above_it_set() {
    let script = crate::guide::example("x   in 1   surface.count += 1");
    let mut set = Project::default();
    let mut edit = |edit| edit::apply(&mut set, edit).unwrap();
    let here = Track::new_output(TrackId(1), "", "127.0.0.1", 9000)
        .output
        .clone();
    edit(ProjectEdit::SetDestination {
        output: Project::default().main.id,
        destination: here,
    });
    let name = "Count".to_owned();
    edit(ProjectEdit::AddScene {
        at: 0,
        name: name.clone(),
    });
    edit(ProjectEdit::AddTrack { name: name.clone() });
    let track = TrackId(1);
    let controls = read(&script).unwrap().controls().to_vec();
    edit(ProjectEdit::AddControls { track, controls });
    edit(ProjectEdit::CreateScriptClip {
        track,
        slot: 0,
        name: name.clone(),
        script,
    });
    let all = played(set, &name, 4);
    assert_eq!(numbers(&all, "/before"), [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(numbers(&all, "/after"), [1.0, 2.0, 3.0, 4.0]);
}
