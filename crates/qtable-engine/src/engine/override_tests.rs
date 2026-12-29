//! Pins the reading behind the undo restore:
//! what a full `UpdateProject` does to a stored value under an overridden envelope.
use super::*;
use crate::edit::ProjectEdit;
use crate::model::*;
use crate::scheduler::{AutomationState, SchedulerCommand};
use qtable_test_support::TestReceiver;
use rosc::OscType;

fn level_argument() -> ArgumentRef {
    ArgumentRef::probe_level(TrackId(1))
}

fn level_field() -> FieldRef {
    level_argument().on(TrackId(1))
}

/// One looping 16-beat clip with a 0..1 Volume ramp; Volume sends `10 + 10 * value`.
fn project(receiver: &TestReceiver) -> Project {
    let mut track = Track::new(TrackId(1), "Automated", 1).with_probe();
    track.set_probe_on(true);
    track.route = Route::single(TrackId(2));
    let level_output = &mut track.probe_mut().level_output;
    level_output.address = "/level".into();
    level_output.send_mode = SendMode::OnRelease;
    level_output.mapping = Mapping::new([0.0, 1.0], [10.0, 20.0], 1.0, 0.0).unwrap();
    let mut clip = Clip::new(ClipId(1), "Ramp", BeatTime(16 * 960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: level_argument(),
        points: vec![
            Breakpoint::new(BeatTime(0), 0.0),
            Breakpoint::new(BeatTime(16 * 960), 1.0),
        ],
    }));
    track.slots[0].clip = Some(clip);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(
            TrackId(2),
            "Out",
            "127.0.0.1",
            receiver.addr().port(),
        )],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

fn automation(engine: &Engine) -> Option<(f64, AutomationState)> {
    engine
        .snapshot()
        .automation
        .iter()
        .find(|v| v.field == level_field())
        .map(|v| (v.value, v.state))
}

fn wait_for_state(engine: &Engine, wanted: AutomationState) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while automation(engine).is_none_or(|(_, state)| state != wanted) {
        assert!(Instant::now() < deadline, "never reached {wanted:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Every `/volume` value received until `quiet` passes without one.
fn levels(receiver: &TestReceiver, quiet: Duration) -> Vec<f32> {
    let mut seen = Vec::new();
    while let Ok(batch) = receiver.wait_for_messages(1, quiet) {
        if batch[0].1.addr == "/level"
            && let [OscType::Float(v)] = batch[0].1.args.as_slice()
        {
            seen.push(*v);
        }
    }
    seen
}

#[test]
fn a_full_update_keeps_the_old_override_value_so_restores_send_changed_values_separately() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(&receiver)).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    wait_for_state(&engine, AutomationState::Following);
    // Override by hand: the stored value becomes 0.5 and the envelope steps aside.
    let field = level_field();
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target: field.parameter.clone(),
            values: vec![(field.field.clone(), 0.5)],
        }))
        .unwrap();
    wait_for_state(&engine, AutomationState::Overridden);
    let overridden = levels(&receiver, Duration::from_millis(150));
    assert_eq!(overridden.last(), Some(&15.0), "{overridden:?}");
    // A full update whose only difference is the stored value, as an undo would send.
    let mut restored = engine.project.clone();
    restored
        .set_parameter_values(&field.parameter, vec![(field.field.clone(), 0.25)])
        .unwrap();
    engine
        .scheduler
        .send(SchedulerCommand::UpdateProject(restored.clone()))
        .unwrap();
    engine.project = restored;
    std::thread::sleep(Duration::from_millis(100));
    let published = automation(&engine);
    let sent = levels(&receiver, Duration::from_millis(150));
    println!("FIRST ACTION: published {published:?}, packets after the full update {sent:?}");
    // What `automation::sync` does: it carries the old override value (0.5, wire 15) across a
    // changed stored value, so the engine would show 0.25 while the receiver kept 15.
    assert_eq!(published, Some((0.5, AutomationState::Overridden)));
    assert!(sent.is_empty(), "{sent:?}");
}

#[test]
fn a_restore_that_differs_only_in_tempo_sends_the_tempo_and_no_full_update() {
    use crate::scheduler::SchedulerEvent;
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(&receiver)).unwrap();
    engine.scheduler =
        crate::scheduler::spawn_with_marks(engine.project.clone(), Duration::from_millis(5))
            .unwrap();
    engine.published = Arc::clone(&engine.scheduler.snapshot);
    engine.execute(Command::SetTempo(90.0)).unwrap();
    let settle = |engine: &Engine| {
        let mut labels = Vec::new();
        let until = Instant::now() + Duration::from_millis(400);
        while let Ok(event) = engine
            .scheduler_events()
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if let SchedulerEvent::Marks(batch) = event {
                labels.extend(batch.into_iter().map(|(label, _)| label));
            }
        }
        labels
    };
    let _ = settle(&engine);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project.tempo.bpm(), 120.0);
    let labels = settle(&engine);
    let commands = labels.iter().filter(|l| **l == "command.begin").count();
    assert_eq!(commands, 1, "only SetTempo: {labels:?}");
}

/// A value can set an open row of a Remap and can't open it again, so an undo has to send the row whole.
#[test]
fn an_undo_opens_the_row_a_hand_set_and_a_redo_sets_it_again() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project(&receiver);
    let mut row = RemapRow::new(1);
    row.begin(None, Some(5.0));
    let remap = RemapDevice {
        rows: vec![row],
        ..RemapDevice::default()
    };
    let held = Device::new(DeviceId(80), DeviceKind::Remap(remap));
    project.tracks[0].devices.push(held);
    let mut engine = Engine::new(project).unwrap();
    let set = |engine: &mut Engine, parameter: ParameterRef, field: &str, value: f64| {
        let edit = ProjectEdit::SetParameter {
            target: parameter,
            values: vec![(FieldKey(field.into()), value)],
        };
        engine.execute(Command::Edit(edit)).unwrap();
    };
    let level = level_field();
    let row = ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(80)),
        key: RemapRow::new(1).parameter_key(),
    };
    // What the level sends for `value`: 10 and ten times it, as the row leaves it.
    let sends = |engine: &mut Engine, value: f64| {
        set(engine, level.parameter.clone(), &level.field.0, value);
        let sent = levels(&receiver, Duration::from_millis(150));
        engine.execute(Command::Undo).unwrap();
        levels(&receiver, Duration::from_millis(150));
        *sent.last().expect("a level")
    };
    assert_eq!(sends(&mut engine, 0.5), 15.0);
    set(&mut engine, row.clone(), "out-end", 4.0);
    assert_eq!(sends(&mut engine, 0.25), 4.0);
    engine.execute(Command::Undo).unwrap();
    assert!(engine.project.is_open_row(&row));
    engine.execute(Command::Redo).unwrap();
    assert!(!engine.project.is_open_row(&row));
    assert_eq!(sends(&mut engine, 0.25), 4.0);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(sends(&mut engine, 0.75), 17.5);
}
