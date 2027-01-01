//! The example set of the LFO: every output names only this computer, and each track sends what its line in the
//! notes says while its controls keep the values they are stored with.
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// What arrived at one address, in order: seconds after the first message, and the numbers.
type Heard = Vec<(f64, Vec<f32>)>;

fn set() -> (String, Project) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/modulators.qtable");
    let notes = std::fs::read_to_string(&path).unwrap();
    (notes, qtable_engine::file::load(&path).unwrap())
}

#[test]
fn it_sends_only_to_this_computer_and_has_a_note_on_each_track() {
    let (notes, project) = set();
    project.validate().unwrap();
    for output in project.outputs.iter().chain([&project.main]) {
        let destination = output.destination().unwrap();
        assert_eq!((&*destination.host, destination.port), ("127.0.0.1", 9000));
    }
    for track in project.tracks.iter() {
        let line = format!("//   {} ", track.name);
        assert!(notes.contains(&line), "no note on {:?}", track.name);
    }
}

/// Everything heard in four seconds from the scene's launch, at twice the set's tempo: 16 beats.
#[test]
fn each_track_moves_as_its_note_says() {
    let receiver = TestReceiver::bind().unwrap();
    let (_, mut project) = set();
    project.tempo = Tempo::new(240.0).unwrap();
    for output in project.outputs.iter_mut() {
        output.destination_mut().unwrap().port = receiver.addr().port();
    }
    let stored = project.tracks.clone();
    let scene = project.scenes[0].id;
    let mut engine = Engine::new(project).unwrap();
    engine.execute(Command::LaunchScene { scene }).unwrap();
    std::thread::sleep(Duration::from_millis(4000));
    let mut all: BTreeMap<String, Heard> = BTreeMap::new();
    let mut first = None;
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        let Ok(more) = receiver.wait_for_messages(1, Duration::from_millis(60)) else {
            continue;
        };
        for (at, message) in more {
            let seconds = at.duration_since(*first.get_or_insert(at)).as_secs_f64();
            if seconds > 4.0 {
                continue;
            }
            let numbers = message.args.into_iter().map(|arg| arg.float().unwrap());
            let heard = all.entry(message.addr).or_default();
            heard.push((seconds, numbers.collect()));
        }
    }
    assert_eq!(
        engine.project().tracks,
        stored,
        "the controls keep their values"
    );

    // The least and the most of the first number at an address.
    let ends = |heard: &[(f64, Vec<f32>)]| {
        let first = heard.iter().map(|(_, numbers)| numbers[0]);
        [
            first.clone().fold(f32::MAX, f32::min),
            first.fold(f32::MIN, f32::max),
        ]
    };
    let near = |address: &str, wanted: [f32; 2], by: f32| {
        let held = ends(&all[address]);
        let mut both = held.iter().zip(wanted);
        let close = both.all(|(is, wanted)| (is - wanted).abs() < by);
        assert!(close, "{address}: {held:?}, not {wanted:?}");
    };
    near("/swell/dimmer", [0.25, 0.75], 0.03);
    near("/flash/level", [0.1, 0.9], 0.1);
    let lamps = [0.3, 0.4, 0.5, 0.6, 0.7, 0.6, 0.5, 0.4];
    for (lamp, value) in lamps.into_iter().enumerate() {
        let address = format!("/lamps/{}", lamp + 1);
        near(&address, [value - 0.2, value + 0.2], 0.04);
    }
    // Less than half of a turn that takes ten seconds: up, and part of the way back.
    near("/drift/pan", [0.0, 90.0], 6.0);
    // The pad goes round: as far from the middle all the way.
    let circle = &all["/circle/place"];
    near("/circle/place", [0.15, 0.85], 0.03);
    for (at, place) in circle {
        let far = (place[0] - 0.5).hypot(place[1] - 0.5);
        assert!((far - 0.35).abs() < 0.03, "{far} from the middle at {at}");
    }
    // The lane's first beat, and the last before it starts again at two seconds.
    let grown = |from: f64, to: f64| {
        let heard = all["/grow/size"].iter();
        let heard: Vec<_> = heard
            .filter(|(at, _)| (from..to).contains(at))
            .cloned()
            .collect();
        let [least, most] = ends(&heard);
        most - least
    };
    let (small, large) = (grown(0.0, 0.25), grown(1.7, 1.95));
    assert!(small < 0.15 && large > 0.6, "{small} to {large}");
}
