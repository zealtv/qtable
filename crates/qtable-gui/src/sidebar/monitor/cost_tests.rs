//! A measurement, not a check: what a tick and a rebuilt window cost with the Monitor view
//! closed, on its table and on its log, beside a Monitor device open in Device View. Run by hand,
//! in release, with nothing else running; it takes about a minute:
//!
//! ```text
//! cargo test -p qtable-gui --features dev-hooks --release monitor::cost -- --ignored --nocapture
//! ```
//!
//! The large Particles example streams 64 points while sixteen clip tracks hit 256 addresses, all
//! to a local receiver. The states take turns, so a drift in the machine falls on all of them.
//! **tick** is `update(Message::Tick)`; **view** builds the whole window and lays it out on the
//! test renderer, without the GPU's part.
use super::*;
use crate::messages::Message;
use iced::advanced::{layout, widget::Tree};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{Event as Hit, *};
use std::time::Duration;

const CADENCE: Duration = Duration::from_millis(33);
const ROUNDS: usize = 4;
const TICKS: usize = 75;
/// Ticks at the start of each turn that are not counted: the log fills again.
const LEAD: usize = 30;
const STATES: [&str; 4] = ["closed", "table", "log", "device"];

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

/// The example with its Outputs sent to `port`, sixteen hit tracks added, and the slot of its
/// 64-point clip.
fn project(port: u16) -> (Project, usize) {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/particles-large-groups.qtable");
    let mut project = qtable_engine::file::load(example).unwrap();
    for output in &mut project.outputs {
        output.destination_mut().unwrap().port = port;
    }
    let stream = project.tracks[0]
        .slots
        .iter()
        .position(|slot| {
            slot.clip
                .as_ref()
                .is_some_and(|c| c.name == "Drift 64 points")
        })
        .expect("the example's 64-point clip");
    let out = project.outputs[0].id;
    for id in 501..=516u64 {
        let mut track = Track::new(TrackId(id), format!("hits {id}"), project.scenes.len());
        track.route = Route::single(out);
        let mut clip = Clip::new(ClipId(id), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
        for step in 0..16u64 {
            let definition = track.ensure_event(
                &mut project.definitions,
                OscAddress::Relative(format!("/hits/{id}/{step}")),
                &[],
                || DeviceId(id),
            );
            clip.events.push(Hit {
                position: BeatTime(step * 240),
                definition: definition.into(),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            });
        }
        track.slots[stream].clip = Some(clip);
        project.tracks.push(track);
    }
    project.validate().unwrap();
    (project, stream)
}

fn summary(micros: &mut [f64]) -> String {
    micros.sort_by(f64::total_cmp);
    let at = |share: f64| micros[((micros.len() - 1) as f64 * share) as usize];
    format!(
        "p50 {:6.0}  p95 {:6.0}  max {:6.0} us",
        at(0.5),
        at(0.95),
        at(1.0)
    )
}

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn tick_and_view_cost_in_each_state() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let (project, slot) = project(receiver.addr().port());
    let scene = project.scenes[slot].id;
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let main = app.project().main.id;
    let select_main =
        crate::grid::Action::SelectColumn(crate::selection::ColumnOwner::Track(main), None);
    send(&mut app, Message::Grid(select_main));
    let edit = |edit| Command::Edit(edit);
    let monitor = ProjectEdit::AddDevice {
        track: main,
        kind: NewDevice::Monitor,
        at: None,
    };
    assert!(crate::edit_actions::run_edit(&mut app, edit(monitor)));
    let device = app.project().main.devices.last().unwrap().id;
    let expand = ProjectEdit::SetDeviceExpanded {
        device,
        expanded: true,
    };
    assert!(crate::edit_actions::run_edit(&mut app, edit(expand)));
    app.engine.execute(Command::LaunchScene { scene }).unwrap();
    app.engine.execute(Command::Play).unwrap();

    let renderer = crate::grid::test_renderer();
    let window = Size::new(1440.0, 900.0);
    let mut ticks: [Vec<f64>; 4] = Default::default();
    let mut views: [Vec<f64>; 4] = Default::default();
    let mut seen = [(0, 0); 4];
    for round in 0..ROUNDS {
        for turn in 0..STATES.len() {
            let at = (turn + round) % STATES.len();
            let state = STATES[at];
            let shown = matches!(state, "table" | "log");
            app.chrome.browser_open = shown;
            app.sidebar.view = ColumnView::Monitor;
            app.sidebar.monitor.settings.view = match state {
                "log" => MonitorView::Log,
                _ => MonitorView::Table,
            };
            // The device reads only while it is on the shown chain and on.
            app.chrome.detail_open = state == "device";
            for tick in 0..LEAD + TICKS {
                let began = Instant::now();
                send(&mut app, Message::Tick);
                let ticked = began.elapsed();
                let started = Instant::now();
                let mut element = crate::view::view(&app);
                let mut tree = Tree::new(&element);
                let limits = layout::Limits::new(Size::ZERO, window);
                let _ = element
                    .as_widget_mut()
                    .layout(&mut tree, &renderer, &limits);
                let viewed = started.elapsed();
                if tick >= LEAD {
                    ticks[at].push(ticked.as_secs_f64() * 1e6);
                    views[at].push(viewed.as_secs_f64() * 1e6);
                }
                drop(element);
                if let Some(rest) = CADENCE.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            let feed = match state {
                "device" => app.monitors.get(device).map(|watch| &watch.feed),
                _ => Some(&app.sidebar.monitor.watch.feed),
            };
            seen[at] = feed.map_or((0, 0), |feed| (feed.rows.len(), feed.log.len()));
        }
    }
    println!("\n{ROUNDS} turns of {TICKS} ticks each, {CADENCE:?} apart");
    for (at, state) in STATES.into_iter().enumerate() {
        let (rows, lines) = seen[at];
        println!("{state:7} {rows:4} rows {lines:4} lines");
        println!("  tick {}", summary(&mut ticks[at]));
        println!("  view {}", summary(&mut views[at]));
    }
    println!("dropped by the log in all: {}", app.engine.sent_dropped());
}
