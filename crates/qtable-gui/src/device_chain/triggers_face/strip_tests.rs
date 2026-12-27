//! What tells that a row fired and what came of it (decided 2026-12-23): its light, its tick in the strip,
//! and the mark of a fire that sent nothing. All of it comes from a real engine.
use super::foot_tests::scrolled;
use super::pad_tests::{Rig, rig};
use super::*;
use crate::device_chain::surface_face::message_tests::{drawn_under, write};
use iced::{Point, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, Clip, ClipId, LIVE_CLIP_PALETTE};
use std::time::{Duration, Instant};

const WHITE: [u8; 3] = [255; 3];
const ALERT: [u8; 3] = [231, 105, 66];
const SELECTED: [u8; 3] = [176, 221, 235];
/// From the device's top to the list's.
const LIST: f32 = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_INSET + detail::DEVICE_HEADING;

/// The rig with `count` rows, `/go 1`, Blackout and `/bang` the first of them, and in the track's first
/// slot a looped one-beat clip that hits the row `hit` at its start.
fn long(count: usize, expanded: bool, hit: Option<usize>) -> Rig {
    let mut rig = rig(expanded);
    let rows = (3..count).map(|n| qtable_engine::edit::NewTriggerRow::message(format!("/{n}")));
    let rows: Vec<_> = rows.collect();
    if !rows.is_empty() {
        let add = TriggersEdit::Add { before: None, rows };
        assert!(run(&mut rig.window.app, rig.id, add, None, "test"));
    }
    rig.keys = (list(&rig.window.app, rig.id).unwrap().1.entries.iter())
        .map(|row| row.key.clone())
        .collect();
    if let Some(hit) = hit {
        let mut project = rig.window.app.project().clone();
        let beat = BeatTime::from_beats(1).unwrap();
        let mut clip = Clip::new(ClipId(77), "Cues", beat, LIVE_CLIP_PALETTE[0]).unwrap();
        clip.events = vec![qtable_engine::model::Event {
            position: BeatTime::ZERO,
            definition: event(&rig, hit).into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        }];
        project.tracks[0].slots[0].clip = Some(clip);
        let app = &mut rig.window.app;
        app.engine = Engine::new(project).unwrap();
        app.snapshot = app.engine.snapshot();
    }
    rig
}

fn event(rig: &Rig, row: usize) -> EventRef {
    EventRef {
        device: rig.id,
        key: rig.keys[row].clone(),
    }
}

fn tick(rig: &mut Rig) {
    let _ = crate::update::update(&mut rig.window.app, Message::Tick);
}

/// Ticks until `done`, as the window does; false when it never comes.
fn ticks_until(rig: &mut Rig, done: impl Fn(&Rig) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        tick(rig);
        if done(rig) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn launch(rig: &mut Rig) {
    let track = list(&rig.window.app, rig.id).unwrap().0;
    let launch = Command::LaunchClip { track, slot: 0 };
    rig.window.app.engine.execute(launch).unwrap();
}

/// The colour at a point of the device, from its top left.
fn colour(app: &App, id: DeviceId, points: impl Iterator<Item = (f32, f32)>) -> Vec<[u8; 3]> {
    let (size, pixels) = drawn_under(app, id, mouse::Cursor::Unavailable);
    let at = |(x, y): (f32, f32)| {
        let at = ((y * 2.0) as usize * size.width as usize + (x * 2.0) as usize) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    };
    points.map(at).collect()
}

/// The left edge of the strip from its top, a colour a point. The ticks at rest don't reach it.
fn edge(app: &App, id: DeviceId) -> Vec<[u8; 3]> {
    let device = app.project().device(id).unwrap().1;
    let x = width(device) - detail::DEVICE_BODY_INSET - detail::TRIGGERS_STRIP_WIDTH + 0.5;
    let rows = 0..detail::TRIGGERS_LIST_HEIGHT as usize;
    colour(app, id, rows.map(|y| (x, LIST + y as f32 + 0.5)))
}

/// Where along the strip `ink` stands.
fn stands(app: &App, id: DeviceId, ink: [u8; 3]) -> Option<(usize, usize)> {
    let edge = edge(app, id);
    let near = |c: &[u8; 3]| c.iter().zip(ink).all(|(a, b)| a.abs_diff(b) <= 3);
    let first = edge.iter().position(near)?;
    Some((first, edge.iter().rposition(near).unwrap()))
}

/// The colour of row 1's outline: the middle of its left side and its top.
fn outline(app: &App, id: DeviceId) -> [[u8; 3]; 2] {
    let left = detail::DEVICE_BODY_INSET + 0.5;
    let points = [(left, LIST + 8.0), (left + 10.0, LIST + 0.5)];
    let seen = colour(app, id, points.into_iter());
    [seen[0], seen[1]]
}

#[test]
fn a_clips_hit_out_of_view_lights_its_row_and_its_tick() {
    let mut rig = long(50, false, Some(40));
    let (app, id) = (&rig.window.app, rig.id);
    assert_eq!(stands(app, id, WHITE), None);
    launch(&mut rig);
    let (track, hit) = (list(&rig.window.app, id).unwrap().0, event(&rig, 40));
    let lit = |rig: &Rig| (rig.window.app.event_feedback).lit(track, &hit, Instant::now());
    assert!(ticks_until(&mut rig, lit), "the clip's hit lights its row");
    // As it is at the flash, however long a picture takes.
    let later = Instant::now() + Duration::from_secs(60);
    rig.window.app.event_feedback.fired(track, hit, later);
    let white = stands(&rig.window.app, id, WHITE).expect("a white tick");
    // Row 41 of 50 stands at 94 to 96 of 118.
    assert!(white.0 >= 93 && white.1 <= 97, "{white:?}");
    assert!(white.1 - white.0 >= 2, "wide and three high: {white:?}");
    // A row a clip fires leaves the line at the foot as it is.
    assert!(foot::shown(&rig.window.app, id).is_none());
}

#[test]
fn a_press_lights_the_tick_too_and_it_fades() {
    let mut rig = long(50, false, None);
    let pad = rig.pad(2).center();
    rig.window.click(pad);
    let (app, id) = (&mut rig.window.app, rig.id);
    let (track, fired) = (
        list(app, id).unwrap().0,
        EventRef {
            device: id,
            key: rig.keys[2].clone(),
        },
    );
    assert!(app.event_feedback.lit(track, &fired, Instant::now()));
    // Half a second later it is a grey between the strip and white, and the row is itself again.
    app.event_feedback = Default::default();
    let before = edge(app, id);
    let half = Instant::now() - Duration::from_millis(500);
    app.event_feedback.fired(track, fired.clone(), half);
    let faded = edge(app, id);
    let changed: Vec<_> = (0..faded.len())
        .filter(|&y| faded[y] != before[y])
        .collect();
    assert!((3..=4).contains(&changed.len()), "{changed:?}");
    let [red, ..] = faded[changed[1]];
    assert!((100..240).contains(&red), "{red}");
    assert!(!app.event_feedback.lit(track, &fired, Instant::now()));
    app.event_feedback = Default::default();
    let past = Instant::now() - Duration::from_secs(1);
    app.event_feedback.fired(track, fired, past);
    assert_eq!(edge(app, id), before, "gone after a second");
}

#[test]
fn the_window_ticks_fast_while_a_light_fades_and_no_longer() {
    let mut rig = long(50, false, None);
    let app = &mut rig.window.app;
    app.fast_poll_until = None;
    let interval = crate::performance::tick_interval;
    assert_eq!(interval(app), Duration::from_millis(250));
    let track = list(app, rig.id).unwrap().0;
    let fired = EventRef {
        device: rig.id,
        key: rig.keys[40].clone(),
    };
    let now = Instant::now();
    app.event_feedback
        .fired(track, fired.clone(), now - Duration::from_millis(600));
    assert_eq!(interval(app), Duration::from_millis(33));
    app.event_feedback = Default::default();
    app.event_feedback
        .fired(track, fired.clone(), now - Duration::from_secs(1));
    assert_eq!(interval(app), Duration::from_millis(250));
    // A mark that stays keeps nothing awake.
    let block = list(app, rig.id).unwrap().1.entries[40].block.clone();
    app.event_feedback.sent_nothing(fired, block);
    assert_eq!(interval(app), Duration::from_millis(250));
}

/// Row 1 of a long list retyped to read the clip, and pressed with none playing.
fn failed(expanded: bool) -> Rig {
    let mut rig = long(50, expanded, Some(0));
    retype(&mut rig, 0, "/at {clip.phase}");
    let pad = rig.pad(0).center();
    rig.window.click(pad);
    assert!(ticks_until(&mut rig, marked), "the press sent nothing");
    rig
}

fn retype(rig: &mut Rig, row: usize, text: &str) {
    let (row, text) = (rig.keys[row].clone(), text.into());
    let edit = TriggersEdit::Change { row, text };
    let edit = ProjectEdit::EditTriggers {
        device: rig.id,
        edit,
    };
    crate::edit_actions::run_edit(&mut rig.window.app, Command::Edit(edit));
    tick(rig);
}

fn marked(rig: &Rig) -> bool {
    rig.window.app.event_feedback.failed(&event(rig, 0))
}

#[test]
fn a_fire_that_sent_nothing_outlines_the_pad_and_colours_its_tick() {
    for expanded in [false, true] {
        let mut rig = failed(expanded);
        // The flash over, the mark stays.
        let mark = list(&rig.window.app, rig.id).unwrap().1.entries[0].clone();
        rig.window.app.event_feedback = Default::default();
        let [side, top] = outline(&rig.window.app, rig.id);
        assert!(side != ALERT && top != ALERT);
        assert_eq!(stands(&rig.window.app, rig.id, ALERT), None);
        let row = event(&rig, 0);
        rig.window.app.event_feedback.sent_nothing(row, mark.block);
        assert_eq!(outline(&rig.window.app, rig.id), [ALERT; 2], "{expanded}");
        assert_eq!(stands(&rig.window.app, rig.id, ALERT), Some((0, 2)));
        // The status bar says why.
        let said = rig.window.app.status.message().unwrap_or_default();
        assert!(said.contains("skipped"), "{said}");
    }
}

#[test]
fn the_mark_stays_until_the_row_sends() {
    let mut rig = failed(false);
    // Another row's fire, another row's text, and time leave it.
    let other = rig.pad(1).center();
    rig.window.click(other);
    retype(&mut rig, 2, "/other 1");
    std::thread::sleep(Duration::from_millis(100));
    tick(&mut rig);
    assert!(marked(&rig));
    // The clip that hits it plays, and its hits have a phase to send.
    launch(&mut rig);
    assert!(ticks_until(&mut rig, |rig| !marked(rig)), "it sent");
}

#[test]
fn the_mark_goes_when_the_row_is_retyped_or_deleted() {
    let mut rig = failed(false);
    retype(&mut rig, 0, "/at 1");
    assert!(!marked(&rig));
    rig.window.undo();
    tick(&mut rig);
    assert!(!marked(&rig), "nor does undo bring it back");
    let mut rig = failed(false);
    let (id, row) = (rig.id, rig.keys[0].clone());
    remove(&mut rig.window.app, id, row);
    tick(&mut rig);
    assert!(!marked(&rig));
}

#[test]
fn a_clips_hit_that_sends_nothing_marks_its_row_again_and_again() {
    let mut rig = long(50, false, Some(40));
    retype(&mut rig, 40, "/at {1 / (set.tempo - set.tempo)}");
    launch(&mut rig);
    let hit = event(&rig, 40);
    let failed = |rig: &Rig| rig.window.app.event_feedback.failed(&hit);
    assert!(ticks_until(&mut rig, failed));
    // The report of the skipped line comes once a launch; the mark comes with each hit.
    rig.window.app.event_feedback = Default::default();
    assert!(ticks_until(&mut rig, failed));
}

#[test]
fn dragging_and_clicking_the_strip_scroll_and_fire_nothing() {
    for expanded in [false, true] {
        let mut rig = long(50, expanded, None);
        let pad = rig.pad(0);
        let device = rig.window.app.project().device(rig.id).unwrap().1;
        let strip = pad.x + width(device) - 2.0 * detail::DEVICE_BODY_INSET - 4.0;
        let at = |y: f32| Point::new(strip, pad.y + y);
        assert_eq!(scrolled(&mut rig).0, 0.0);
        // A click over a row's tick well below the thumb.
        rig.window.click(at(90.0));
        let (clicked, most) = scrolled(&mut rig);
        assert!(
            clicked > most / 2.0 && clicked < most,
            "{clicked} of {most}"
        );
        // The thumb, dragged up, and past the top.
        rig.press(at(90.0));
        rig.move_to(at(60.0));
        let dragged = scrolled(&mut rig).0;
        assert!(dragged > 0.0 && dragged < clicked, "{dragged}");
        rig.move_to(at(-40.0));
        rig.release(at(-40.0));
        assert_eq!(scrolled(&mut rig).0, 0.0);
        // The wheel over it.
        rig.move_to(at(30.0));
        assert_eq!(rig.window.app.info.id(), Id::TriggersStrip);
        let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 };
        rig.mouse(at(30.0), mouse::Event::WheelScrolled { delta });
        assert!(scrolled(&mut rig).0 > 0.0, "the wheel");
        assert_eq!(rig.sent(), [""; 0], "expanded {expanded}");
        assert_eq!(selected(&rig.window.app, rig.id), None);
    }
}

#[test]
fn the_strip_stands_only_beside_a_list_that_scrolls() {
    // Seven pads fit closed, and six rows open; the edge of a list that fits is a pad or the body.
    for (count, expanded, scrolls) in [(7, false, false), (8, false, true), (8, true, true)] {
        let rig = long(count, expanded, None);
        let edge = edge(&rig.window.app, rig.id);
        assert_eq!(
            edge[110] == [43; 3],
            scrolls,
            "{count} {expanded}: {:?}",
            edge[110]
        );
    }
}

#[test]
fn open_the_selected_rows_tick_takes_the_selection_colour() {
    let mut rig = long(50, true, None);
    assert_eq!(stands(&rig.window.app, rig.id, SELECTED), None);
    let (id, key) = (rig.id, rig.keys[25].clone());
    select(&mut rig.window.app, id, Some(key));
    let (from, to) = stands(&rig.window.app, rig.id, SELECTED).expect("its tick");
    // Row 26 of 50 stands half way.
    assert!(
        (57..=59).contains(&from) && to - from >= 2,
        "{from} to {to}"
    );
}

/// What the strip and the whole face take with 128 rows: `cargo test --release -p qtable-gui --features
/// dev-hooks strip_cost -- --ignored --nocapture`.
#[test]
#[ignore = "prints times"]
fn strip_cost() {
    use crate::control::pixels::Frame;
    use iced::advanced::widget::Tree;
    use iced::advanced::{Layout, layout, renderer};
    let median = |mut took: Vec<f64>| {
        took.sort_by(f64::total_cmp);
        took[took.len() / 2]
    };
    for expanded in [false, true] {
        for state in ["idle", "one row fading", "all fading and marked"] {
            let mut rig = long(128, expanded, None);
            let id = rig.id;
            let app = &mut rig.window.app;
            let track = list(app, id).unwrap().0;
            let marks = match state {
                "idle" => 0,
                "one row fading" => 1,
                _ => 128,
            };
            let later = Instant::now() + Duration::from_secs(60);
            for row in list(app, id)
                .unwrap()
                .1
                .entries
                .clone()
                .into_iter()
                .take(marks)
            {
                let event = EventRef {
                    device: id,
                    key: row.key,
                };
                app.event_feedback.fired(track, event.clone(), later);
                if marks > 1 {
                    app.event_feedback.sent_nothing(event, row.block);
                }
            }
            let app = &*app;
            let device = app.project().device(id).unwrap().1;
            let rows = view::rows_of(app, device, device.triggers().unwrap());
            let size = iced::Size::new(width(device), 189.0);
            let mut renderer = crate::grid::test_renderer();
            let (mut strip, mut face) = (Vec::new(), Vec::new());
            for _ in 0..200 {
                let start = Instant::now();
                let ticks = strip::Ticks::of(app, (id, device.triggers().unwrap(), true), rows);
                let mut frame = Frame::new(
                    &renderer,
                    crate::control::pixels::Pixels::UNFITTED,
                    iced::Size::new(9.0, 118.0),
                );
                ticks.paint(&mut frame);
                std::hint::black_box(frame.into_geometry());
                strip.push(start.elapsed().as_secs_f64() * 1e6);
                let start = Instant::now();
                let mut widget = view::view(app, device, crate::control_focus::View::Track);
                let mut tree = Tree::new(&widget);
                let limits = layout::Limits::new(iced::Size::ZERO, size);
                let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
                widget.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &iced::Theme::Dark,
                    &renderer::Style::default(),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &iced::Rectangle::with_size(size),
                );
                face.push(start.elapsed().as_secs_f64() * 1e6);
                use iced::advanced::Renderer as _;
                renderer.reset(iced::Rectangle::with_size(size));
            }
            println!(
                "expanded {expanded}, {state}: strip {:.0} us of the face's {:.0} us",
                median(strip),
                median(face)
            );
        }
    }
}

/// Pictures of the strip and the marks: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features
/// dev-hooks strip_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn strip_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    let shot = |rig: &Rig, name: &str| {
        let seen = drawn_under(&rig.window.app, rig.id, mouse::Cursor::Unavailable);
        write(seen, folder, name);
    };
    let fire = |rig: &mut Rig, row: usize, ago: i64| {
        let track = list(&rig.window.app, rig.id).unwrap().0;
        let row = event(rig, row);
        let now = Instant::now();
        let at = if ago < 0 {
            now + Duration::from_secs(60)
        } else {
            now - Duration::from_millis(ago as u64)
        };
        rig.window.app.event_feedback.fired(track, row, at);
    };
    let fail = |rig: &mut Rig, row: usize| {
        let block = list(&rig.window.app, rig.id).unwrap().1.entries[row]
            .block
            .clone();
        let row = event(rig, row);
        rig.window.app.event_feedback.sent_nothing(row, block);
    };
    for expanded in [false, true] {
        let open = if expanded { "-open" } else { "" };
        for count in [8, 16, 30, 50, 128] {
            let mut rig = long(count, expanded, None);
            rig.window.app.selection.devices.clear();
            shot(&rig, &format!("rows-{count}{open}"));
            fire(&mut rig, count * 2 / 3, -1);
            fail(&mut rig, 2);
            shot(&rig, &format!("rows-{count}{open}-fired-and-failed"));
        }
        let mut rig = long(50, expanded, None);
        rig.window.app.selection.devices.clear();
        for (ago, name) in [(-1, "0"), (500, "500"), (1000, "1000")] {
            rig.window.app.event_feedback = Default::default();
            fire(&mut rig, 11, ago);
            shot(&rig, &format!("fade{open}-{name}"));
        }
        let mut rig = long(16, expanded, None);
        rig.window.app.selection.devices.clear();
        crate::detail_switch::capture(&mut rig.window.app, "device-off");
        shot(&rig, &format!("off{open}"));
    }
    let mut rig = long(50, true, None);
    let (id, key) = (rig.id, rig.keys[4].clone());
    select(&mut rig.window.app, id, Some(key));
    shot(&rig, "selected-open");
}
