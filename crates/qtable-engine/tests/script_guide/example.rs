//! `examples/scripts.qtable`: rows, one idea to a scene, each on a track of its own. The set is made here, by the
//! edits the app makes, and from the scripts that ship. Run with `QTABLE_BLESS=1` to write it again.
use super::shipped::text as shipped;
use super::*;
use qtable_engine::edit::{self, EnvelopeEdit, LaneEdit, ProjectEdit};
use qtable_engine::model::*;
use std::path::PathBuf;

mod played;

const LANES: &str = "\
-- The kick and the curve are lanes: see the Events and Envelopes tabs.
-- Each hat sends what the curve has made of tone.
control tone 0.5

xxxx xxxx xxxx xxxx   /hat {surface.tone}
";

const LFO: &str = "\
-- The first row sets cutoff once a bar; an LFO moves it round that.
-- The second sends where it stands, eight times a bar.
control cutoff 0.5

0.3 0.7 0.5 0.6   in 16   surface.cutoff = hit.value
xxxxxxxx   in 4   /filter {surface.cutoff}
";

/// Each scene: its name, its script, and what the set's notes say of it.
fn scenes() -> [(&'static str, String, &'static str); 10] {
    [
        (
            "Beat",
            shipped("Beat with a Fill"),
            "kick, snare and a swung hat; the fourth bar is the fill",
        ),
        (
            "Melody",
            shipped("Melody"),
            "two bars of notes, some held and one rest",
        ),
        (
            "Chords",
            shipped("Chords and Bass"),
            "four chords, and a bass whose numbers count from each",
        ),
        (
            "Five Seven",
            shipped("Five Against Seven"),
            "five hits against seven in every bar",
        ),
        (
            "Voicings",
            shipped("Moving Chords"),
            "four chords spelled out by the steps between their notes",
        ),
        (
            "Busy",
            shipped("Busy Hats"),
            "turn busy on the track's Surface: it is how many of the hats play",
        ),
        (
            "Sweep",
            shipped("Filter Sweep"),
            "a repeated note, and a curve over four bars",
        ),
        (
            "Build",
            shipped("Build-up"),
            "the first row moves busy, and the hats fill in over four bars",
        ),
        (
            "Lanes",
            LANES.to_owned(),
            "the kick is a message lane and tone has an envelope; the hats are a row that reads tone",
        ),
        (
            "LFO",
            LFO.to_owned(),
            "a row sets cutoff once a bar, and an LFO moves it round that",
        ),
    ]
}

fn notes() -> String {
    let mut notes = "\
// Rows, the script a clip can hold, one idea to a scene, each on a track of its own. Everything goes to 127.0.0.1,
// port 9000. Launch a scene, then double-click its clip: its Script tab opens, and the text lights as it plays. In
// Lanes, whose clip holds lanes too, choose the tab.
// docs/scripts.md says more. Scenes:
"
    .to_owned();
    for (name, _, says) in scenes() {
        notes += &format!("//   {name:<10}  {says}\n");
    }
    notes
}

fn made() -> Project {
    let mut set = Project::default();
    let mut edit = |edit| {
        let what = format!("{edit:?}");
        edit::apply(&mut set, edit).unwrap_or_else(|why| panic!("{what}: {why}"));
        set.clone()
    };
    let main = Project::default().main.id;
    let here = Track::new_output(TrackId(1), "", "127.0.0.1", 9000)
        .output
        .clone();
    edit(ProjectEdit::SetDestination {
        output: main,
        destination: here,
    });
    for (at, (name, ..)) in scenes().into_iter().enumerate() {
        let name = name.to_owned();
        edit(ProjectEdit::AddScene { at, name });
    }
    for (slot, (name, script, _)) in scenes().into_iter().enumerate() {
        let name = name.to_owned();
        let set = edit(ProjectEdit::AddTrack { name: name.clone() });
        let track = set.tracks.last().unwrap().id;
        let program = read(&script).unwrap_or_else(|mistakes| panic!("{name}: {mistakes:?}"));
        if !program.controls().is_empty() {
            let controls = program.controls().to_vec();
            edit(ProjectEdit::AddControls { track, controls });
        }
        let set = edit(ProjectEdit::CreateScriptClip {
            track,
            slot,
            name: name.clone(),
            script,
        });
        let control = |key: &str| {
            let on = set.track(track).unwrap();
            let surface = on.surfaces(&set.definitions).next().unwrap();
            let parameter = surface.parameter(&ParameterKey(key.into())).unwrap();
            ArgumentRef {
                device: DeviceRef::Chain(surface.id()),
                parameter: ParameterKey(key.into()),
                field: parameter.fields[0].key.clone(),
            }
        };
        match &*name {
            "Lanes" => {
                let kick = LaneEdit::AddMessage("/kick 1".into());
                let set = edit(ProjectEdit::EditLane {
                    track,
                    slot,
                    edit: kick,
                });
                let lanes = &set.clip(track, slot).unwrap().lanes;
                let Some(Lane::Message(lane)) = lanes.last() else {
                    panic!("no message lane: {lanes:?}");
                };
                for beat in 0..4 {
                    let event = Event {
                        position: BeatTime(beat * BEAT),
                        definition: HitRef::Message(lane.key.clone()),
                        arguments: vec![],
                        variables: Default::default(),
                        chance: Default::default(),
                    };
                    edit(ProjectEdit::AddEvent {
                        track,
                        slot,
                        event,
                        carried: None,
                    });
                }
                let target = control("tone");
                let points = [(0, 0.1), (3, 0.9), (4, 0.1)].map(|(beat, value)| Breakpoint {
                    time: BeatTime(beat * BEAT),
                    value,
                    curve: 0.0,
                    rest: vec![],
                    way: Way::Plain,
                });
                let add = EnvelopeEdit::Add {
                    target: target.clone(),
                };
                let points = EnvelopeEdit::SetPoints {
                    target,
                    points: points.into(),
                };
                for lane in [add, points] {
                    edit(ProjectEdit::EditEnvelope {
                        track,
                        slot,
                        edit: lane,
                    });
                }
            }
            "LFO" => {
                edit(ProjectEdit::AddModulator {
                    target: control("cutoff").on(track),
                    kind: NewDevice::Lfo,
                });
            }
            _ => {}
        }
    }
    set.validate().unwrap();
    set
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/scripts.qtable")
}

/// The set that ships is the one made above, notes and all, so it holds the scripts as they ship.
#[test]
fn the_set_is_the_one_made_here() {
    let scratch = std::env::temp_dir().join(format!("qtable-scripts-set-{}", std::process::id()));
    qtable_engine::file::save(&scratch, &made()).unwrap();
    let body = std::fs::read_to_string(&scratch).unwrap();
    std::fs::remove_file(&scratch).unwrap();
    let text = notes() + &body;
    if std::env::var_os("QTABLE_BLESS").is_some() {
        std::fs::write(path(), &text).unwrap();
    }
    let kept = std::fs::read_to_string(path()).unwrap();
    assert!(
        kept == text,
        "examples/scripts.qtable isn't what its test makes: run with QTABLE_BLESS=1"
    );
}

#[test]
fn it_sends_only_to_this_computer() {
    let set = qtable_engine::file::load(path()).unwrap();
    set.validate().unwrap();
    let all: Vec<_> = set.configured_destinations().collect();
    assert_eq!(all.len(), 1);
    let main = set.main.destination().unwrap();
    assert_eq!((&*main.host, main.port), ("127.0.0.1", 9000));
}
