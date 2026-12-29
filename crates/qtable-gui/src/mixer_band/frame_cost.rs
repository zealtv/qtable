//! A measurement, not a check: what a tick and a frame of strip meters cost with nine strips
//! sending real OSC, for each kind of meter. Run by hand, in release, because a debug build
//! says nothing about speed:
//!
//! ```text
//! cargo test -p qtable-gui --features dev-hooks --release frame_cost -- --ignored --nocapture
//! ```
//!
//! Nine clip tracks play for real: five send hits, four send a parameter every frame (60 a
//! second each), all to Main, so ten strips draw a meter. After two seconds of warming up, 150
//! ticks run at the app's own 33 ms cadence. Each tick takes two times:
//!
//! - **tick**: `update(Message::Tick)`, which is the engine's snapshot (including the meter feed's
//!   read) and the GUI's reading of it (flows, bands, Score);
//! - **paint**: for each of the ten strips, the face, the meter and `paint` into a canvas frame
//!   and its `into_geometry` on the test renderer. That is the work the view and the canvas do
//!   for the meters; the GPU's own cost is not in it.
//!
//! It prints the mean, the 95th percentile and the worst of each, and the busiest strip's marks.
use super::*;
use crate::control::pixels::Frame;
use crate::control::{ControlKind, Interaction, Meter, State};
use crate::messages::Message;
use crate::meter_setting::MeterChoice;
use crate::update::update;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use std::time::{Duration, Instant};

const WARM_UP: Duration = Duration::from_secs(2);
const TICKS: usize = 150;
const CADENCE: Duration = Duration::from_millis(33);

fn nine_strips(port: u16) -> Project {
    let mut project = Project {
        tempo: Tempo::new(240.0).unwrap(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "one".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    project.main.destination_mut().unwrap().port = port;
    for id in 1..=5u64 {
        // Sixteen hits a bar (a second, at this tempo) over four addresses of its own.
        let mut track = Track::new(TrackId(id), "hits", 1);
        track.route = Route::single(project.main.id);
        let mut events = Vec::new();
        for step in 0..16u64 {
            let address = format!("/hit/{id}/{}", step % 4);
            let definition = track.ensure_event(
                &mut project.definitions,
                OscAddress::Relative(address),
                &[],
                || DeviceId(id),
            );
            events.push(Event {
                position: BeatTime(step * 240),
                definition: definition.into(),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            });
        }
        let mut clip = Clip::new(ClipId(id), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
        clip.events = events;
        track.slots[0].clip = Some(clip);
        project.tracks.push(track);
    }
    for id in 6..=9u64 {
        let mut track = Track::new(TrackId(id), "parameter", 1).with_probe();
        track.route = Route::single(project.main.id);
        track.set_probe_on(true);
        let output = &mut track.probe_mut().level_output;
        output.address = format!("/parameter/{id}");
        output.send_mode = SendMode::EveryFrame;
        project.tracks.push(track);
    }
    project
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() as f64 - 1.0) * p).round() as usize]
}

fn summary(label: &str, micros: &mut [f64]) -> String {
    micros.sort_by(f64::total_cmp);
    let mean = micros.iter().sum::<f64>() / micros.len() as f64;
    format!(
        "{label} mean {mean:7.0} us   p95 {:7.0} us   max {:7.0} us",
        percentile(micros, 0.95),
        micros.last().copied().unwrap_or(0.0)
    )
}

fn paint_meters(app: &App, strips: &[TrackId], renderer: &iced::Renderer) {
    let size = iced::Size::new(BOX_WIDTH, BOX_HEIGHT);
    for strip in strips {
        let face = face(app, *strip);
        let state = meter_state::state(
            app.project(),
            &meter_state::Reports::of(&app.snapshot),
            &app.meter_cleared,
            *strip,
        );
        let meter = match (face.score, face.bands) {
            (Some(score), _) => Meter::score(&app.theme, score, state),
            (None, Some(bands)) => Meter::bands(&app.theme, bands, state),
            (None, None) => Meter::new(&app.theme, face.marks, state),
        };
        let look = meter.look(&app.theme, State::default(), Interaction::Idle);
        let mut frame = Frame::new(renderer, app.theme.pixels, size);
        meter.paint(&mut frame, iced::Rectangle::with_size(size), &look);
        let _ = frame.into_geometry();
    }
}

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frame_cost_with_nine_strips_sending() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let project = nine_strips(receiver.addr().port());
    let renderer = crate::grid::test_renderer();
    println!(
        "\nnine strips sending, ten meters drawn, {TICKS} ticks at {CADENCE:?} after {WARM_UP:?}"
    );
    for (name, choice) in [
        ("Peak and flow  ", MeterChoice::PeakFlow),
        ("Address bands  ", MeterChoice::AddressBands),
        ("Score          ", MeterChoice::RasterScope),
    ] {
        let mut app = App::new(Engine::new(project.clone()).unwrap(), "240".into(), None);
        let _ = app.remote.set_meter(choice);
        crate::settings_pane::apply_meter(&app);
        let strips: Vec<TrackId> = (1..=9)
            .map(TrackId)
            .chain(std::iter::once(app.project().main.id))
            .collect();
        app.engine
            .execute(Command::LaunchScene { scene: SceneId(1) })
            .unwrap();
        app.engine.execute(Command::Play).unwrap();
        let warm = Instant::now();
        while warm.elapsed() < WARM_UP {
            let _ = update(&mut app, Message::Tick);
            std::thread::sleep(CADENCE);
        }
        let (mut ticks, mut paints, mut snapshots) = (Vec::new(), Vec::new(), Vec::new());
        let mut busiest = 0;
        for _ in 0..TICKS {
            let began = Instant::now();
            let started = Instant::now();
            let _ = app.engine.snapshot();
            snapshots.push(started.elapsed().as_secs_f64() * 1e6);
            let started = Instant::now();
            let _ = update(&mut app, Message::Tick);
            ticks.push(started.elapsed().as_secs_f64() * 1e6);
            let started = Instant::now();
            paint_meters(&app, &strips, &renderer);
            paints.push(started.elapsed().as_secs_f64() * 1e6);
            busiest = busiest.max(
                app.snapshot
                    .meters
                    .strips
                    .iter()
                    .map(|m| m.marks.len())
                    .max()
                    .unwrap_or(0),
            );
            if let Some(rest) = CADENCE.checked_sub(began.elapsed()) {
                std::thread::sleep(rest);
            }
        }
        let sent: u64 = app
            .snapshot
            .meters
            .strips
            .iter()
            .filter(|m| m.strip != app.project().main.id)
            .map(|m| m.events + m.parameters)
            .sum();
        app.engine.execute(Command::Stop).unwrap();
        println!("{name}: {sent} messages sent in all; the busiest strip held {busiest} marks");
        println!("  {}", summary("snapshot", &mut snapshots));
        println!("  {}", summary("tick    ", &mut ticks));
        println!("  {}", summary("paint   ", &mut paints));
    }
}

/// Ten strips as full as they get, sixteen busy addresses and "other" on each, held still: painting only.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frame_cost_with_ten_full_strips() {
    let mut project = Project::default();
    let strips: Vec<TrackId> = (1..=10).map(TrackId).collect();
    for id in &strips {
        project.tracks.push(Track::new(*id, "full", 0));
    }
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = app.remote.set_meter(MeterChoice::RasterScope);
    crate::meter_score::capture::hold(&mut app, "all");
    let renderer = crate::grid::test_renderer();
    let mut paints: Vec<f64> = (0..300)
        .map(|_| {
            let started = Instant::now();
            paint_meters(&app, &strips, &renderer);
            started.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    println!("\nten full strips: {}", summary("paint   ", &mut paints));
}
