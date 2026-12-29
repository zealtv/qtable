//! A measurement, not a check: what a frame of a full Session grid costs at each zoom, drawn off screen by the
//! renderer the app uses. Run by hand, in release, because a debug build says nothing about speed:
//!
//! ```text
//! cargo test -p qtable-gui --features dev-hooks --release theme_pictures::frame_cost -- --ignored --nocapture
//! ```
//!
//! Every slot in sight holds a clip and every track plays, in a window of 1700 x 980 points of a Retina
//! screen, so a smaller zoom shows more of them. The play positions move between frames. Each frame takes two
//! times:
//!
//! - **build**: the view, its layout and its drawing into the renderer's lists;
//! - **render**: handing those to the card, drawing them, and reading the picture back. The app on screen
//!   doesn't read back, and it waits for the screen, which this doesn't. The reading costs the same at every zoom,
//!   since the picture is one size.
//!
//! The zooms take turns, so that a machine that slows down slows all of them. Not in it: the engine, which is
//! stopped, meters that move, the Detail View's faces, and a frame's way to the screen.
use super::*;
use qtable_engine::engine::Engine;
use qtable_engine::model::{Clip, ClipId, LIVE_CLIP_PALETTE, Project, Scene, SceneId, Track};
use std::time::Instant;

const ON_SCREEN: Size = Size::new(1700.0, 980.0);
const TRACKS: u64 = 26;
const SCENES: u64 = 44;
const TURNS: usize = 5;
const FRAMES: usize = 40;

fn full_grid() -> Window {
    let mut project = Project {
        scenes: (1..=SCENES)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("Scene {id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    for id in 1..=TRACKS {
        let mut track = Track::new(TrackId(id), format!("Track {id}"), SCENES as usize);
        for (row, slot) in track.slots.iter_mut().enumerate() {
            let clip = ClipId(id * 1000 + row as u64);
            let colour = LIVE_CLIP_PALETTE[(id as usize * 5 + row) % LIVE_CLIP_PALETTE.len()];
            slot.clip =
                Some(Clip::new(clip, format!("Clip {row}"), BeatTime(3840), colour).unwrap());
        }
        project.tracks.push(track);
    }
    let mut window = Window::new(App::new(
        Engine::new(project).unwrap(),
        "120.00".into(),
        None,
    ));
    boxes::send(&mut window.app, Message::Tick);
    window.app.snapshot.playing = true;
    window.renderer = gpu();
    window
}

fn frame(window: &mut Window, at: usize, scale: f32) -> (f64, f64) {
    window.app.tick_count = at as _;
    for (track, playing) in window.app.snapshot.tracks.iter_mut().enumerate() {
        let through = ((at * 7 + track * 13) % 100) as f64 / 100.0;
        playing.playing_slot = Some(track % 8);
        playing.play_position_beats = Some(through as _);
        playing.pass_progress = Some(through as _);
    }
    let started = Instant::now();
    window.picture(scale);
    let all = started.elapsed().as_secs_f64() * 1e3;
    let build = window.built.as_secs_f64() * 1e3;
    (build, all - build)
}

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_of_a_full_grid_at_each_zoom() {
    let zooms = [75, 100, 150];
    let mut windows = zooms.map(|percent| {
        let zoom = crate::zoom::Zoom::of_percent(percent).unwrap();
        let mut window = full_grid();
        let _ = window.app.remote.set_zoom(zoom);
        let size = ON_SCREEN * (1.0 / zoom.factor());
        window.resize(size);
        boxes::send(&mut window.app, Message::WindowResized(size));
        crate::zoom::on_screen(&mut window.app, SCALE);
        let scale = SCALE * zoom.factor();
        for at in 0..10 {
            frame(&mut window, at, scale);
        }
        (window, scale)
    });
    let middle = |times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() * 95 / 100])
    };
    println!("\n{TURNS} turns of {FRAMES} frames each; milliseconds, median (95th percentile)");
    for turn in 1..=TURNS {
        for (percent, (window, scale)) in zooms.iter().zip(&mut windows) {
            let (mut build, mut render): (Vec<_>, Vec<_>) =
                (0..FRAMES).map(|at| frame(window, at, *scale)).unzip();
            let ((b, b95), (r, r95)) = (middle(&mut build), middle(&mut render));
            println!(
                "turn {turn}, {percent:3} %: build {b:6.2} ({b95:6.2})   render {r:6.2} ({r95:6.2})"
            );
        }
    }
}

/// What drawing many clipped canvases costs: forty pads in sight at once, each worked out anew every frame.
/// `forty_pads` in place of the name above runs it.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_of_forty_pads() {
    frames_of(scenes::many_pads(40, |_, _| {}));
}

/// The same for forty colour pickers, whose fields and strips are gradients. `forty_pickers` runs it.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_of_forty_pickers() {
    frames_of(scenes::many_pickers(40));
}

fn frames_of(window: Window) {
    let mut window = window.sized(Size::new(5200.0, 700.0));
    window.renderer = gpu();
    println!("\n{TURNS} turns of {FRAMES} frames each; milliseconds, median");
    for turn in 0..=TURNS {
        let (mut build, mut render): (Vec<_>, Vec<_>) = (0..FRAMES)
            .map(|_| {
                let started = Instant::now();
                window.picture(1.0);
                let all = started.elapsed().as_secs_f64() * 1e3;
                let build = window.built.as_secs_f64() * 1e3;
                (build, all - build)
            })
            .unzip();
        build.sort_by(f64::total_cmp);
        render.sort_by(f64::total_cmp);
        // The first turn warms the caches up.
        if turn > 0 {
            let (build, render) = (build[FRAMES / 2], render[FRAMES / 2]);
            println!("turn {turn}: build {build:6.2}   render {render:6.2}");
        }
    }
}
