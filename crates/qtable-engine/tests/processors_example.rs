//! The example set of Delivery and Remap: every output names only this computer, and each scene, played
//! through once, sends what its line in the notes says.
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::collections::BTreeSet;
use std::time::Duration;

/// What arrived at one address, in order: seconds after the first message, and the numbers.
type Heard = Vec<(f64, Vec<OscType>)>;

fn set() -> (String, Project) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/processors.qtable");
    let notes = std::fs::read_to_string(&path).unwrap();
    (notes, qtable_engine::file::load(&path).unwrap())
}

/// One scene, heard for so many beats at twice the set's tempo.
struct Scene {
    engine: Engine,
    receiver: TestReceiver,
    all: Vec<(f64, String, Vec<OscType>)>,
}

impl Scene {
    fn play(name: &str, beats: u64) -> Self {
        let receiver = TestReceiver::bind().unwrap();
        let (_, mut project) = set();
        project.tempo = Tempo::new(240.0).unwrap();
        project.main.destination_mut().unwrap().port = receiver.addr().port();
        let scene = project.scenes.iter().find(|s| s.name == name);
        let scene = scene.unwrap_or_else(|| panic!("no scene {name:?}")).id;
        let mut engine = Engine::new(project).unwrap();
        engine.execute(Command::LaunchScene { scene }).unwrap();
        let mut played = Self {
            engine,
            receiver,
            all: vec![],
        };
        std::thread::sleep(Duration::from_millis(beats * 250 + 100));
        played.listen();
        played
    }

    fn listen(&mut self) {
        let mut first = None;
        let wait = Duration::from_millis(60);
        // Level goes on once a second for as long as the transport runs: no gap ever ends this.
        let until = std::time::Instant::now() + Duration::from_millis(300);
        while std::time::Instant::now() < until {
            let Ok(more) = self.receiver.wait_for_messages(1, wait) else {
                continue;
            };
            for (at, message) in more {
                let first = *first.get_or_insert(at);
                let seconds = at.duration_since(first).as_secs_f64();
                self.all.push((seconds, message.addr, message.args));
            }
        }
    }

    /// The addresses heard, without `/over/level`, whose Surface sends in every scene.
    fn addresses(&self) -> BTreeSet<&str> {
        let all = self.all.iter().map(|(_, address, _)| &**address);
        all.filter(|address| *address != "/over/level").collect()
    }

    fn at(&self, address: &str) -> Heard {
        let of = self.all.iter().filter(|(_, a, _)| a == address);
        of.map(|(at, _, args)| (*at, args.clone())).collect()
    }
}

fn ints(heard: &Heard) -> Vec<Vec<i32>> {
    let int = |arg: &OscType| arg.clone().int().expect("a whole number");
    let all = heard.iter().map(|(_, args)| args.iter().map(int).collect());
    all.collect()
}

fn floats(heard: &Heard) -> Vec<f32> {
    let one = |(_, args): &(f64, Vec<OscType>)| args[0].clone().float().expect("a float");
    heard.iter().map(one).collect()
}

#[test]
fn it_sends_only_to_this_computer_and_has_a_note_on_each_scene() {
    let (notes, project) = set();
    project.validate().unwrap();
    for output in project.outputs.iter().chain([&project.main]) {
        let destination = output.destination().unwrap();
        assert_eq!((&*destination.host, destination.port), ("127.0.0.1", 9000));
    }
    for scene in &project.scenes {
        let line = format!("//   {} ", scene.name);
        assert!(notes.contains(&line), "no note on {:?}", scene.name);
    }
}

#[test]
fn a_pad_leaves_as_pixels_counted_from_the_top() {
    let scene = Scene::play("Pixels", 8);
    assert_eq!(scene.addresses(), ["/pad/xy"].into());
    let places = ints(&scene.at("/pad/xy"));
    // The circle runs from 0.125 to 0.875 of the pad.
    for wanted in [[1680, 540], [960, 135], [240, 540], [960, 945]] {
        let close =
            |at: &Vec<i32>| at[0].abs_diff(wanted[0]) < 60 && at[1].abs_diff(wanted[1]) < 40;
        assert!(places.iter().any(close), "never near {wanted:?}");
    }
}

#[test]
fn one_surface_plays_four_addresses_in_turn() {
    let scene = Scene::play("Send As", 8);
    let wanted =
        ["/0", "/1", "/2", "/3"].map(|n| ["/gain", "/tilt"].map(|under| format!("{n}{under}")));
    let wanted = wanted.as_flattened().iter().map(|a| &**a);
    assert_eq!(scene.addresses(), wanted.collect());
}

#[test]
fn two_rows_leave_at_addresses_of_their_own() {
    let scene = Scene::play("Addresses", 8);
    assert_eq!(scene.addresses(), ["/layer/pos/x", "/layer/pos/y"].into());
    for (address, least, most) in [("/layer/pos/x", 240, 1680), ("/layer/pos/y", 135, 945)] {
        let numbers = ints(&scene.at(address));
        assert!(
            numbers.iter().all(|n| n.len() == 1),
            "{address} {numbers:?}"
        );
        let numbers = numbers.concat();
        let ends = [
            *numbers.iter().min().unwrap(),
            *numbers.iter().max().unwrap(),
        ];
        assert!(
            ends[0].abs_diff(least) < 60 && ends[1].abs_diff(most) < 60,
            "{address} {ends:?}"
        );
    }
}

#[test]
fn a_lane_opens_the_range_and_closes_it() {
    let scene = Scene::play("Out End", 16);
    assert_eq!(scene.addresses(), ["/swell/size"].into());
    let heard = scene.at("/swell/size");
    let most = |from: f64, to: f64| {
        let within = heard.iter().filter(|(at, _)| (from..to).contains(at));
        let within: Heard = within.cloned().collect();
        floats(&within).into_iter().fold(0.0, f32::max)
    };
    let (early, middle, late) = (most(0.0, 0.5), most(1.5, 2.5), most(3.5, 4.0));
    assert!(early < 35.0 && late < 35.0, "{early} {late}");
    assert!((75.0..=100.0).contains(&middle), "{middle}");
}

#[test]
fn a_remap_on_a_group_takes_both_its_tracks() {
    let scene = Scene::play("A group", 8);
    assert_eq!(scene.addresses(), ["/hand/left", "/hand/right"].into());
    for address in ["/hand/left", "/hand/right"] {
        let numbers = ints(&scene.at(address)).concat();
        assert!(numbers.iter().all(|n| (0..=127).contains(n)));
        assert!(numbers.iter().any(|n| *n > 110) && numbers.iter().any(|n| *n < 15));
    }
}

#[test]
fn a_value_said_over_and_over_leaves_when_it_changes_and_once_a_second() {
    let scene = Scene::play("Repeats", 16);
    let heard = floats(&scene.at("/over/level"));
    let mut steps = heard.clone();
    steps.dedup();
    let from = steps.iter().position(|v| *v == 0.25).unwrap();
    assert_eq!(steps[from..][..4], [0.25, 0.75, 0.5, 1.0]);
    // Some 130 frames went by.
    assert!(heard.len() < 16, "{heard:?}");
}

/// Particles says every point again for as long as one of them changes.
#[test]
fn only_the_point_that_changes_goes_on() {
    let scene = Scene::play("Points", 16);
    assert_eq!(scene.addresses(), ["/pt", "/pt/clear"].into());
    let heard = scene.at("/pt");
    // Once all have grown, which takes a second: the eight stand, and the ninth comes and goes.
    let later = heard.iter().filter(|(at, _)| *at > 1.5);
    let mut said = [0; 9];
    for (_, args) in later {
        said[args[0].clone().int().unwrap() as usize] += 1;
    }
    let (ninth, stand) = said.split_last().unwrap();
    assert!(*ninth > 25, "{said:?}");
    // A repeat a second, three times each, as Resend is on.
    assert!(stand.iter().all(|n| (1..=9).contains(n)), "{said:?}");
}

#[test]
fn a_key_says_the_whole_look_again() {
    let mut scene = Scene::play("Send All", 4);
    let look = [
        "/look/back",
        "/look/fill",
        "/look/haze",
        "/look/house",
        "/look/key",
    ];
    assert_eq!(scene.addresses(), look.into());
    let before = look.map(|address| floats(&scene.at(address)));
    let values = [0.6, 0.35, 0.2, 0.0, 0.8];
    assert_eq!(
        before.each_ref().map(|heard| *heard.last().unwrap()),
        values
    );
    let project = scene.engine.project();
    let [mapping] = &project.mappings[..] else {
        panic!("one mapping: {:?}", project.mappings);
    };
    assert_eq!(
        mapping.source,
        Source::Key(KeySource {
            key: KeyName("a".into())
        })
    );
    let ControlRef::SendAll { device, .. } = mapping.control else {
        panic!("{:?}", mapping.control);
    };
    scene.all.clear();
    scene.engine.execute(Command::SendAll { device }).unwrap();
    scene.listen();
    assert_eq!(
        look.map(|address| floats(&scene.at(address))),
        values.map(|v| vec![v])
    );
}
