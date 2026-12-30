use super::*;
use crate::control_focus::test_registry::{TestHelp, TestKey};
use crate::control_focus::{ControlOwner, View};
use qtable_engine::model::TrackId;

/// What the pad published: a change, or a release.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Change(Set),
    Release(Set),
    Figure(usize),
}
use Said::{Change, Release};

type Host = Hosted<'static, fn(Set) -> Said, fn(Set) -> Said, fn(usize) -> Said, TestKey>;

fn pad(press: JointPress, release: JointRelease) -> Host {
    let kind = XyPad {
        at: [0.5, 0.25],
        default: [0.1, 0.9],
        nudge: [Nudge::NORMALIZED, Nudge::continuous(0.0, 1.0, 0.1)],
        press,
        release,
        clip: None,
    };
    let owner = ControlOwner::Track(TrackId(1));
    let id = ControlId::action(View::Track, "pad", owner);
    Hosted {
        control: Control::new(id, TestHelp::SurfaceNumber, kind),
        theme: crate::control::LIVE_DARK,
        focused: true,
        shift: false,
        live: true,
        path: None,
        on_change: Change,
        on_release: Release,
        figures: [None; 2],
        on_figure: Said::Figure,
    }
}

/// A hundred pixels of room each way.
const BOUNDS: Rectangle = Rectangle {
    x: 10.0,
    y: 20.0,
    width: 100.0 + 2.0 * MARGIN,
    height: 100.0 + 2.0 * MARGIN,
};

/// The point `x`, `y` hundredths into the room, y up.
fn at(x: f32, y: f32) -> mouse::Cursor {
    mouse::Cursor::Available(Point::new(10.0 + MARGIN + x, 120.0 + MARGIN - y))
}

struct Player {
    host: Host,
    state: Hand<TestKey>,
}

impl Player {
    fn new(press: JointPress, release: JointRelease) -> Self {
        Self {
            host: pad(press, release),
            state: Hand::default(),
        }
    }
    fn send(&mut self, event: canvas::Event, cursor: mouse::Cursor) -> Option<Said> {
        let action = self.host.update(&mut self.state, &event, BOUNDS, cursor);
        let said = action.and_then(|action| action.into_inner().0);
        // The app shows what it was told, as the face does.
        if let Some(Change(set) | Release(set)) = said {
            for (at, set) in self.host.control.kind.at.iter_mut().zip(set) {
                *at = set.unwrap_or(*at);
            }
        }
        said
    }
    fn press(&mut self, x: f32, y: f32) -> Option<Said> {
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        self.send(canvas::Event::Mouse(press), at(x, y))
    }
    fn drag(&mut self, x: f32, y: f32) -> Option<Said> {
        let cursor = at(x, y);
        let position = cursor.position().unwrap();
        let moved = canvas::Event::Mouse(mouse::Event::CursorMoved { position });
        self.send(moved, cursor)
    }
    fn let_go(&mut self, x: f32, y: f32) -> Option<Said> {
        let up = mouse::Event::ButtonReleased(mouse::Button::Left);
        self.send(canvas::Event::Mouse(up), at(x, y))
    }
    fn shift(&mut self, down: bool) {
        let modifiers = if down {
            keyboard::Modifiers::SHIFT
        } else {
            keyboard::Modifiers::NONE
        };
        let changed = canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));
        assert_eq!(self.send(changed, mouse::Cursor::Unavailable), None);
    }
    fn key(&mut self, key: Named, modifiers: keyboard::Modifiers, repeat: bool) -> Option<Said> {
        let native = keyboard::key::NativeCode::Unidentified;
        let down = keyboard::Event::KeyPressed {
            key: KeyName::Named(key),
            modified_key: KeyName::Named(key),
            physical_key: keyboard::key::Physical::Unidentified(native),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat,
        };
        self.send(canvas::Event::Keyboard(down), mouse::Cursor::Unavailable)
    }
    fn key_up(&mut self, key: Named) -> Option<Said> {
        let native = keyboard::key::NativeCode::Unidentified;
        let up = keyboard::Event::KeyReleased {
            key: KeyName::Named(key),
            modified_key: KeyName::Named(key),
            physical_key: keyboard::key::Physical::Unidentified(native),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::NONE,
        };
        self.send(canvas::Event::Keyboard(up), mouse::Cursor::Unavailable)
    }
    fn blur(&mut self) -> Option<Said> {
        let blur = canvas::Event::Window(iced::window::Event::Unfocused);
        self.send(blur, mouse::Cursor::Unavailable)
    }
}

const NONE: keyboard::Modifiers = keyboard::Modifiers::NONE;
const JUMP: JointPress = JointPress::Jump;
const DRAG: JointPress = JointPress::Drag;
const STAY: JointRelease = JointRelease::Stay;
const SPRING: JointRelease = JointRelease::Spring;

fn place(x: f64, y: f64) -> Set {
    [Some(x), Some(y)]
}

#[test]
fn a_press_that_jumps_puts_the_handle_under_the_pointer_at_once() {
    let mut pad = Player::new(JUMP, STAY);
    assert_eq!(pad.press(80.0, 70.0), Some(Change(place(0.8, 0.7))));
    assert_eq!(pad.drag(80.0, 60.0), Some(Change(place(0.8, 0.6))));
    // Out past two edges, the handle waits there until the pointer is back over it.
    assert_eq!(pad.drag(130.0, -40.0), Some(Change(place(1.0, 0.0))));
    assert_eq!(pad.drag(110.0, -10.0), None);
    assert_eq!(pad.drag(90.0, 20.0), Some(Change(place(0.9, 0.2))));
    assert_eq!(pad.let_go(90.0, 20.0), Some(Release(place(0.9, 0.2))));
}

#[test]
fn a_press_that_drags_is_silent_and_the_handle_moves_by_as_much_as_the_pointer() {
    let mut pad = Player::new(DRAG, STAY);
    assert_eq!(pad.press(80.0, 70.0), None);
    // One axis moved; the hand has both.
    assert_eq!(pad.drag(90.0, 70.0), Some(Change(place(0.6, 0.25))));
    assert_eq!(pad.drag(90.0, 80.0), Some(Change(place(0.6, 0.35))));
    assert_eq!(pad.drag(190.0, 80.0), Some(Change(place(1.0, 0.35))));
    // At an edge it turns round with the pointer, as a slider does.
    assert_eq!(pad.drag(180.0, 80.0), Some(Change(place(0.9, 0.35))));
    assert_eq!(pad.let_go(180.0, 80.0), Some(Release(place(0.9, 0.35))));
    assert_eq!(pad.drag(10.0, 10.0), None, "nothing is held any more");
}

#[test]
fn a_click_that_moves_nothing_sends_nothing_where_the_press_drags() {
    let mut pad = Player::new(DRAG, STAY);
    assert_eq!(
        (pad.press(80.0, 70.0), pad.let_go(80.0, 70.0)),
        (None, None)
    );
    let mut pad = Player::new(DRAG, SPRING);
    assert_eq!(
        (pad.press(80.0, 70.0), pad.let_go(80.0, 70.0)),
        (None, None)
    );
}

#[test]
fn shift_makes_a_drag_a_quarter_as_fast() {
    for press in [JUMP, DRAG] {
        let mut pad = Player::new(press, STAY);
        pad.press(50.0, 25.0);
        pad.shift(true);
        assert_eq!(pad.drag(70.0, 5.0), Some(Change(place(0.55, 0.2))));
        pad.shift(false);
        assert_eq!(pad.drag(80.0, 5.0), Some(Change(place(0.65, 0.2))));
    }
}

#[test]
fn a_double_click_goes_to_the_default_only_where_the_press_drags() {
    let mut pad = Player::new(DRAG, STAY);
    pad.press(80.0, 70.0);
    pad.let_go(80.0, 70.0);
    assert_eq!(pad.press(80.0, 70.0), Some(Release(place(0.1, 0.9))));
    assert_eq!(pad.let_go(80.0, 70.0), None);
    // Two taps on one spot are two taps.
    let mut pad = Player::new(JUMP, STAY);
    let tap = Some(Change(place(0.8, 0.7)));
    assert_eq!(pad.press(80.0, 70.0), tap);
    pad.let_go(80.0, 70.0);
    assert_eq!(pad.press(80.0, 70.0), tap);
}

#[test]
fn letting_go_of_a_pad_that_springs_sends_it_home() {
    let home = Some(Release(place(0.1, 0.9)));
    let mut pad = Player::new(JUMP, SPRING);
    pad.press(80.0, 70.0);
    assert_eq!(pad.let_go(80.0, 70.0), home);
    // So does the window losing the focus, which no release follows.
    pad.press(80.0, 70.0);
    assert_eq!(pad.blur(), home);
    assert_eq!(pad.let_go(80.0, 70.0), None);
    // An arrow key had one axis, and takes that one home.
    pad.key(Named::ArrowRight, NONE, false);
    let x_home = Some(Release([Some(0.1), None]));
    assert_eq!(pad.key_up(Named::ArrowRight), x_home);
}

#[test]
fn the_window_losing_focus_ends_a_drag_where_it_is() {
    let mut pad = Player::new(JUMP, STAY);
    pad.press(80.0, 70.0);
    assert_eq!(pad.blur(), Some(Release(place(0.8, 0.7))));
    assert_eq!(pad.drag(10.0, 10.0), None);
}

#[test]
fn arrows_step_the_axis_they_point_along_and_that_one_alone() {
    let mut pad = Player::new(JUMP, STAY);
    let x = |value| Some(Change([Some(value), None]));
    let y = |value| Some(Change([None, Some(value)]));
    assert_eq!(pad.key(Named::ArrowRight, NONE, false), x(0.51));
    assert_eq!(pad.key(Named::ArrowRight, NONE, true), x(0.52));
    // Up raises Y, by Y's own step, while the first key is still down.
    assert_eq!(pad.key(Named::ArrowUp, NONE, false), y(0.35));
    let shift = keyboard::Modifiers::SHIFT;
    assert_eq!(pad.key(Named::ArrowUp, shift, true), y(0.375));
    assert_eq!(
        pad.key_up(Named::ArrowRight),
        Some(Release([Some(0.52), None]))
    );
    assert_eq!(
        pad.key_up(Named::ArrowUp),
        Some(Release([None, Some(0.375)]))
    );
    assert_eq!(pad.key(Named::ArrowLeft, NONE, false), x(0.51));
    assert_eq!(pad.key(Named::ArrowDown, NONE, false), y(0.275));
    // Both keys held as the focus goes: both axes are let go of at once.
    assert_eq!(pad.blur(), Some(Release(place(0.51, 0.275))));
    assert_eq!(pad.key_up(Named::ArrowLeft), None);
}

#[test]
fn a_pad_that_is_not_selected_takes_no_arrow_and_one_let_go_of_ends_its_gesture() {
    let mut pad = Player::new(JUMP, STAY);
    pad.host.focused = false;
    assert_eq!(pad.key(Named::ArrowRight, NONE, false), None);
    pad.host.focused = true;
    assert_eq!(pad.key(Named::ArrowRight, NONE, true), None, "a repeat");
    pad.key(Named::ArrowRight, NONE, false);
    pad.host.focused = false;
    let ended = Some(Release([Some(0.51), None]));
    assert_eq!(pad.key(Named::ArrowRight, NONE, true), ended);
}

#[test]
fn map_mode_takes_no_press_and_maps_x_over_y() {
    let mut pad = Player::new(JUMP, STAY);
    pad.host.live = false;
    assert_eq!(pad.press(80.0, 70.0), None);
    assert_eq!(pad.key(Named::ArrowRight, NONE, false), None);
    let [x, y] = halves(Size::new(110.0, 103.0));
    assert_eq!((x.y, x.height, y.y, y.height), (0.0, 51.0, 52.0, 51.0));
}

#[test]
fn a_larger_y_is_drawn_higher_and_a_point_is_the_place_drawn_there() {
    let room = Room::of(Rectangle::with_size(BOUNDS.size()));
    let (near, far) = (MARGIN, 100.0 + MARGIN);
    assert_eq!(room.point([0.0, 0.0]), Point::new(near, far));
    assert_eq!(room.point([1.0, 1.0]), Point::new(far, near));
    for place in [[0.0, 0.0], [0.25, 0.75], [1.0, 0.5]] {
        assert_eq!(room.place(room.point(place)), place);
    }
    // Past an end it is drawn at the end.
    assert_eq!(room.point([-0.5, 2.0]), room.point([0.0, 1.0]));
}

#[test]
fn a_press_in_any_corner_reaches_both_ends_and_the_handle_shows_whole_there() {
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    for (x, y) in corners {
        // The last pixel of the pad, outside its room.
        let out = |end: f32| 100.0 * end + (MARGIN - 0.5) * (2.0 * end - 1.0);
        let mut pad = Player::new(JUMP, STAY);
        let end = place(f64::from(x), f64::from(y));
        assert_eq!(pad.press(out(x), out(y)), Some(Change(end)));
        let bounds = Rectangle::with_size(BOUNDS.size());
        let Point { x: across, y: down } = crisp(Room::of(bounds).point(pad.host.control.kind.at));
        let inside = bounds.shrink(EDGE);
        for (at, from, size) in [
            (across, inside.x, inside.width),
            (down, inside.y, inside.height),
        ] {
            assert!(at - HANDLE_REACH >= from && at + HANDLE_REACH <= from + size);
        }
    }
}

#[test]
fn the_handle_is_brighter_in_the_hand_and_grey_on_a_device_that_is_off() {
    for theme in [crate::control::LIVE_DARK, crate::control::LIVE_LIGHT] {
        let pad = pad(JUMP, STAY).control.kind;
        let ink = |inactive, interaction| {
            let state = State {
                inactive,
                ..State::default()
            };
            pad.look(&theme, state, interaction).ink
        };
        assert_eq!(ink(false, Interaction::Idle), theme.well_guide);
        assert_eq!(ink(false, Interaction::Pressed), theme.well_held);
        assert_eq!(ink(true, Interaction::Pressed), theme.text_disabled);
    }
}
