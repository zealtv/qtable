//! The span in the whole window: a hand on its ends and its bar, the keyboard, its figures, Map Mode.
use super::super::message_tests::{picture, write};
use super::super::xy::tests::{Pad, act, captured, lanes_of, pad};
use super::*;
use crate::control::span as control;
use crate::control_focus::View;
use crate::map_mode;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Point, mouse};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{FieldType, JointControl, JointLane, OscArgument, SendMode};
use qtable_engine::scheduler::AutomationState;

/// A closed Surface with one parameter of `names`, 0 to 1, whose first two are a span holding `ends`.
fn span_of(names: &[&str], ends: [f64; 2]) -> Pad {
    let mut span = pad(names);
    let (entry, fields) = span.fields();
    for (field, default) in fields.iter().zip([0.0, 1.0]) {
        span.define(DefinitionEdit::SetFieldDefault {
            entry: entry.clone(),
            field: field.key.clone(),
            default: OscArgument::Float(default),
        });
    }
    span.define(DefinitionEdit::SetFieldJoint {
        entry,
        field: fields[0].key.clone(),
        joint: Some(JointControl::new(JointKind::Span, 2)),
    });
    holds(&mut span, ends);
    span
}

fn span(ends: [f64; 2]) -> Pad {
    span_of(&["lo", "hi"], ends)
}

fn holds(span: &mut Pad, ends: [f64; 2]) {
    let key = first(span);
    let [low, high] = ends;
    let app = &mut span.window.app;
    play(
        app,
        key.clone(),
        Set::Slide {
            low: 0.0,
            width: 0.0,
        },
        true,
    );
    play(app, key.clone(), Set::High(high), true);
    play(app, key, Set::Low(low), true);
    crate::gesture_steps::boundary(app);
    span.close_to(ends);
}

fn first(span: &Pad) -> FaceField {
    let (entry, fields) = span.fields();
    FaceField {
        device: span.id,
        entry,
        field: fields[0].key.clone(),
        parameter: true,
    }
}

/// The point `x` of the way along the well, low enough on it to miss the figures.
fn at(span: &Pad, x: f32) -> Point {
    let b = span.bounds();
    Point::new(b.x + 1.0 + x * (b.width - 2.0), b.y + b.height - 3.0)
}

fn to(span: &mut Pad, position: Point) {
    span.window.cursor = position;
    span.hand(mouse::Event::CursorMoved { position });
}

fn press(span: &mut Pad, x: f32) {
    span.window.rest();
    let position = at(span, x);
    to(span, position);
    span.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
}

/// Press at `from`, by `via` to `end`, and let go.
fn drag(span: &mut Pad, from: f32, way: &[f32]) {
    press(span, from);
    for &x in way {
        let position = at(span, x);
        to(span, position);
    }
    span.let_go();
}

#[test]
fn an_end_drags_alone_stops_at_the_other_and_is_one_undo_step() {
    let mut span = span([0.2, 0.6]);
    drag(&mut span, 0.2, &[0.25, 0.3, 0.4]);
    span.close_to([0.4, 0.6]);
    assert_eq!(span.value(1), 0.6, "high stays");
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
    drag(&mut span, 0.2, &[0.5, 0.9]);
    assert_eq!(span.place(), [0.6, 0.6], "stopped, not crossed");
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
    drag(&mut span, 0.6, &[0.3, 0.05]);
    assert_eq!(span.place(), [0.2, 0.2]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
}

#[test]
fn the_bar_slides_both_ends_keeps_the_width_and_is_one_undo_step() {
    let mut span = span([0.2, 0.6]);
    drag(&mut span, 0.4, &[0.45, 0.6]);
    span.close_to([0.4, 0.8]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
    drag(&mut span, 0.4, &[0.9, 1.4]);
    span.close_to([0.6, 1.0]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
    drag(&mut span, 0.4, &[0.1, -0.5]);
    span.close_to([0.0, 0.4]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
}

#[test]
fn a_press_alone_changes_nothing_and_a_double_click_brings_the_defaults() {
    let mut span = span([0.2, 0.6]);
    for x in [0.2, 0.4, 0.6] {
        press(&mut span, x);
        span.let_go();
        assert_eq!(span.place(), [0.2, 0.6]);
    }
    press(&mut span, 0.4);
    span.let_go();
    span.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
    span.let_go();
    assert_eq!(span.place(), [0.0, 1.0]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
}

#[test]
fn whole_numbers_keep_their_width_as_they_slide() {
    let mut span = span([0.0, 1.0]);
    let (entry, fields) = span.fields();
    let field = fields[0].key.clone();
    span.define(DefinitionEdit::SetFieldRange {
        entry: entry.clone(),
        field: field.clone(),
        range: Some([0.0, 10.0]),
    });
    span.define(DefinitionEdit::SetFieldType {
        entry,
        field,
        value_type: FieldType::Int,
    });
    let key = first(&span);
    play(&mut span.window.app, key.clone(), Set::High(0.5), true);
    play(&mut span.window.app, key, Set::Low(0.2), true);
    crate::gesture_steps::boundary(&mut span.window.app);
    assert_eq!(span.place(), [2.0, 5.0]);
    press(&mut span, 0.35);
    for step in 0..=60 {
        let position = at(&span, 0.35 + step as f32 / 60.0);
        to(&mut span, position);
        let [low, high] = span.place();
        assert_eq!(high - low, 3.0, "{low} {high}");
    }
    span.let_go();
    assert_eq!(span.place(), [7.0, 10.0]);
    assert_eq!(span.undos_to([2.0, 5.0]), 1);
}

#[test]
fn the_arrows_move_what_the_press_took() {
    let mut span = span([0.2, 0.6]);
    let step = |span: &mut Pad, x, key| {
        press(span, x);
        span.let_go();
        span.window.chord(Key::Named(key), Modifiers::NONE);
        let now = span.place();
        assert_eq!(span.undos_to([0.2, 0.6]), 1);
        now
    };
    assert_eq!(step(&mut span, 0.2, Named::ArrowUp), [0.21, 0.6]);
    assert_eq!(step(&mut span, 0.6, Named::ArrowDown), [0.2, 0.59]);
    assert_eq!(step(&mut span, 0.4, Named::ArrowUp), [0.21, 0.61]);
    // An end stops at the other, and a slide at the range.
    holds(&mut span, [0.6, 0.6]);
    press(&mut span, 0.59);
    span.let_go();
    span.window
        .chord(Key::Named(Named::ArrowUp), Modifiers::NONE);
    assert_eq!(span.place(), [0.6, 0.6]);
    holds(&mut span, [0.0, 0.6]);
    press(&mut span, 0.3);
    span.let_go();
    span.window
        .chord(Key::Named(Named::ArrowDown), Modifiers::NONE);
    assert_eq!(span.place(), [0.0, 0.6]);
}

#[test]
fn a_digit_opens_the_end_pressed_last_and_tab_goes_to_the_other() {
    for (x, end) in [(0.2, 0), (0.6, 1), (0.4, 0)] {
        let mut span = span([0.2, 0.6]);
        press(&mut span, x);
        span.let_go();
        span.window.type_text("0.5");
        assert_eq!(span.typed(), Some((end, "0.5".into())), "after {x}");
        span.window.key(Key::Named(Named::Tab));
        let mut now = [0.2, 0.6];
        now[end] = 0.5;
        assert_eq!(span.place(), now);
        span.window.type_text("0.55");
        assert_eq!(span.typed(), Some((1 - end, "0.55".into())));
        span.window.key(Key::Named(Named::Enter));
        // Low typed past high stops there.
        now[1 - end] = if end == 0 { 0.55 } else { 0.5 };
        assert_eq!(span.place(), now);
        assert_eq!(span.typed(), None);
    }
}

#[test]
fn a_click_on_a_figure_selects_it_and_a_drag_from_there_plays_the_bar() {
    let mut span = span([0.0, 1.0]);
    // Both figures stand on the bar.
    let b = span.bounds();
    let figure = Point::new(b.x + 14.0, b.center_y());
    let high = ControlId::field(View::Track, span.draft(1));
    let low = ControlId::field(View::Track, span.draft(0));
    span.window.rest();
    span.window.click(figure);
    assert!(span.window.app.control_focus.has(low));
    assert_eq!(span.place(), [0.0, 1.0]);
    span.window.type_text("0.25");
    assert_eq!(span.typed(), Some((0, "0.25".into())));
    span.window.key(Key::Named(Named::Enter));
    assert_eq!(span.place(), [0.25, 1.0]);
    // The high figure still stands on the bar, and a drag that starts there slides it.
    span.window.rest();
    to(&mut span, Point::new(b.x + b.width - 14.0, b.center_y()));
    span.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
    let left = Point::new(b.x + b.width - 34.0, b.center_y());
    to(&mut span, left);
    span.let_go();
    assert!(!span.window.app.control_focus.has(high));
    let [low, high] = span.place();
    assert!(
        low < 0.1 && (high - low - 0.75).abs() < 0.011,
        "{low} {high}"
    );
}

/// Where each figure of the span's own values stands in the window.
fn figures(span: &Pad) -> [Rectangle; 2] {
    let fields = span.fields().1;
    let held = |at| span.window.app.project().field(&span.reference(at));
    let value = [0, 1].map(|at| held(at).unwrap().value);
    let b = span.bounds();
    let shown = Span {
        ends: value,
        nudge: Nudge::NORMALIZED,
        clip: None,
        figures: std::array::from_fn(|at| collapsed::display(&fields[at], value[at])),
        drawn: [true; 2],
        room: control::figure_room(&fields[0]),
        moved: [None; 2],
    };
    let places = shown.figure_places(Rectangle::with_size(b.size()));
    places.map(|figure| figure.area + iced::Vector::new(b.x, b.y))
}

/// Windows at which one of the figures used to go missing, and others.
const WINDOWS: [[f64; 2]; 9] = [
    [0.176, 0.806],
    [0.2281, 0.55],
    [0.2755, 0.55],
    [0.4605, 0.735],
    [0.5146, 0.71],
    [0.3, 0.65],
    [0.0, 1.0],
    [0.0, 0.05],
    [0.95, 1.0],
];

#[test]
fn a_figure_can_be_clicked_and_typed_into_wherever_the_ends_are() {
    for ends in WINDOWS {
        for at in 0..2 {
            let mut span = span(ends);
            let figure = figures(&span)[at].center();
            span.window.rest();
            span.window.click(figure);
            let id = ControlId::field(View::Track, span.draft(at));
            assert!(span.window.app.control_focus.has(id), "{ends:?} {at}");
            let mut now = ends;
            now[at] = [ends[0] / 2.0, (ends[1] + 1.0) / 2.0][at];
            span.window.type_text(&now[at].to_string());
            span.window.key(Key::Named(Named::Enter));
            span.close_to(now);
        }
    }
}

/// The first click selects the figure and puts its box there; the second still makes the pair. The other end
/// stays, where the bar's double click brings both back.
#[test]
fn a_double_click_on_a_figure_resets_its_own_end() {
    for ends in WINDOWS {
        for at in 0..2 {
            let mut span = span(ends);
            let figure = figures(&span)[at].center();
            span.window.rest();
            span.window.click(figure);
            span.window.click(figure);
            let mut now = ends;
            now[at] = [0.0, 1.0][at];
            span.close_to(now);
            assert_eq!(span.typed(), None);
            // One undo step, and again on the box that is there now.
            if now != ends {
                span.window.undo();
            }
            span.close_to(ends);
            span.window.rest();
            let figure = figures(&span)[at].center();
            span.window.click(figure);
            span.window.click(figure);
            span.close_to(now);
        }
    }
}

#[test]
fn an_end_overrides_its_argument_alone_and_stops_where_the_clip_has_the_other() {
    let mut span = span([0.2, 0.6]);
    press(&mut span, 0.2);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let following = |value| Some((value, AutomationState::Following, None));
    span.automation([following(0.2), following(0.4)]);
    // One move: the edit it makes brings the engine's own report, which knows no clip.
    let position = at(&span, 0.8);
    to(&mut span, position);
    span.let_go();
    assert_eq!(span.value(0), 0.4, "at the clip's high, not the stored one");
    assert_eq!(span.value(1), 0.6, "high is the clip's still");
}

#[test]
fn the_clips_ring_stands_in_order_as_what_is_sent_does() {
    let mut span = span([0.2, 0.6]);
    let (following, taken) = (AutomationState::Following, AutomationState::Overridden);
    let ends = [0, 1].map(|at| Some(span.reference(at)));
    let mut ring = |states, value| {
        span.automation(states);
        clips_band(&span.window.app, &ends, value)
    };
    let held = |value, clip| Some((value, taken, Some(clip)));
    // A clip that moves low alone stops at the high that stands, and the other way round.
    assert_eq!(ring([held(0.2, 0.8), None], [0.2, 0.6]), Some([0.6, 0.6]));
    assert_eq!(ring([None, held(0.6, 0.1)], [0.2, 0.6]), Some([0.2, 0.2]));
    // One that moves both sends the band between them, whichever a hand holds.
    let both = [held(0.2, 0.8), held(0.6, 0.3)];
    assert_eq!(ring(both, [0.2, 0.6]), Some([0.3, 0.8]));
    let one = [held(0.2, 0.8), Some((0.5, following, None))];
    assert_eq!(ring(one, [0.2, 0.5]), Some([0.5, 0.8]));
    assert_eq!(ring([Some((0.2, following, None)), None], [0.2, 0.6]), None);
}

#[test]
fn an_on_release_span_sends_when_let_go() {
    let mut span = span([0.2, 0.6]);
    let (key, _) = span.fields();
    let mode = SendMode::OnRelease;
    span.define(DefinitionEdit::SetParameterSendMode { key, mode });
    press(&mut span, 0.4);
    let position = at(&span, 0.6);
    to(&mut span, position);
    assert_eq!(span.place(), [0.2, 0.6], "not yet");
    span.let_go();
    span.close_to([0.4, 0.8]);
    assert_eq!(span.undos_to([0.2, 0.6]), 1);
}

#[test]
fn map_mode_coming_on_ends_a_drag_and_a_held_arrow_as_letting_go_does() {
    // Its list comes in the Browser's place, or beside a face that had the window's whole width.
    for browser_open in [true, false] {
        let mut span = span([0.2, 0.6]);
        span.window.app.chrome.browser_open = browser_open;
        let (key, _) = span.fields();
        let mode = SendMode::OnRelease;
        span.define(DefinitionEdit::SetParameterSendMode { key, mode });
        let map_mode = |span: &mut Pad| {
            map_mode::update(&mut span.window.app, map_mode::Action::Toggle);
        };
        press(&mut span, 0.4);
        let position = at(&span, 0.6);
        to(&mut span, position);
        assert_eq!(span.place(), [0.2, 0.6], "not yet");
        map_mode(&mut span);
        span.let_go();
        span.close_to([0.4, 0.8]);
        assert!(span.window.app.parameter_gesture.is_empty());
        map_mode(&mut span);
        let from = span.place();
        press(&mut span, 0.4);
        span.let_go();
        span.window.hold(Key::Named(Named::ArrowUp));
        assert_eq!(span.place(), from, "not yet");
        map_mode(&mut span);
        span.let_go();
        assert_eq!(span.place(), [0.41, from[1]]);
    }
}

#[test]
fn map_mode_picks_low_the_slide_and_high_by_the_third() {
    let mut span = span([0.2, 0.6]);
    map_mode::update(&mut span.window.app, map_mode::Action::Toggle);
    let [low, high] = [0, 1].map(|at| ControlRef::Argument(span.reference(at)));
    let slide = ControlRef::Handle {
        control: span.reference(0),
        handle: Handle::Slide,
    };
    let parts = [low, slide, high];
    let marks = map_mode::marks(&span.window.app);
    let names = parts.each_ref().map(|part| marks[part].name);
    assert_eq!(names, ["Low", "Slide", "High"]);
    let thirds = control::thirds(span.bounds().size());
    for (third, part) in thirds.into_iter().zip(parts) {
        let b = span.bounds();
        span.window.rest();
        span.window
            .click(third.center() + iced::Vector::new(b.x, b.y));
        assert_eq!(span.window.app.map_mode.selected_control, Some(part));
    }
    drag(&mut span, 0.4, &[0.6]);
    assert_eq!(span.place(), [0.2, 0.6], "no gesture acts");
}

#[test]
fn capture_and_the_menu_take_both_ends() {
    let mut span = span([0.2, 0.6]);
    let both = vec![span.reference(0), span.reference(1)];
    assert_eq!(
        parameter_gesture::played_with(&span.window.app, &both[1]),
        both
    );
    let clip = captured(&mut span, 1);
    let lanes = lanes_of(&span, clip);
    // A new span has one lane, which holds both.
    let joint = span.fields().1[0].joint.clone().unwrap();
    assert_eq!((joint.lane, lanes.len()), (JointLane::One, 1));
    let points = &lanes[0].points;
    assert!(
        points.iter().all(|point| point.rest.len() == 1),
        "{points:?}"
    );
}

/// The editor's row has room for all that a span adds to it.
#[test]
fn a_spans_settings_leave_remove_its_width() {
    let mut row = span_of(&["lo", "hi", "gain"], [0.3, 0.65]);
    crate::device_chain::press_fold(&mut row.window.app, row.id);
    let widths = [2, 0, 1].map(|at| {
        let part = super::super::display::Part::Argument(row.fields().1[at].key.clone());
        act(&mut row.window.app, Action::SelectPart(row.id, part));
        let mut widget = crate::view::view(&row.window.app);
        let size = row.window.size();
        let shown = crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        let remove = |id: &ControlId| format!("{id:?}").contains("\"remove\"");
        let found = shown.iter().find(|(id, _)| remove(id));
        found.expect("Remove is shown").1.width
    });
    assert_eq!(widths, [widths[0]; 3]);
}

#[test]
fn a_spans_settings_say_how_a_clip_automates_it() {
    let mut row = span_of(&["lo", "hi", "gain"], [0.3, 0.65]);
    crate::device_chain::press_fold(&mut row.window.app, row.id);
    let offered = [0, 2].map(|at| {
        let part = super::super::display::Part::Argument(row.fields().1[at].key.clone());
        act(&mut row.window.app, Action::SelectPart(row.id, part));
        let mut widget = crate::view::view(&row.window.app);
        let size = row.window.size();
        let shown = crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        let lane = |id: &ControlId| format!("{id:?}").contains("\"lane\"");
        shown.iter().any(|(id, _)| lane(id))
    });
    assert_eq!(offered, [true, false]);
}

/// Pictures with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks
/// span_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn span_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    for (theme, name) in [
        (crate::control::LIVE_DARK, "dark"),
        (crate::control::LIVE_LIGHT, "light"),
    ] {
        let draw = |span: &mut Pad, state: &str| {
            span.window.app.theme = theme;
            let name = format!("span-{name}-{state}");
            picture(&span.window.app, span.id, folder, &name);
        };
        let live = |span: &mut Pad, state: &str| {
            span.window.app.theme = theme;
            let b = span.bounds();
            let window = span.window.picture(2.0);
            let across = span.window.size().width as usize * 2;
            let (x, y) = (b.x as usize * 2 - 8, b.y as usize * 2 - 8);
            let size = Size::new(b.width as u32 * 2 + 16, b.height as u32 * 2 + 16);
            let rows = (y..y + size.height as usize).map(|row| (row * across + x) * 4);
            let cut = rows.flat_map(|at| window[at..at + size.width as usize * 4].to_vec());
            write(
                (size, cut.collect()),
                folder,
                &format!("span-{name}-{state}"),
            );
        };
        let mut alone = span([0.3, 0.65]);
        draw(&mut alone, "new");
        press(&mut alone, 0.65);
        live(&mut alone, "held-end");
        alone.let_go();
        press(&mut alone, 0.5);
        live(&mut alone, "held-bar");
        alone.let_go();
        live(&mut alone, "selected");
        alone.window.type_text("0.25");
        live(&mut alone, "typed");
        alone.window.key(Key::Named(Named::Tab));
        live(&mut alone, "tabbed");
        alone.window.key(Key::Named(Named::Escape));
        alone.window.app.control_focus.clear();
        for (ends, word) in [
            ([0.0, 1.0], "full"),
            ([0.0, 0.05], "at-the-foot"),
            ([1.0, 1.0], "together"),
            ([0.176, 0.806], "under-both"),
            ([0.2281, 0.55], "under-low"),
            ([0.5146, 0.71], "under-high"),
            ([0.4831, 0.4831], "together-between"),
        ] {
            holds(&mut alone, ends);
            draw(&mut alone, word);
        }
        holds(&mut alone, [0.1, 0.35]);
        // Past the moments in which an edit just sent hides what the engine says.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let state = |value, state, clip| Some((value, state, clip));
        let (following, taken) = (AutomationState::Following, AutomationState::Overridden);
        alone.automation([state(0.4, following, None), state(0.85, following, None)]);
        draw(&mut alone, "driven");
        alone.automation([state(0.1, taken, Some(0.3)), state(0.35, taken, Some(0.85))]);
        draw(&mut alone, "overridden");
        alone.automation([None, None]);
        map_mode::update(&mut alone.window.app, map_mode::Action::Toggle);
        draw(&mut alone, "map");
        map_mode::update(&mut alone.window.app, map_mode::Action::Toggle);
        crate::detail_switch::capture(&mut alone.window.app, "device-off");
        draw(&mut alone, "off");
        let mut row = span([0.3, 0.65]);
        for _ in 0..3 {
            act(&mut row.window.app, Action::Add(row.id, true));
        }
        for (ends, word) in [([0.3, 0.65], "row"), ([0.0, 1.0], "row-full")] {
            holds(&mut row, ends);
            draw(&mut row, word);
        }
        for names in [
            &["lo", "hi", "gain"][..],
            &["lo", "hi", "gain", "rate", "mix"],
        ] {
            let mut span = span_of(names, [0.3, 0.65]);
            draw(&mut span, &format!("beside-{}", names.len() - 2));
            crate::device_chain::press_fold(&mut span.window.app, span.id);
            for at in 0..2 {
                let key = span.fields().1[at].key.clone();
                let part = super::super::display::Part::Argument(key);
                act(&mut span.window.app, Action::SelectPart(span.id, part));
                draw(&mut span, &format!("editor-{}-{at}", names.len() - 2));
            }
        }
    }
}

#[test]
fn a_click_with_a_tremor_selects_the_figure_and_moves_nothing() {
    for at in [0, 1] {
        let mut span = span([0.2, 0.6]);
        let figure = figures(&span)[at].center();
        span.window.rest();
        to(&mut span, figure);
        span.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
        to(&mut span, figure + iced::Vector::new(1.0, -1.0));
        span.let_go();
        assert_eq!(span.place(), [0.2, 0.6]);
        let id = ControlId::field(View::Track, span.draft(at));
        assert!(span.window.app.control_focus.has(id), "{at}");
    }
}

#[test]
fn the_window_losing_focus_sends_both_ends_that_a_key_and_a_drag_have() {
    let mut span = span([0.2, 0.6]);
    let (key, _) = span.fields();
    let mode = SendMode::OnRelease;
    span.define(DefinitionEdit::SetParameterSendMode { key, mode });
    press(&mut span, 0.2);
    span.let_go();
    span.window.hold(Key::Named(Named::ArrowUp));
    press(&mut span, 0.6);
    let position = at(&span, 0.8);
    to(&mut span, position);
    assert_eq!(span.place(), [0.2, 0.6], "not yet");
    let blur = iced::Event::Window(iced::window::Event::Unfocused);
    span.window.event(blur);
    to(&mut span, position);
    span.close_to([0.21, 0.8]);
    assert!(span.window.app.parameter_gesture.is_empty());
}

/// Up is held on the bar and low is dragged: both ends are sent, low stays where the pointer left it, and the
/// whole is one step to undo.
#[test]
fn an_end_dragged_while_an_arrow_holds_the_bar_stays_and_both_ends_are_sent() {
    for mode in [SendMode::Continuous, SendMode::OnRelease] {
        let mut span = span([0.2, 0.6]);
        let (key, _) = span.fields();
        span.define(DefinitionEdit::SetParameterSendMode { key, mode });
        press(&mut span, 0.4);
        span.let_go();
        let up = || Key::Named(Named::ArrowUp);
        span.window.hold(up());
        press(&mut span, 0.21);
        for x in [0.25, 0.31] {
            let position = at(&span, x);
            to(&mut span, position);
        }
        span.let_go();
        span.close_to([0.31, 0.61]);
        span.window.release(up());
        span.close_to([0.31, 0.61]);
        assert!(span.window.app.parameter_gesture.is_empty());
        assert_eq!(span.undos_to([0.2, 0.6]), 1, "{mode:?}");
    }
}
