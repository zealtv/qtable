//! A preset that ships, played into a UDP socket of the test's own on 127.0.0.1, never at the port its
//! receiver listens on.
use std::time::Duration;

use qtable_engine::edit::{self, Preset, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::library;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;

const QUIET: Duration = Duration::from_millis(200);
const SOON: Duration = Duration::from_secs(3);

pub struct Rig {
    pub engine: Engine,
    receiver: TestReceiver,
    track: TrackId,
    device: DeviceId,
}

/// The preset `name` of the shipped `folder`, loaded onto an empty track of an engine at rest.
pub fn load(folder: &str, name: &str) -> Rig {
    let receiver = TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    for theirs in [11000, 7000] {
        assert_ne!(port, theirs, "a port Live or Resolume listens on");
    }
    let place = format!("library/Presets/Control Surface/{folder}/{name}.qpreset");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut preset: Preset = library::read(root.join(place)).unwrap();
    for output in &mut preset.outputs {
        output.output.destination.port = port;
    }
    let mut set = Project::default();
    edit::apply(&mut set, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    set.main.destination_mut().unwrap().port = port;
    let track = set.tracks[0].id;
    let mut engine = Engine::new(set).unwrap();
    let edit = ProjectEdit::LoadPreset {
        track,
        preset: Box::new(preset),
        at: None,
    };
    engine.execute(Command::Edit(edit)).unwrap();
    for output in &engine.project().outputs {
        let to = &output.output.as_ref().unwrap().destination;
        assert_eq!((to.host.as_str(), to.port), ("127.0.0.1", port));
    }
    let device = engine.project()[track].devices[0].id;
    Rig {
        engine,
        receiver,
        track,
        device,
    }
}

impl Rig {
    pub fn silent(&self, after: &str) {
        if let Ok(messages) = self.receiver.wait_for_messages(1, QUIET) {
            panic!("{after} sent {:?}", messages[0].1);
        }
    }

    pub fn set(&mut self, key: &str, field: &str, value: f64) {
        let edit = ProjectEdit::SetParameter {
            target: ParameterRef {
                track: self.track,
                device: DeviceRef::Chain(self.device),
                key: ParameterKey(key.into()),
            },
            values: vec![(FieldKey(field.into()), value)],
        };
        self.engine.execute(Command::Edit(edit)).unwrap();
    }

    /// Move the variable `name`, which sends nothing by itself.
    pub fn aim(&mut self, name: &str, value: f64) {
        let view = self.engine.project().surface_view(self.device).unwrap();
        let key = view.instance.variable_named(name).unwrap().field_key();
        self.set(TARGET_PATH, &key.0, value);
        self.silent(&format!("moving {name}"));
    }

    pub fn press(&mut self, key: &str) {
        let (track, device) = (self.track, self.device);
        let event = EventRef {
            device,
            key: EntryKey(key.into()),
        };
        let fire = Command::FireEvent { track, event };
        self.engine.execute(fire).unwrap();
    }

    /// The one message that `entry` sent.
    pub fn hears(&self, entry: &str, address: &str, arguments: &[OscType]) {
        let got = self.receiver.wait_for_messages(1, SOON);
        let got = got.unwrap_or_else(|error| panic!("{entry}: {error:?}"));
        assert_eq!(got.len(), 1, "{entry}");
        let message = &got[0].1;
        assert_eq!(message.addr, address, "{entry}");
        assert_eq!(message.args, arguments, "{entry}");
        self.silent(&format!("{entry}, after its message,"));
    }

    /// Every entry the preset holds, events first.
    pub fn entries(&self) -> Vec<String> {
        let view = self.engine.project().surface_view(self.device).unwrap();
        let events = view.events().iter().map(|e| e.key.0.clone());
        let parameters = view.parameters().iter().map(|p| p.key.0.clone());
        events.chain(parameters).collect()
    }

    /// Nothing from the load, from Play, or from Play again.
    pub fn stays_quiet(&mut self) {
        self.silent("the load");
        self.engine.execute(Command::Play).unwrap();
        self.silent("Play");
        self.engine.execute(Command::Stop).unwrap();
        self.engine.execute(Command::Play).unwrap();
        self.silent("a second Play");
    }
}

/// An event's key, address, and arguments.
pub type Press<'a> = (&'static str, &'a str, Vec<OscType>);
/// A parameter's key, the argument moved and where to, its address, and the arguments it sends.
pub type Move<'a> = (&'static str, &'static str, f64, &'a str, Vec<OscType>);

/// Plays every entry the preset has, each at `under` and its address.
pub fn plays(rig: &mut Rig, under: &str, presses: &[Press<'_>], moves: &[Move<'_>]) {
    let named: Vec<&str> = (presses.iter().map(|p| p.0))
        .chain(moves.iter().map(|m| m.0))
        .collect();
    assert_eq!(named, rig.entries(), "every entry, and no other");
    for (key, address, arguments) in presses {
        rig.press(key);
        rig.hears(key, &format!("{under}{address}"), arguments);
    }
    for (key, field, value, address, arguments) in moves {
        rig.set(key, field, *value);
        rig.hears(key, &format!("{under}{address}"), arguments);
    }
}
