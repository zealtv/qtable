//! A controller on a handle of a colour: it plays the colour as a hand on that part does.
use super::*;
use crate::{Endpoint, takeover};
use qtable_engine::engine::Engine;
use qtable_engine::scheduler::{AutomationState, AutomationValue};
use std::time::Instant;

fn field(key: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(5)),
            key: ParameterKey("glow".into()),
        },
        field: FieldKey(key.into()),
    }
}

/// Which arguments the colour takes, and as what.
#[derive(Clone, Copy)]
enum Form {
    Rgb,
    Bytes,
    Hsv,
    Rgba,
}

/// A Surface with the colour `glow` on `r`, `g`, `b` (and `a`), holding `numbers`, and no mapping yet.
fn lamp(form: Form, numbers: &[f64]) -> Project {
    let mut definitions = Definitions::default();
    let mut device = NewDevice::Surface.build(DeviceId(5), &mut definitions);
    let model = match form {
        Form::Hsv => ColourModel::Hsv,
        _ => ColourModel::Rgb,
    };
    let control = ColourControl {
        model,
        ..ColourControl::new(ColourSize::Swatch)
    };
    let (kind, top) = match form {
        Form::Bytes => (FieldType::Int, 255.0),
        _ => (FieldType::Float, 1.0),
    };
    let mut fields: Vec<_> = ["r", "g", "b", "a"][..numbers.len()]
        .iter()
        .map(|key| FieldDef {
            range: Some([0.0, top]),
            ..FieldDef::new(FieldKey((*key).into()), kind, true)
        })
        .collect();
    fields[0].joint = Some(JointControl::new(JointKind::Colour(control), numbers.len()));
    let surface = definitions
        .get_mut(device.definition_id().unwrap())
        .unwrap();
    surface.parameters.push(ParameterDef {
        key: EntryKey("glow".into()),
        name: "Glow".into(),
        path: OscAddress::Relative("/glow".into()),
        fields,
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    let values = &mut device.surface_mut().unwrap().values;
    for (key, value) in ["r", "g", "b", "a"].iter().zip(numbers) {
        values.set_number(&EntryKey("glow".into()), &FieldKey((*key).into()), *value);
    }
    let mut track = Track::new(TrackId(1), "Lights", 0);
    track.route = Route::empty();
    track.devices.push(device);
    let project = Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

fn cc(number: u8) -> Source {
    Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Cc(number),
    })
}

fn note(number: u8) -> Source {
    Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Note(number),
    })
}

/// Maps `source` to `handle` over its whole range, as learning does.
fn map(project: &mut Project, source: Source, handle: Handle) -> &mut RemoteMapping {
    let control = ControlRef::Handle {
        control: field("r"),
        handle,
    };
    let facts = describe_value(project, &control).unwrap();
    let (min, max) = learn_range(&control, &facts);
    let id = project.next_mapping_id().unwrap();
    let mapping = RemoteMapping::new(id, source, control, min, max);
    mapping.validate(project).unwrap();
    project.mappings.push(mapping);
    project.mappings.last_mut().unwrap()
}

/// The engine, the player, and a host that keeps the colours last picked.
struct Rig {
    engine: Engine,
    player: MappingResolver,
    picked: PickedColours,
    /// What a clip has the arguments at.
    driven: Vec<AutomationValue>,
}

impl Rig {
    fn new(project: Project) -> Self {
        Self {
            engine: Engine::new(project).unwrap(),
            player: MappingResolver::default(),
            picked: PickedColours::new(),
            driven: Vec::new(),
        }
    }

    /// One batch of input. What it made of the arguments, message by message.
    fn play(&mut self, inputs: Vec<Input>) -> Vec<Vec<(String, f64)>> {
        let events: Vec<_> = (inputs.into_iter())
            .map(|input| Envelope {
                endpoint: Endpoint::Keyboard,
                received_at: Instant::now(),
                sequence: 1,
                input,
            })
            .collect();
        let mut snapshot = self.engine.snapshot();
        snapshot.automation.clone_from(&self.driven);
        let mut actions = Vec::new();
        self.player.host(Host {
            scene: None,
            picked: Some(&self.picked),
        });
        let project = self.engine.project();
        (self.player).receive_actions(&events, project, &snapshot, &mut actions);
        let mut sent = Vec::new();
        for action in actions {
            match action.value {
                Action::Picked(first, colour) => {
                    self.picked.insert(first, colour);
                }
                Action::Command(command) => {
                    let Command::Edit(ProjectEdit::SetParameters(set)) = &command else {
                        panic!("{command:?}");
                    };
                    for (parameter, values) in set {
                        assert_eq!(*parameter, field("r").parameter);
                        let values = values.iter().map(|(key, value)| (key.0.clone(), *value));
                        sent.push(values.collect());
                    }
                    self.engine.execute(command).unwrap();
                }
                Action::View(view) => panic!("{view:?}"),
            }
        }
        sent
    }

    fn midi(&mut self, messages: &[[u8; 3]]) -> Vec<Vec<(String, f64)>> {
        let inputs = messages.iter().map(|m| Input::Midi(m.to_vec().into()));
        self.play(inputs.collect())
    }

    fn numbers(&self) -> Vec<f64> {
        let keys = ["r", "g", "b", "a"].into_iter();
        keys.filter_map(|key| Some(self.engine.project().field(&field(key))?.value))
            .collect()
    }

    /// Hue in whole degrees, then saturation and brightness to a hundredth.
    fn hsb(&self) -> [f64; 3] {
        let mut played = self.engine.project().joint_played(&field("r")).unwrap();
        played.numbers = self.numbers();
        let last = self.picked.get(&field("r")).copied();
        let at = |handle| played.value(handle, last).unwrap().value.unwrap();
        let part = |value: f64| (value * 100.0).round() / 100.0;
        [
            at(Handle::Hue).round(),
            part(at(Handle::Saturation)),
            part(at(Handle::Brightness)),
        ]
    }
}

const HUE: u8 = 20;
const SATURATION: u8 = 21;
const BRIGHTNESS: u8 = 22;

/// `form` holding `numbers`, with a CC on each of the three parts.
fn mapped(form: Form, numbers: &[f64]) -> Project {
    let mut project = lamp(form, numbers);
    for (number, handle) in [HUE, SATURATION, BRIGHTNESS]
        .into_iter()
        .zip(Handle::COLOUR)
    {
        map(&mut project, cc(number), handle);
    }
    project
}

#[test]
fn each_part_moves_alone_and_writes_every_argument_in_one_message() {
    for (form, numbers) in [
        (Form::Rgb, &[1.0, 0.0, 0.0][..]),
        (Form::Bytes, &[255.0, 0.0, 0.0]),
        (Form::Hsv, &[0.0, 1.0, 1.0]),
        (Form::Rgba, &[1.0, 0.0, 0.0, 0.25]),
    ] {
        let mut rig = Rig::new(mapped(form, numbers));
        // 127 steps over the circle: 85 of them come to 241 degrees.
        for (message, hsb) in [
            ([0xb0, HUE, 85], [241.0, 1.0, 1.0]),
            ([0xb0, SATURATION, 64], [241.0, 0.5, 1.0]),
            ([0xb0, BRIGHTNESS, 32], [241.0, 0.5, 0.25]),
        ] {
            let sent = rig.midi(&[message]);
            assert_eq!(sent.len(), 1, "one message");
            let keys: Vec<_> = sent[0].iter().map(|(key, _)| key.as_str()).collect();
            assert_eq!(keys, ["r", "g", "b", "a"][..numbers.len()]);
            assert_eq!(rig.hsb(), hsb);
        }
        if let [.., alpha] = numbers
            && numbers.len() == 4
        {
            assert_eq!(rig.numbers()[3], *alpha);
        }
    }
}

/// Black says nothing of its hue: the colour last picked does, by hand or by controller.
#[test]
fn black_keeps_its_hue_and_saturation_under_a_controller() {
    for form in [Form::Rgb, Form::Bytes] {
        let top = if matches!(form, Form::Bytes) {
            255.0
        } else {
            1.0
        };
        let mut rig = Rig::new(mapped(form, &[top, 0.0, 0.0]));
        rig.midi(&[[0xb0, HUE, 85]]);
        rig.midi(&[[0xb0, SATURATION, 64]]);
        rig.midi(&[[0xb0, BRIGHTNESS, 0]]);
        assert_eq!(rig.numbers(), [0.0; 3]);
        rig.midi(&[[0xb0, BRIGHTNESS, 127]]);
        assert_eq!(rig.hsb(), [241.0, 0.5, 1.0]);
        // Turned while it is black, the hue moves nothing yet, and is there when light comes back.
        rig.midi(&[[0xb0, BRIGHTNESS, 0]]);
        assert!(rig.midi(&[[0xb0, HUE, 42]]).is_empty(), "nothing to send");
        assert_eq!(rig.numbers(), [0.0; 3]);
        rig.midi(&[[0xb0, BRIGHTNESS, 127]]);
        assert_eq!(rig.hsb(), [119.0, 0.5, 1.0]);
        // What a hand picked since is what the controller goes on from.
        rig.midi(&[[0xb0, BRIGHTNESS, 0]]);
        rig.picked
            .insert(field("r"), PickedColour::new(300.0, 1.0, 0.0));
        rig.midi(&[[0xb0, BRIGHTNESS, 127]]);
        assert_eq!(rig.hsb(), [300.0, 1.0, 1.0]);
    }
}

#[test]
fn a_host_that_remembers_no_colour_leaves_it_to_the_player() {
    let mut rig = Rig::new(mapped(Form::Rgb, &[0.0, 0.0, 1.0]));
    for value in [0, 127] {
        let events = [Envelope {
            endpoint: Endpoint::Keyboard,
            received_at: Instant::now(),
            sequence: 1,
            input: Input::Midi(vec![0xb0, BRIGHTNESS, value].into()),
        }];
        let snapshot = rig.engine.snapshot();
        let mut commands = Vec::new();
        (rig.player).receive(&events, rig.engine.project(), &snapshot, &mut commands);
        assert_eq!(commands.len(), 1);
        for command in commands {
            rig.engine.execute(command.value).unwrap();
        }
    }
    assert_eq!(rig.numbers(), [0.0, 0.0, 1.0]);
}

#[test]
fn moves_of_several_parts_in_one_batch_add_up_to_one_message() {
    let mut rig = Rig::new(mapped(Form::Rgb, &[1.0, 0.0, 0.0]));
    let sent = rig.midi(&[
        [0xb0, HUE, 10],
        [0xb0, BRIGHTNESS, 0],
        [0xb0, HUE, 85],
        [0xb0, SATURATION, 64],
        [0xb0, BRIGHTNESS, 64],
    ]);
    assert_eq!(sent.len(), 1);
    assert_eq!(rig.hsb(), [241.0, 0.5, 0.5]);
}

/// A turn takes the whole colour from the clip, also the arguments it leaves as they are; the rest of
/// the colour is the clip's own at that moment.
#[test]
fn a_turn_goes_on_from_the_colour_the_clip_has_reached() {
    let mut rig = Rig::new(mapped(Form::Rgb, &[1.0, 0.0, 0.0]));
    let driven = |(key, value)| AutomationValue {
        field: field(key),
        value,
        state: AutomationState::Following,
        clip: None,
    };
    rig.driven = [("r", 0.0), ("g", 0.5), ("b", 0.25)].map(driven).into();
    let sent = rig.midi(&[[0xb0, BRIGHTNESS, 127]]);
    assert_eq!(sent.len(), 1);
    assert_eq!(rig.numbers(), [0.0, 1.0, 0.5]);
    // At what the clip has it at already, nothing goes out and the clip keeps it.
    let mut rig = Rig::new(mapped(Form::Rgb, &[0.0, 1.0, 0.0]));
    rig.driven = [("r", 0.0), ("g", 1.0), ("b", 0.0)].map(driven).into();
    assert!(rig.midi(&[[0xb0, BRIGHTNESS, 127]]).is_empty());
}

/// Both takeovers work on the handle's own value, whatever its arguments do.
#[test]
fn pick_up_waits_for_the_hue_and_value_scaling_converges_on_it() {
    // Cyan: 180 degrees, which the knob passes between 63 and 64.
    let cyan = [0.0, 1.0, 1.0];
    let mut project = mapped(Form::Rgb, &cyan);
    project.mappings[0].takeover = Takeover::PickUp;
    let mut rig = Rig::new(project);
    for value in [10, 40, 63] {
        assert!(rig.midi(&[[0xb0, HUE, value]]).is_empty(), "{value}");
    }
    assert_eq!(rig.midi(&[[0xb0, HUE, 64]]).len(), 1);
    assert_eq!(rig.midi(&[[0xb0, HUE, 85]]).len(), 1, "caught");
    assert_eq!(rig.hsb(), [241.0, 1.0, 1.0]);
    // Another part of the colour moves, which changes the numbers and not the hue: still caught.
    rig.midi(&[[0xb0, BRIGHTNESS, 64]]);
    assert_eq!(rig.midi(&[[0xb0, HUE, 90]]).len(), 1);
    // A hand turns the hue: the knob has to meet it again.
    rig.picked.clear();
    let away = ProjectEdit::SetParameter {
        target: field("r").parameter,
        values: vec![(FieldKey("r".into()), 1.0), (FieldKey("b".into()), 0.0)],
    };
    rig.engine.execute(Command::Edit(away)).unwrap();
    assert!(rig.midi(&[[0xb0, HUE, 91]]).is_empty());

    let mut project = mapped(Form::Rgb, &cyan);
    project.mappings[0].takeover = Takeover::ValueScaling;
    let mut rig = Rig::new(project);
    assert!(rig.midi(&[[0xb0, HUE, 0]]).is_empty(), "it only looks");
    rig.midi(&[[0xb0, HUE, 32]]);
    let [hue, ..] = rig.hsb();
    assert_eq!(hue, 225.0, "a quarter of the way there, as the knob");
    rig.midi(&[[0xb0, HUE, 127]]);
    assert_eq!(rig.engine.project().mappings[0].max, 360.0);
    assert_eq!(rig.picked[&field("r")].hue, 360.0, "both at the end");
}

#[test]
fn an_encoder_and_a_gate_move_a_part_as_they_move_a_number() {
    let mut project = mapped(Form::Bytes, &[255.0, 0.0, 0.0]);
    project.mappings[0].mode = SourceMode::Relative(RelativeEncoding::TwosComplement);
    let mut rig = Rig::new(project);
    // Each step is under half a byte, so none may be lost to rounding.
    for _ in 0..64 {
        rig.midi(&[[0xb0, HUE, 1]]);
    }
    assert_eq!(rig.hsb()[0], 90.0);
    // It stops at an end, as every number does.
    rig.midi(&[[0xb0, HUE, 100]; 40]);
    assert_eq!(rig.picked[&field("r")].hue, 0.0);

    let mut project = lamp(Form::Rgb, &[0.0, 0.0, 0.0]);
    map(&mut project, note(36), Handle::Brightness).mode = SourceMode::Gate;
    let mut rig = Rig::new(project);
    rig.picked
        .insert(field("r"), PickedColour::new(120.0, 1.0, 0.0));
    rig.midi(&[[0x90, 36, 100]]);
    assert_eq!(rig.numbers(), [0.0, 1.0, 0.0]);
    assert!(rig.midi(&[[0x90, 36, 100]]).is_empty(), "already there");
    rig.midi(&[[0x80, 36, 0]]);
    assert_eq!(rig.numbers(), [0.0; 3]);
}

#[test]
fn a_chip_takes_its_colour_by_a_note_a_key_and_a_button() {
    let mut project = lamp(Form::Rgba, &[1.0, 0.0, 0.0, 0.5]);
    let half = PickedColour {
        alpha: 0.25,
        ..PickedColour::new(240.0, 1.0, 1.0)
    };
    let definition = project.definition_of_mut(DeviceId(5)).unwrap();
    let palette = &mut definition.parameters[0].fields[0]
        .joint
        .as_mut()
        .unwrap()
        .palette;
    let green = Some(PickedColour::new(120.0, 1.0, 1.0));
    *palette = vec![green, None, Some(half), green];
    map(&mut project, note(36), Handle::Chip(0));
    map(&mut project, note(37), Handle::Chip(1));
    let key = Source::Key(KeySource {
        key: KeyName("q".into()),
    });
    map(&mut project, key, Handle::Chip(2));
    map(&mut project, cc(9), Handle::Chip(3));
    map(&mut project, note(38), Handle::Chip(7));
    let mut rig = Rig::new(project);
    let q = |pressed| Input::Key {
        key: "q".into(),
        pressed,
        repeat: false,
    };
    assert_eq!(rig.midi(&[[0x90, 36, 1]]).len(), 1);
    assert_eq!(rig.numbers(), [0.0, 1.0, 0.0, 1.0]);
    assert!(
        rig.midi(&[[0x80, 36, 0]]).is_empty(),
        "a release does nothing"
    );
    assert!(rig.midi(&[[0x90, 36, 1]]).is_empty(), "it has it already");
    assert_eq!(rig.play(vec![q(true), q(false)]).len(), 1);
    assert_eq!(rig.numbers(), [0.0, 0.0, 1.0, 0.25]);
    // A place with no colour, and one past what the palette holds.
    assert!(rig.midi(&[[0x90, 37, 9], [0x90, 38, 9]]).is_empty());
    assert_eq!(rig.numbers(), [0.0, 0.0, 1.0, 0.25]);
    // A button that sends a CC: as it passes half way, once.
    assert!(rig.midi(&[[0xb0, 9, 63]]).is_empty());
    assert_eq!(rig.midi(&[[0xb0, 9, 64]]).len(), 1);
    assert_eq!(rig.numbers(), [0.0, 1.0, 0.0, 1.0]);
    rig.play(vec![q(true), q(false)]);
    assert!(rig.midi(&[[0xb0, 9, 127]]).is_empty(), "still down");
    // Without an alpha of its own, the colour takes the chip's three parts.
    let mut project = lamp(Form::Rgb, &[1.0, 0.0, 0.0]);
    let definition = project.definition_of_mut(DeviceId(5)).unwrap();
    definition.parameters[0].fields[0]
        .joint
        .as_mut()
        .unwrap()
        .palette = vec![Some(half)];
    map(&mut project, note(36), Handle::Chip(0));
    let mut rig = Rig::new(project);
    rig.midi(&[[0x90, 36, 1]]);
    assert_eq!(rig.numbers(), [0.0, 0.0, 1.0]);
    assert_eq!(rig.picked[&field("r")].alpha, 1.0);
}

/// A mapping to an argument the colour takes goes on as it did, beside one to a handle.
#[test]
fn a_mapping_to_an_argument_of_the_colour_plays_that_argument_alone() {
    let mut project = mapped(Form::Rgb, &[1.0, 0.0, 0.0]);
    let green = ControlRef::Argument(field("g"));
    let id = project.next_mapping_id().unwrap();
    (project.mappings).push(RemoteMapping::new(id, cc(30), green, 0.0, 1.0));
    let mut rig = Rig::new(project);
    let sent = rig.midi(&[[0xb0, 30, 127]]);
    assert_eq!(sent, [[("g".to_owned(), 1.0)]]);
    assert_eq!(rig.hsb(), [60.0, 1.0, 1.0]);
    // In one batch, each goes on from what the other made.
    let sent = rig.midi(&[[0xb0, 30, 0], [0xb0, BRIGHTNESS, 64]]);
    assert_eq!(sent.len(), 1);
    assert_eq!(rig.numbers(), [64.0 / 127.0, 0.0, 0.0]);
}

#[test]
fn a_turn_is_continuous_and_a_chip_is_a_step_of_its_own() {
    let mut project = mapped(Form::Rgb, &[1.0, 0.0, 0.0]);
    map(&mut project, note(36), Handle::Chip(4));
    let engine = Engine::new(project).unwrap();
    for (bytes, source) in [([0xb0, HUE, 85], Some(cc(HUE))), ([0x90, 36, 1], None)] {
        let mut player = MappingResolver::default();
        let events = [Envelope {
            endpoint: Endpoint::Keyboard,
            received_at: Instant::now(),
            sequence: 1,
            input: Input::Midi(bytes.to_vec().into()),
        }];
        let mut commands = Vec::new();
        player.receive(&events, engine.project(), &engine.snapshot(), &mut commands);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].continuous, source);
    }
    // The takeover a chip's mapping may hold in a file acts on nothing: it has no value to meet.
    let mut mapping = engine.project().mappings[3].clone();
    mapping.takeover = Takeover::PickUp;
    let facts = describe_value(engine.project(), &mapping.control).unwrap();
    assert_eq!(takeover::active(&mapping, &facts), Takeover::None);
}
