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

/// What the marks of moved controls cost: 256 sliders in sight, with no modulator in the set, with an LFO that
/// moves none of them, and with every one of them moved and standing elsewhere each frame. `moved_controls` runs it.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_of_moved_controls() {
    use crate::device_chain::lfo_face::tests::{moved, surface_with};
    use qtable_engine::scheduler::ModulatedValues;
    const CONTROLS: usize = 256;
    let in_sight = |window: Window| {
        // Half a pixel to the point: a picture wide enough for them all is wider than a card draws.
        let mut window = window.sized(Size::new(16_200.0, 700.0));
        window.renderer = gpu();
        window
    };
    let none = in_sight(Window::new(surface_with(CONTROLS).0));
    let [still, moving] = [0, CONTROLS].map(|rows| {
        let mut moved = moved(CONTROLS, rows);
        let app = &mut moved.window.app;
        app.snapshot.playing = true;
        app.snapshot.modulated = ModulatedValues {
            fields: moved.controls[..rows].into(),
            values: vec![0.0; rows],
        };
        in_sight(moved.window)
    });
    let mut windows = [("none", none), ("still", still), ("moving", moving)];
    println!("\n{TURNS} turns of {FRAMES} frames each; milliseconds, median (95th percentile)");
    for turn in 0..=TURNS {
        for (name, window) in &mut windows {
            let mut times: [Vec<f64>; 2] = Default::default();
            for at in 0..FRAMES {
                let values = window.app.snapshot.modulated.values.iter_mut();
                for (control, value) in values.enumerate() {
                    *value = ((at * 7 + control * 13) % 100) as f64 / 100.0;
                }
                let started = Instant::now();
                window.picture(0.5);
                let all = started.elapsed().as_secs_f64() * 1e3;
                let build = window.built.as_secs_f64() * 1e3;
                times[0].push(build);
                times[1].push(all - build);
            }
            // The first turn warms the caches up.
            if turn > 0 {
                let [(b, b95), (r, r95)] = times.map(|mut times| {
                    times.sort_by(f64::total_cmp);
                    (times[FRAMES / 2], times[FRAMES * 95 / 100])
                });
                println!(
                    "turn {turn}, {name:>6}: build {b:6.2} ({b95:6.2})   render {r:6.2} ({r95:6.2})"
                );
            }
        }
    }
}

/// A Surface of `count` sliders on the first track and an LFO that moves them all, in view.
fn on_a_moved_surface(app: &mut App, count: usize) -> qtable_engine::model::DeviceId {
    use crate::sidebar::modulation::tests::{run, surface};
    use qtable_engine::edit::{ModulationEdit, ProjectEdit};
    use qtable_engine::model::NewDevice;
    let track = app.project().tracks[0].id;
    let names: Vec<_> = (0..count).map(|at| format!("Slider {at}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    surface(app, track, "Many", &names);
    let targets = crate::device_chain::lfo_face::tests::controls_of(app);
    let (kind, at) = (NewDevice::Lfo, None);
    run(app, ProjectEdit::AddDevice { track, kind, at });
    let device = app.project().tracks[0].devices.last().unwrap().id;
    let edit = ModulationEdit::AddRows(targets);
    run(app, ProjectEdit::EditModulation { device, edit });
    boxes::send(
        app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    device
}

/// What the map layer's look at the whole window costs a redraw: a full grid with a Surface of 256 sliders under it,
/// each of them moved by an LFO that the Mod tab is about. `frames_with_a_row_selected` runs it.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_with_a_row_selected() {
    use iced::keyboard::{Event::ModifiersChanged, Modifiers};
    const SLIDERS: usize = 256;
    let states = [
        "no row",
        "a row",
        "no row, Command held",
        "no LFO, Command held",
    ];
    let mut windows = states.map(|state| {
        let mut window = full_grid();
        let lfo = on_a_moved_surface(&mut window.app, SLIDERS);
        let size = Size::new(2400.0, 1400.0);
        window.resize(size);
        boxes::send(&mut window.app, Message::WindowResized(size));
        let row = (state == "a row").then_some(1);
        crate::sidebar::modulation::open(&mut window.app, lfo, row);
        if state.starts_with("no LFO") {
            let let_go = crate::sidebar::modulation::Action::LetGo;
            let let_go = crate::sidebar::Action::Modulation(let_go);
            boxes::send(&mut window.app, Message::Sidebar(let_go));
        }
        boxes::send(&mut window.app, Message::Tick);
        if state.ends_with("held") {
            window.event(iced::Event::Keyboard(ModifiersChanged(Modifiers::COMMAND)));
        }
        window.app.snapshot.playing = true;
        (state, window)
    });
    println!(
        "\n{TURNS} turns of {FRAMES} frames each; milliseconds to build, median (95th percentile)"
    );
    for turn in 0..=TURNS {
        for (state, window) in &mut windows {
            let mut build: Vec<f64> = (0..FRAMES).map(|at| frame(window, at, 1.0).0).collect();
            build.sort_by(f64::total_cmp);
            // The first turn warms the caches up.
            if turn > 0 {
                let (middle, most) = (build[FRAMES / 2], build[FRAMES * 95 / 100]);
                println!("turn {turn}, {state:>20}: {middle:6.2} ({most:6.2})");
            }
        }
    }
}

/// What a script lit as it plays costs: a page of 32 rows, with Highlight on and off in turn. Every row's step shows,
/// and a quarter of the rows hit in each frame, so about half the page's messages fade at once. `frames_of_a_lit_script`
/// runs it.
///
/// wgpu waits for a Mac's card in sleeps of 1 ms, which hide a smaller difference, so the window takes forty heights in
/// turn, the same for both, and the means compare.
#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn frames_of_a_lit_script() {
    use crate::script_tab::pretend;
    use std::time::Duration;
    let mut arms = [true, false].map(|on| {
        let mut window = scripts::busy();
        let _ = window.app.remote.set_highlight_script(on);
        window.renderer = gpu();
        window
    });
    let (track, slot) = scenes::first_clip(&arms[0].app);
    let clip = arms[0].app.project().clip(track, slot).unwrap().id;
    // The rows' lines: every other has a second message under it.
    let lines: Vec<u16> = (0..32u16).map(|n| 1 + n + n.div_ceil(2)).collect();
    println!("\n{TURNS} turns of {FRAMES} frames each; milliseconds, mean: on, off");
    for turn in 0..=TURNS {
        let mut spent = [[0.0; 3]; 2];
        for frame in 0..FRAMES {
            let hits = lines.iter().enumerate().map(|(row, line)| {
                let ago = ((row + frame) % 16) as u64 * 33;
                (*line, (frame % 5) as u16, Duration::from_millis(ago))
            });
            let hits: Vec<_> = hits.collect();
            for (arm, window) in arms.iter_mut().enumerate() {
                window.resize(Size::new(1700.0, 1100.0 + (frame * 10) as f32));
                let started = Instant::now();
                pretend(&mut window.app, clip, BeatTime(frame as u64 * 64), &hits);
                let heard = started.elapsed().as_secs_f64() * 1e3;
                let started = Instant::now();
                window.picture(SCALE);
                let all = started.elapsed().as_secs_f64() * 1e3;
                let build = window.built.as_secs_f64() * 1e3;
                for (sum, one) in spent[arm].iter_mut().zip([heard, build, all - build]) {
                    *sum += one / FRAMES as f64;
                }
            }
        }
        // The first turn warms the caches up.
        if turn > 0 {
            let [on, off] = spent;
            println!(
                "turn {turn}: hearing {:.3}, {:.3}   build {:.3}, {:.3}   render {:.2}, {:.2}",
                on[0], off[0], on[1], off[1], on[2], off[2]
            );
        }
    }
}
