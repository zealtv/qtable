//! The meters on what Particles really sends: playing devices, through the scheduler and the feed.
use super::*;
use crate::app::App;
use crate::messages::Message;
use crate::meter_setting::MeterChoice;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{NewDevice, ParticleParameter, Route, Track};
use std::time::Duration;

/// A clip track for each of `streams`, with a Particles device of so many points and so many updates a
/// second, playing to `port` until the meter's whole window has been sent.
fn particles(port: u16, choice: MeterChoice, streams: &[(f64, f64)]) -> (App, Vec<TrackId>) {
    let mut project = Project::default();
    project.main.destination_mut().unwrap().port = port;
    let tracks: Vec<TrackId> = (1..=streams.len() as u64).map(TrackId).collect();
    for id in &tracks {
        let mut track = Track::new(*id, "points", project.scenes.len());
        track.route = Route::single(project.main.id);
        project.tracks.push(track);
    }
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = app.remote.set_meter(choice);
    crate::settings_pane::apply_meter(&app);
    for (track, (count, rate)) in tracks.iter().zip(streams) {
        let (track, kind) = (*track, NewDevice::Particles);
        let add = ProjectEdit::AddDevice {
            track,
            kind,
            at: None,
        };
        assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(add)));
        let device = app.project().track(track).unwrap().devices.iter();
        let device = device.rev().find(|d| d.particles().is_some()).unwrap().id;
        for (parameter, value) in [
            (ParticleParameter::Count, *count),
            (ParticleParameter::Rate, *rate),
        ] {
            let field = crate::device_chain::particles_face::reference(track, device, parameter);
            let set = ProjectEdit::SetParameter {
                target: field.parameter,
                values: vec![(field.field, value)],
            };
            assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(set)));
        }
    }
    app.engine.execute(Command::Play).unwrap();
    tick(&mut app, 2600);
    (app, tracks)
}

/// Tick at the app's own pace for so many milliseconds.
fn tick(app: &mut App, millis: u64) {
    let until = Instant::now() + Duration::from_millis(millis);
    while Instant::now() < until {
        let _ = crate::update::update(app, Message::Tick);
        std::thread::sleep(Duration::from_millis(33));
    }
}

#[test]
fn many_points_are_a_flood_and_one_is_not() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let streams = [(64.0, 25.0), (4.0, 25.0), (1.0, 25.0), (1.0, 60.0)];
    let (app, tracks) = particles(receiver.addr().port(), MeterChoice::RasterScope, &streams);
    let form = |track| {
        let score = app.meter_scores.score(track);
        assert_eq!(score.lanes.len(), 1, "every point goes to one address");
        assert!(!score.lanes[0].sends.is_empty());
        score.lanes[0].form
    };
    let forms: Vec<Form> = tracks.into_iter().map(form).collect();
    assert_eq!(forms, [Form::Flood, Form::Flood, Form::Group, Form::Group]);
}

#[test]
fn a_popup_opened_and_closed_blanks_no_meter() {
    use crate::mixer_band::MixerMessage;
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    for choice in [MeterChoice::RasterScope, MeterChoice::AddressBands] {
        let streams = [(1.0, 25.0), (1.0, 25.0), (1.0, 25.0)];
        let (mut app, tracks) = particles(receiver.addr().port(), choice, &streams);
        // The first falls quiet, so nothing it lost would come back.
        let off = ProjectEdit::SetActive {
            strips: vec![tracks[0]],
            active: false,
        };
        assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(off)));
        tick(&mut app, 100);
        let whole = |app: &App, when: &str| {
            for track in &tracks {
                let quiet = *track == tracks[0];
                if choice == MeterChoice::AddressBands {
                    let bands = app.meter_bands.marks(*track);
                    let [band] = bands[..] else {
                        panic!("{when}, {track:?}: {bands:?}")
                    };
                    assert!(band.foot > 0.5, "{when}, {track:?}: {band:?}");
                    assert!(quiet || band.flow > 0.3, "{when}, {track:?}: {band:?}");
                } else {
                    let score = app.meter_scores.score(*track);
                    let sends = score.lanes.first().map_or(0, |lane| lane.sends.len());
                    let least = if quiet { 1 } else { 30 };
                    assert!(sends >= least, "{when}, {track:?}: {sends} sends");
                }
            }
        };
        whole(&app, "before");
        for strip in [tracks[0], tracks[1]] {
            let open = Message::Mixer(MixerMessage::MeterPopup(strip, None));
            let _ = crate::update::update(&mut app, open);
            assert!(app.meter_focus.is_some());
            tick(&mut app, 100);
            whole(&app, "open");
            let _ = crate::update::update(&mut app, Message::CloseOverlay);
            assert!(app.meter_focus.is_none());
            tick(&mut app, 100);
            whole(&app, "closed");
        }
    }
}
