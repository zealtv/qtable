//! A Delivery through the engine's own door: what an edit may set, what Send All needs, and what
//! reaches a receiver.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::time::Duration;

const TRACK: TrackId = TrackId(1);

/// A track with a Probe, whose Level goes to `port`, and a Delivery on Main.
fn engine(port: u16) -> (Engine, DeviceId) {
    let mut track = Track::new(TRACK, "level", 0).with_probe();
    track.set_probe_on(true);
    track.route = Route::single(TrackId(2));
    let project = Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(2), "out", "127.0.0.1", port)],
        ..Project::default()
    };
    let mut engine = Engine::new(project).unwrap();
    let main = engine.project().main.id;
    let edit = ProjectEdit::AddDevice {
        track: main,
        kind: NewDevice::Delivery,
        at: None,
    };
    engine.execute(Command::Edit(edit)).unwrap();
    let device = engine.project().main.devices[0].id;
    (engine, device)
}

fn delivery(engine: &Engine, device: DeviceId) -> &DeliveryDevice {
    match &engine.project().device(device).unwrap().1.kind {
        DeviceKind::Delivery(delivery) => delivery,
        other => panic!("{other:?}"),
    }
}

fn set_level(engine: &mut Engine, value: f64) {
    let edit = ProjectEdit::SetParameter {
        target: ParameterRef::probe_level(TRACK),
        values: vec![(FieldKey("value".into()), value)],
    };
    engine.execute(Command::Edit(edit)).unwrap();
}

#[test]
fn send_all_says_the_last_value_again_while_stopped() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut engine, device) = engine(receiver.addr().port());
    let next = || {
        let mut messages = receiver
            .wait_for_messages(1, Duration::from_secs(5))
            .unwrap();
        messages.pop().unwrap().1.args
    };
    set_level(&mut engine, 0.25);
    let said = next();
    engine.execute(Command::SendAll { device }).unwrap();
    assert_eq!(next(), said);
    set_level(&mut engine, 0.75);
    let newer = next();
    assert_ne!(newer, said);
    engine.execute(Command::SendAll { device }).unwrap();
    assert_eq!(next(), newer, "the last one, and once");
    let more = receiver.wait_for_messages(1, Duration::from_millis(200));
    assert!(more.is_err(), "{more:?}");
}

fn set(engine: &mut Engine, device: DeviceId, parameter: DeliveryParameter, value: f64) {
    let edit = ProjectEdit::SetParameter {
        target: ParameterRef {
            track: engine.project().main.id,
            device: DeviceRef::Chain(device),
            key: ParameterKey(parameter.key().into()),
        },
        values: vec![(FieldKey("value".into()), value)],
    };
    engine.execute(Command::Edit(edit)).unwrap();
}

#[test]
fn a_parameters_value_is_said_as_often_as_sent_says() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut engine, device) = engine(receiver.addr().port());
    set(&mut engine, device, DeliveryParameter::Resend, 1.0);
    set(&mut engine, device, DeliveryParameter::Sent, 4.0);
    set(&mut engine, device, DeliveryParameter::Gap, 5.0);
    assert_eq!(delivery(&engine, device).sent, 4);
    set_level(&mut engine, 0.25);
    let said = receiver.wait_for_messages(4, Duration::from_secs(5));
    let said: Vec<_> = said.unwrap().into_iter().map(|m| m.1.args).collect();
    assert!(said.iter().all(|args| *args == said[0]), "{said:?}");
    let more = receiver.wait_for_messages(1, Duration::from_millis(200));
    assert!(more.is_err(), "{more:?}");
}

#[test]
fn only_a_delivery_has_send_all() {
    let (mut engine, device) = engine(9);
    let probe = engine.project().track(TRACK).unwrap().devices[0].id;
    for other in [probe, DeviceId(device.0 + 99)] {
        let refused = engine.execute(Command::SendAll { device: other });
        assert!(refused.unwrap_err().to_string().contains("not a Delivery"));
    }
}

#[test]
fn its_mapping_goes_with_it_and_comes_back_with_an_undo() {
    let (mut engine, device) = engine(9);
    let control = ControlRef::SendAll {
        track: engine.project().main.id,
        device,
    };
    let add = qtable_engine::edit::MappingEdit::Add {
        source: Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Note(60),
        }),
        control: control.clone(),
        min: 0.0,
        max: 1.0,
    };
    let edit = ProjectEdit::EditMapping(add);
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(engine.project().mappings[0].control, control);
    let devices = vec![device];
    let remove = ProjectEdit::RemoveDevices { devices };
    engine.execute(Command::Edit(remove)).unwrap();
    assert!(engine.project().mappings.is_empty());
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project().mappings[0].control, control);
}

#[test]
fn an_edit_sets_its_settings_and_leaves_its_values() {
    let (mut engine, device) = engine(9);
    let settings = DeliverySettings {
        messages: "/p/*/pos".into(),
        hits: DeliveryHits::Filter,
        key_arguments: 1,
    };
    let set = |settings| Command::Edit(ProjectEdit::SetDelivery { device, settings });
    let key = ParameterKey(DeliveryParameter::PassAgain.key().into());
    let edit = ProjectEdit::SetParameter {
        target: ParameterRef {
            track: engine.project().main.id,
            device: DeviceRef::Chain(device),
            key,
        },
        values: vec![(FieldKey("value".into()), 2.5)],
    };
    engine.execute(Command::Edit(edit)).unwrap();
    engine.execute(set(settings.clone())).unwrap();
    assert_eq!(delivery(&engine, device).settings(), settings);
    assert_eq!(delivery(&engine, device).pass_again, 2.5);
    assert_eq!(engine.undo_label(), Some("Set Delivery"));

    let before = engine.project().clone();
    for refused in [
        DeliverySettings {
            messages: "pad".into(),
            ..settings.clone()
        },
        DeliverySettings {
            key_arguments: 5,
            ..settings
        },
    ] {
        assert!(engine.execute(set(refused)).is_err());
        assert_eq!(engine.project(), &before);
    }
}
