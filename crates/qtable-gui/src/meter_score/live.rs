//! The meters on what Particles really sends: playing devices, through the scheduler and the feed.
use super::*;
use crate::app::App;
use crate::messages::Message;
use crate::meter_setting::MeterChoice;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{NewDevice, ParticleMotion, ParticleParameter, Route, Track};
use std::time::Duration;

/// A clip track for each of `streams`, with a Particles device of so many points and so many updates a
/// second, going round a circle once in the meter's window, playing to `port` until that has been sent.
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
    let mut motions = ParticleMotion::ALL.iter();
    let circle = motions.position(|m| *m == ParticleMotion::Orbit).unwrap();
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
            (ParticleParameter::Motion, circle as f64),
            (ParticleParameter::OrbitPeriod, WINDOW),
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
fn points_on_a_circle_move_in_their_bounds_however_many_there_are() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let streams = [(1.0, 25.0), (2.0, 25.0), (64.0, 25.0)];
    let (app, tracks) = particles(receiver.addr().port(), MeterChoice::RasterScope, &streams);
    for (track, (count, _)) in tracks.into_iter().zip(streams) {
        let score = app.meter_scores.score(track);
        let places = score.lanes[0].sends.iter().filter_map(|send| {
            let Look::Points(points) = send.look else {
                panic!("{count} points: {send:?}")
            };
            let declared = points.as_slice().iter().filter(|p| p.1 == Tone::Declared);
            <[f32; 2]>::try_from(declared.map(|p| p.0).collect::<Vec<_>>()).ok()
        });
        let places: Vec<_> = places.collect();
        assert!(places.len() > 25, "{count} points: {} seen", places.len());
        for axis in [0, 1] {
            let along = places.iter().map(|place| place[axis]);
            let low = along.clone().fold(1.0, f32::min);
            let high = along.fold(0.0, f32::max);
            // The circle is 6 across, in a room of 10 by 8.
            let across = [0.6, 0.75][axis];
            assert!(
                (high - low - across).abs() < 0.1,
                "{count} points, axis {axis}: {low} to {high}"
            );
        }
    }
}

/// The processors' example with its clips playing to `port`: a pad to pixels, a variable in Send As, two
/// numbers at addresses of their own, a lane on Out End, and a Remap on a group of two tracks. Ticked until
/// they have filled the window.
fn processors(port: u16) -> App {
    let set = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let set = set.join("../../examples/processors.qtable");
    let mut project = qtable_engine::file::load(&set).unwrap();
    project.main.destination_mut().unwrap().port = port;
    let clips = project.tracks.iter().take(7).filter_map(|track| {
        let slot = track.slots.iter().position(|slot| slot.clip.is_some())?;
        Some((track.id, slot))
    });
    let clips: Vec<_> = clips.collect();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = app.remote.set_meter(MeterChoice::RasterScope);
    crate::settings_pane::apply_meter(&app);
    for (track, slot) in clips {
        let launch = Command::LaunchClip { track, slot };
        app.engine.execute(launch).unwrap();
    }
    tick(&mut app, 4400);
    app
}

/// Everything the example's Remaps send, on its own strip and on Main's: a pad is a pad and a number a
/// number, each in the range it left in, where it moves.
#[test]
fn what_a_remap_sends_moves_in_the_range_it_left_in_on_every_strip() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let app = processors(receiver.addr().port());
    let project = app.project();
    for (name, addresses) in [
        ("Pixels", &["/pad/xy"][..]),
        ("Apart", &["/layer/pos/x", "/layer/pos/y"]),
        ("Growing", &["/swell/size"]),
        ("Hands", &["/hand/left", "/hand/right"]),
    ] {
        let mut tracks = project.tracks.iter();
        let own = tracks.find(|track| track.name == name).unwrap().id;
        for (strip, address) in [own, project.main.id]
            .iter()
            .flat_map(|strip| addresses.iter().map(move |address| (strip, *address)))
        {
            let strip = &app.meter_scores.strips[strip];
            let at = strip.rows.iter().position(|row| *row.address == *address);
            let at = at.unwrap_or_else(|| {
                let there = strip.rows.iter().map(|row| &row.address);
                panic!("{address} among {:?}", there.collect::<Vec<_>>())
            });
            let sends = &strip.score.lanes[at].sends;
            assert!(sends.len() > 25, "{address}: {} seen", sends.len());
            let places = sends.iter().map(|send| match send.look {
                Look::Pad(place) => place.to_vec(),
                Look::Number {
                    at,
                    tone: Tone::Declared,
                } => vec![at],
                other => panic!("{address}: {other:?}"),
            });
            let places: Vec<Vec<f32>> = places.collect();
            assert_eq!(places[0].len(), if address == "/pad/xy" { 2 } else { 1 });
            for axis in 0..places[0].len() {
                let along = places.iter().map(|place| place[axis]);
                let low = along.clone().fold(1.0, f32::min);
                let high = along.fold(0.0, f32::max);
                // Main has a row for each of 15 addresses, so low that a place holds for a while.
                assert!(high - low > 0.1, "{address}, axis {axis}: {low} to {high}");
            }
        }
    }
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
