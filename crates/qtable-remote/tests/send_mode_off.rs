//! A controller moves a control whose Send Mode is Off: the set's value follows it, and nothing is sent
//! (decided 2027-01-01). The same turns send from a Continuous one. Checked against a real UDP receiver.
use qtable_engine::engine::Engine;
use qtable_engine::model::*;
use qtable_remote::{Consumer, Endpoint, Envelope, Input, MappingResolver};
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

fn cc(number: u8) -> Source {
    Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Cc(number),
    })
}

fn gain() -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey("gain".into()),
        },
        field: FieldKey("v".into()),
    }
}

/// A Surface whose `/gain` is on `send_mode`, with CC 1 on it.
fn project(port: u16, send_mode: SendMode) -> Project {
    let mut definitions = Definitions::default();
    let mut track = Track::new(TrackId(1), "Track", 0);
    track.route = Route::single(TrackId(2));
    track
        .first_surface_mut_or_insert(&mut definitions, || DeviceId(1))
        .into_definition()
        .parameters
        .push(ParameterDef {
            key: EntryKey("gain".into()),
            name: "Gain".into(),
            path: OscAddress::Relative("/gain".into()),
            fields: vec![FieldDef::new(FieldKey("v".into()), FieldType::Float, true)],
            send_mode,
            description: String::new(),
            source: None,
        });
    let control = ControlRef::Argument(gain());
    let mut mapping = RemoteMapping::new(MappingId(1), cc(1), control, 0.0, 1.0);
    mapping.takeover = Takeover::None;
    let mut project = Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(2), "Out", "127.0.0.1", port)],
        mappings: vec![mapping],
        definitions,
        ..Project::default()
    };
    project.seed_values();
    project.validate().unwrap();
    project
}

#[test]
fn a_controller_moves_a_control_on_off_and_it_sends_nothing() {
    for (send_mode, wanted) in [(SendMode::Continuous, Some(1.0)), (SendMode::Off, None)] {
        let receiver = TestReceiver::bind().unwrap();
        let mut engine = Engine::new(project(receiver.addr().port(), send_mode)).unwrap();
        let mut resolver = MappingResolver::default();
        let turn = Envelope {
            endpoint: Endpoint::Midi {
                id: "port".into(),
                name: "Port".into(),
            },
            received_at: Instant::now(),
            sequence: 1,
            input: Input::Midi([0xb0, 1, 127].as_slice().into()),
        };
        let mut commands = Vec::new();
        resolver.receive(&[turn], engine.project(), &engine.snapshot(), &mut commands);
        assert!(!commands.is_empty(), "{send_mode}: the mapping answers");
        for command in commands {
            engine.execute(command.value).unwrap();
        }
        assert_eq!(engine.project().field(&gain()).unwrap().value, 1.0);
        let sent = receiver.wait_for_messages(1, Duration::from_millis(400));
        let sent = sent.ok().map(|messages| match messages[0].1.args[..] {
            [OscType::Float(value)] => value,
            ref other => panic!("{other:?}"),
        });
        assert_eq!(sent, wanted, "{send_mode}");
    }
}
