//! What was refused shows without its hue: its frame is twice as thick as at rest, and takes no more room.
use super::pad::{Pad, Shape};
use super::path_field::Prefix;
use super::{Control, Controls, LIVE_DARK, LIVE_LIGHT, Number, PathField, Text, Theme, TimeField};
use crate::control_focus::test_registry::{TestHelp, TestKey, TestMessage};
use crate::control_focus::{ControlFocus, ControlId, View};
use iced::advanced::{Layout, Renderer as _, layout, renderer, renderer::Headless, widget::Tree};
use iced::{Color, Element, Rectangle, Size, mouse};
use qtable_engine::model::TimeSignature;

const ROOM: Size = Size::new(120.0, 40.0);
const KINDS: [&str; 7] = [
    "text",
    "number",
    "top bar",
    "time",
    "path",
    "path with its switch",
    "pad",
];

fn control(theme: Theme, kind: &str, refused: bool) -> Element<'static, TestMessage> {
    let focus = ControlFocus::default();
    let controls = Controls::new(theme, &focus);
    let id = ControlId::field(View::Track, TestKey(1));
    let help = TestHelp::SurfaceNumber;
    let typed = |_| TestMessage::Tick;
    let number = |number| {
        let control = Control::new(id, help, number).invalid(refused);
        controls.number(control, "", typed, TestMessage::Commit, None)
    };
    match kind {
        "text" => {
            let placeholder = "".into();
            let control = Control::new(id, help, Text { placeholder }).invalid(refused);
            controls.text(control, "", typed, TestMessage::Commit)
        }
        "number" => number(Number::new("")),
        "top bar" => number(Number::new("").chrome()),
        "time" => {
            let field = TimeField::duration(TimeSignature::default());
            let control = Control::new(id, help, field).invalid(refused);
            controls.time_field(control, "", typed, TestMessage::Commit)
        }
        "path" | "path with its switch" => {
            let switch = kind != "path";
            let path = PathField {
                placeholder: "",
                prefix: Prefix::default(),
                absolute: switch.then_some(false),
                subject: qtable_engine::model::TrackId(1),
                end_when_idle: false,
                flash: None,
            };
            let control = Control::new(id, help, path).invalid(refused);
            let (submit, focus) = (TestMessage::Commit, TestMessage::Tick);
            let absolute = switch.then_some(TestMessage::Cancel);
            controls.path(control, "", typed, submit, focus, absolute)
        }
        _ => {
            let size = Size::new(80.0, 16.0);
            let shape = Shape::Row { number: 22.0 };
            let control = Control::new(id, help, Pad { size, shape }).invalid(refused);
            controls.pad(control, Some(TestMessage::Tick))
        }
    }
}

/// The size a control takes, and its pixels by row, `scale` of them to the point.
fn drawn(theme: Theme, kind: &str, refused: bool, scale: usize) -> (Size, Vec<Vec<[u8; 4]>>) {
    pixels(control(theme, kind, refused), scale)
}

/// The size `element` takes in `ROOM`, and its pixels by row, `scale` of them to the point.
pub(super) fn pixels<M>(mut element: Element<'_, M>, scale: usize) -> (Size, Vec<Vec<[u8; 4]>>) {
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, ROOM);
    let node = (element.as_widget_mut()).layout(&mut tree, &renderer, &limits);
    let all = Rectangle::with_size(ROOM);
    renderer.reset(all);
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &all,
    );
    let pixels = |points: f32| points as usize * scale;
    let whole = Size::new(pixels(ROOM.width) as u32, pixels(ROOM.height) as u32);
    let shot = renderer.screenshot(whole, scale as f32, Color::BLACK);
    let size = node.size();
    let rows = shot.as_chunks::<4>().0.chunks(pixels(ROOM.width));
    let own = rows
        .take(pixels(size.height))
        .map(|row| row[..pixels(size.width)].to_vec());
    (size, own.collect())
}

/// How many pixels from the start of `line` hold its first one's colour.
pub(super) fn run(line: impl Iterator<Item = [u8; 4]>) -> usize {
    let mut line = line.peekable();
    let first = *line.peek().expect("a pixel");
    line.take_while(|pixel| *pixel == first).count()
}

#[test]
fn a_refused_frame_is_twice_as_thick_as_one_at_rest_and_takes_no_more_room() {
    let themes = [("Dark", LIVE_DARK), ("Light", LIVE_LIGHT)];
    for ((name, theme), scale) in themes.into_iter().flat_map(|t| [(t, 1), (t, 2)]) {
        for kind in KINDS {
            let about = format!("{kind}, {name}, {scale} pixels to the point");
            let (rest, _) = drawn(theme, kind, false, scale);
            let (size, rows) = drawn(theme, kind, true, scale);
            assert_eq!(size, rest, "{about}");
            let (across, down) = (rows[0].len() / 2, rows.len() / 2);
            let ink = theme.alert_ink.into_rgba8();
            assert_eq!(rows[down][0], ink, "{about}: its ink");
            let row = || rows[down].iter().copied();
            let column = || rows.iter().map(|row| row[across]);
            let sides = [
                run(row()),
                run(row().rev()),
                run(column()),
                run(column().rev()),
            ];
            assert_eq!(sides, [2 * scale; 4], "{about}: left, right, top, bottom");
        }
    }
}

/// In Light, whose frames all show at rest, but for the pad's: a light above and a shadow below.
#[test]
fn a_frame_at_rest_is_one_point_thick() {
    for kind in KINDS.iter().filter(|kind| **kind != "pad") {
        let (_, rows) = drawn(LIVE_LIGHT, kind, false, 1);
        let down = rows.len() / 2;
        assert_eq!(run(rows[down].iter().copied()), 1, "{kind}");
    }
}
