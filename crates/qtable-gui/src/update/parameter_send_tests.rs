//! A Surface parameter's send modes through the GUI message router, engine and loopback UDP: the
//! drag, release and typed-value behaviour the strip's Volume slider once had, now on the
//! Surface face's Slider, the one place a parameter is dragged.
use super::update;
use crate::app::App;
use crate::device_chain::Action as DeviceAction;
use crate::device_chain::surface_face::{Action, FaceField};
use crate::messages::Message;
use crate::test_level::{device_id, face as level_face, field_ref as level_field, with_level_in};
use qtable_engine::engine::Engine;
use qtable_engine::model::{FieldRef, Project, Route, SendMode, Track, TrackId};
use qtable_test_support::TestReceiver;
use std::time::Duration;

const TRACK: TrackId = TrackId(1);

fn field_ref() -> FieldRef {
    level_field(TRACK)
}

fn face() -> FaceField {
    level_face(TRACK)
}

/// A clip track with the shared Level Surface (one Slider over 0 to 1, resting at 1), routed to
/// an output on `port`.
fn project(mode: SendMode, port: u16) -> Project {
    let mut track = Track::new(TRACK, "Track", 0);
    track.route = Route::single(TrackId(2));
    let mut definitions = qtable_engine::model::Definitions::default();
    let track = with_level_in(track, mode, &mut definitions);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(2), "Out", "127.0.0.1", port)],
        definitions,
        ..Project::default()
    }
}

/// The app showing the track's Surface face, as a drag on it needs: a hold lasts only while the
/// face that shows it does.
fn showing(engine_project: Project) -> App {
    let mut app = App::new(Engine::new(engine_project).unwrap(), "120".into(), None);
    let _ = update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    crate::device_chain::reconcile(&mut app);
    app
}

fn app(mode: SendMode) -> App {
    showing(project(mode, 9000))
}

/// Sends the action and returns how many project edits reached the engine.
fn edits(app: &mut App, action: Action) -> u64 {
    let before = app.project_revision();
    let _ = update(app, Message::Device(DeviceAction::Surface(action)));
    app.project_revision().wrapping_sub(before)
}

fn drag(app: &mut App, value: f64) -> u64 {
    edits(app, Action::Value(face(), value, false))
}

fn release(app: &mut App, value: f64) -> u64 {
    edits(app, Action::Value(face(), value, true))
}

fn model_value(app: &App) -> f64 {
    app.project().field(&field_ref()).unwrap().value
}

fn shown(app: &App) -> f64 {
    crate::test_level::shown(app, TRACK)
}

/// Drive the face's actual messages through the top-level router with the real scheduler and an
/// ephemeral UDP receiver. No GUI, pointer events or keyboard events are needed.
#[test]
fn drag_udp_packets_obey_the_parameters_send_mode() {
    for mode in [SendMode::Continuous, SendMode::OnRelease] {
        let receiver = TestReceiver::bind().unwrap();
        let mut app = showing(project(mode, receiver.addr().port()));
        // Two drags verify that the held value is cleared between gestures.
        for values in [[0.8, 0.6, 0.4], [0.5, 0.7, 0.9]] {
            let mut packets_seen = 0;
            for value in values {
                drag(&mut app, value);
                if mode == SendMode::OnRelease {
                    assert!(
                        receiver
                            .wait_for_messages(1, Duration::from_millis(80))
                            .is_err(),
                        "{mode}: a drag step sent OSC"
                    );
                } else {
                    let packets = receiver
                        .wait_for_messages(1, Duration::from_secs(1))
                        .unwrap();
                    assert_eq!(packets[0].1.addr, "/level");
                    assert_eq!(packets[0].1.args[0].clone().float(), Some(value as f32));
                    packets_seen += packets.len();
                }
            }
            let last = values[2];
            release(&mut app, last);
            if mode == SendMode::OnRelease {
                let packets = receiver
                    .wait_for_messages(1, Duration::from_secs(1))
                    .unwrap();
                assert_eq!(packets[0].1.addr, "/level");
                assert_eq!(packets[0].1.args[0].clone().float(), Some(last as f32));
                packets_seen += packets.len();
            }
            assert!(
                receiver
                    .wait_for_messages(1, Duration::from_millis(80))
                    .is_err(),
                "{mode}: an extra packet after release"
            );
            assert_eq!(
                packets_seen,
                if mode == SendMode::OnRelease { 1 } else { 3 }
            );
        }
        // A typed value is silent while it is typed and sends once when it is committed.
        let _ = update(
            &mut app,
            Message::Device(DeviceAction::Surface(Action::Exact(face(), "0.25".into()))),
        );
        assert!(
            receiver
                .wait_for_messages(1, Duration::from_millis(80))
                .is_err()
        );
        let _ = update(
            &mut app,
            Message::Device(DeviceAction::Surface(Action::CommitExact(face()))),
        );
        let packets = receiver
            .wait_for_messages(1, Duration::from_secs(1))
            .unwrap();
        assert_eq!(packets[0].1.addr, "/level");
        assert_eq!(packets[0].1.args[0].clone().float(), Some(0.25));
        assert!(
            receiver
                .wait_for_messages(1, Duration::from_millis(80))
                .is_err()
        );
    }
}

#[test]
fn continuous_edits_on_every_drag_step_and_the_release_adds_none() {
    let mut app = app(SendMode::Continuous);
    assert_eq!(drag(&mut app, 0.8), 1);
    assert_eq!(drag(&mut app, 0.6), 1);
    assert_eq!(release(&mut app, 0.6), 0);
    assert_eq!(model_value(&app), 0.6);
    assert_eq!(shown(&app), 0.6);
}

#[test]
fn on_release_shows_the_drag_but_edits_once_when_it_ends() {
    let mut app = app(SendMode::OnRelease);
    assert_eq!(drag(&mut app, 0.8), 0);
    assert_eq!(drag(&mut app, 0.6), 0);
    assert_eq!(shown(&app), 0.6);
    assert_eq!(model_value(&app), 1.0);
    assert_eq!(release(&mut app, 0.6), 1);
    assert_eq!(model_value(&app), 0.6);
    assert_eq!(shown(&app), 0.6);
}

#[test]
fn on_release_ending_where_it_started_makes_no_edit_and_clears_the_held_value() {
    let mut app = app(SendMode::OnRelease);
    drag(&mut app, 0.5);
    assert_eq!(shown(&app), 0.5);
    assert_eq!(release(&mut app, 1.0), 0);
    assert_eq!(shown(&app), 1.0);
}

#[test]
fn on_release_typed_values_and_the_default_reset_edit_at_once() {
    let mut app = app(SendMode::OnRelease);
    assert_eq!(edits(&mut app, Action::Exact(face(), "0.25".into())), 0);
    assert_eq!(edits(&mut app, Action::CommitExact(face())), 1);
    assert_eq!(model_value(&app), 0.25);
    // A double click on the box resets to the argument's default (1.0).
    assert_eq!(edits(&mut app, Action::Reset(face())), 1);
    assert_eq!(model_value(&app), 1.0);
}

#[test]
fn a_held_drag_value_shows_only_in_on_release() {
    use qtable_engine::edit::{DefinitionEdit, ProjectEdit};
    use qtable_engine::engine::Command;
    let mut app = app(SendMode::OnRelease);
    drag(&mut app, 0.4);
    app.engine
        .execute(Command::Edit(
            ProjectEdit::edit_definition_of(
                app.engine.project(),
                device_id(TRACK),
                DefinitionEdit::SetParameterSendMode {
                    key: qtable_engine::model::EntryKey("level".into()),
                    mode: SendMode::Continuous,
                },
            )
            .unwrap(),
        ))
        .unwrap();
    app.snapshot = app.engine.snapshot();
    assert_eq!(shown(&app), 1.0);
}

/// The track valve work: the strip's Activator closes everything the track sends while its
/// envelope keeps moving; a drag while muted overrides without sending, and the Activator's
/// reopen sends the current (overridden) value at once.
#[test]
fn the_strip_activator_closes_envelope_and_drag_sends_and_reopens_the_current_value() {
    use qtable_engine::model::{
        ArgumentRef, AutomationEnvelope, BeatTime, Breakpoint, Clip, ClipId, DeviceRef,
        LIVE_CLIP_PALETTE, Lane, Scene, SceneId,
    };
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project(SendMode::Continuous, receiver.addr().port());
    let field = field_ref();
    let mut clip = Clip::new(ClipId(1), "Ramp", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(device_id(TRACK)),
            parameter: field.parameter.key.clone(),
            field: field.field.clone(),
        },
        points: [(0, 0.0), (3840, 1.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .into(),
    }));
    project.tracks[0].slots = vec![Default::default()];
    project.tracks[0].slots[0].clip = Some(clip);
    project.scenes.push(Scene {
        id: SceneId(1),
        name: "Scene".into(),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    });
    let mut app = showing(project);
    let automated = |app: &App| {
        app.engine
            .snapshot()
            .automation
            .iter()
            .find(|value| value.field == field)
            .map(|value| value.value)
    };
    let silent = |ms| {
        receiver
            .wait_for_messages(1, Duration::from_millis(ms))
            .is_err()
    };
    let _ = update(
        &mut app,
        Message::Grid(crate::grid::Action::LaunchClip(TRACK, 0)),
    );
    let ramp = receiver
        .wait_for_messages(3, Duration::from_secs(2))
        .unwrap();
    assert!(ramp.iter().all(|(_, message)| message.addr == "/level"));
    let _ = update(
        &mut app,
        Message::Mixer(crate::mixer_band::MixerMessage::Activator(TRACK)),
    );
    // A frame already owed before the click may still go; then nothing does.
    std::thread::sleep(Duration::from_millis(100));
    while !silent(1) {}
    let before = automated(&app);
    assert!(silent(300), "a muted envelope sent OSC");
    assert_ne!(
        automated(&app),
        before,
        "the envelope keeps moving while muted"
    );
    for value in [0.2, 0.25, 0.3] {
        drag(&mut app, value);
    }
    release(&mut app, 0.3);
    assert!(silent(200), "a muted drag sent OSC");
    let reopened = std::time::Instant::now();
    let _ = update(
        &mut app,
        Message::Mixer(crate::mixer_band::MixerMessage::Activator(TRACK)),
    );
    let first = receiver
        .wait_for_messages(1, Duration::from_millis(500))
        .unwrap();
    assert!(first[0].0 - reopened < Duration::from_millis(200));
    assert_eq!(first[0].1.addr, "/level");
    // The drag overrode the envelope while muted, so the reopen sends its value.
    assert_eq!(first[0].1.args[0].clone().float(), Some(0.3));
    assert!(silent(200), "an overridden value stays put");
}
