use super::*;
use crate::control::hand_events::{
    BLUR, EVENT, LIFT, NONE, NOWHERE, PRESS, SHIFT, key, key_up, modifiers, moved,
};
use crate::control::{LIVE_DARK, LIVE_LIGHT};
use crate::control_focus::test_registry::{TestHelp, TestKey};
use crate::control_focus::{ControlId, ControlOwner, View};
use crate::gesture_clock::test::Clock;
use qtable_engine::model::TrackId;

fn id() -> ControlId<TestKey> {
    let owner = ControlOwner::Track(TrackId(1));
    ControlId::action(View::Track, "colour", owner)
}

/// A hundred pixels each way.
const BOUNDS: Rectangle = Rectangle {
    x: 10.0,
    y: 20.0,
    width: 100.0,
    height: 100.0,
};

fn at(x: f32, y: f32) -> mouse::Cursor {
    mouse::Cursor::Available(Point::new(10.0 + x, 20.0 + y))
}

type Host = PickerHost<fn(Picked) -> Picked, TestKey>;

struct Player {
    host: Host,
    state: <Host as Program<Picked>>::State,
    /// Whether the app draws the part anew after each thing it is told.
    drawn: bool,
    /// Its presses are as far apart as the test makes them, however slow the machine.
    clock: Clock,
}

impl Player {
    fn new(part: Part, colour: PickedColour) -> Self {
        let kind = Picker {
            part,
            colour,
            clip: None,
            course: None,
            in_popup: false,
        };
        let host = PickerHost {
            control: Control::new(id(), TestHelp::SurfaceNumber, kind),
            theme: LIVE_DARK,
            focused: true,
            shift: false,
            live: true,
            on_pick: (|picked| picked) as fn(Picked) -> Picked,
        };
        Self {
            host,
            state: Default::default(),
            drawn: true,
            clock: Clock::new(),
        }
    }

    fn send(&mut self, event: &canvas::Event, cursor: mouse::Cursor) -> Option<Picked> {
        self.clock.advance(EVENT);
        let action = self.host.update(&mut self.state, event, BOUNDS, cursor);
        let said = action.and_then(|action| action.into_inner().0);
        // The app shows what it was told, as the face does.
        if self.drawn
            && let Some(Picked::Change(colour) | Picked::Release(colour)) = said
        {
            self.host.control.kind.colour = colour;
        }
        said
    }

    fn drag(&mut self, x: f32, y: f32) -> Option<Picked> {
        self.send(&moved(at(x, y)), at(x, y))
    }

    fn key(&mut self, name: Named, modifiers: keyboard::Modifiers) -> PickedColour {
        self.send(&key(name, modifiers, false), NOWHERE);
        self.send(&key_up(name), NOWHERE);
        self.host.control.kind.colour
    }
}

fn colour(hue: f64, saturation: f64, brightness: f64) -> PickedColour {
    PickedColour::new(hue, saturation, brightness)
}

#[track_caller]
fn near(colour: PickedColour, expected: PickedColour) {
    let parts = |c: PickedColour| [c.hue / 360.0, c.saturation, c.brightness, c.alpha];
    let close = parts(colour)
        .iter()
        .zip(parts(expected))
        .all(|(a, b)| (a - b).abs() < 1e-9);
    assert!(close, "{colour:?}, not {expected:?}");
}

#[test]
fn a_press_puts_the_handle_under_the_pointer_and_a_drag_goes_on_from_there() {
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    let pressed = field.send(&PRESS, at(10.0, 10.0));
    let Some(Picked::Change(pressed)) = pressed else {
        panic!("a change, not {pressed:?}")
    };
    near(pressed, colour(36.0, 0.9, 0.7));
    let Some(Picked::Change(dragged)) = field.drag(20.0, 30.0) else {
        panic!("a change")
    };
    near(dragged, colour(72.0, 0.7, 0.7));
    assert_eq!(
        field.send(&LIFT, at(20.0, 30.0)),
        Some(Picked::Release(dragged))
    );
    // A press alone is a change that ends.
    field.send(&PRESS, at(75.0, 50.0));
    let left = field.send(&LIFT, at(75.0, 50.0));
    assert_eq!(left, Some(Picked::Release(colour(270.0, 0.5, 0.7))));
}

#[test]
fn a_press_on_a_strip_sets_its_own_part_alone() {
    let before = PickedColour {
        alpha: 0.4,
        ..colour(32.0, 0.8, 0.5)
    };
    for (part, after) in [
        (
            Part::Brightness,
            PickedColour {
                brightness: 0.9,
                ..before
            },
        ),
        (
            Part::Alpha,
            PickedColour {
                alpha: 0.9,
                ..before
            },
        ),
    ] {
        let mut strip = Player::new(part, before);
        // As far up the strip as anywhere.
        strip.send(&PRESS, at(90.0, 80.0));
        assert_eq!(strip.host.control.kind.colour, after);
    }
}

/// A press on the handle, off its middle and also where an edge holds it in, moves nothing; a drag from there
/// moves it by as much as the pointer.
#[test]
fn a_press_on_the_handle_doesnt_move_it() {
    let clear = |alpha| PickedColour {
        alpha,
        ..colour(180.0, 0.5, 0.7)
    };
    for (part, held, press) in [
        (Part::Field, colour(180.0, 0.5, 0.7), [53.0, 48.0]),
        (Part::Field, colour(0.0, 0.0, 0.7), [7.0, 93.0]),
        (Part::Brightness, colour(180.0, 0.5, 0.7), [72.0, 5.0]),
        (Part::Brightness, colour(180.0, 0.5, 1.0), [96.0, 5.0]),
        (Part::Alpha, clear(0.0), [3.0, 5.0]),
    ] {
        let mut player = Player::new(part, held);
        let [x, y] = press;
        assert_eq!(player.send(&PRESS, at(x, y)), None, "{part:?}");
        assert_eq!(player.send(&LIFT, at(x, y)), None, "{part:?}");
        assert_eq!(player.host.control.kind.colour, held);
    }
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    field.send(&PRESS, at(53.0, 48.0));
    field.drag(63.0, 68.0);
    near(field.host.control.kind.colour, colour(216.0, 0.3, 0.7));
}

#[test]
fn shift_jumps_too_and_then_moves_a_quarter_as_far_and_an_edge_waits_for_the_pointer() {
    let mut strip = Player::new(Part::Brightness, colour(32.0, 1.0, 0.1));
    strip.host.shift = true;
    strip.send(&PRESS, at(50.0, 5.0));
    near(strip.host.control.kind.colour, colour(32.0, 1.0, 0.5));
    strip.drag(90.0, 5.0);
    near(strip.host.control.kind.colour, colour(32.0, 1.0, 0.6));
    strip.send(&LIFT, at(90.0, 5.0));
    strip.host.shift = false;
    strip.send(&PRESS, at(80.0, 5.0));
    strip.drag(120.0, 5.0);
    near(strip.host.control.kind.colour, colour(32.0, 1.0, 1.0));
    // Up and down is nothing to a strip, and the handle is under the pointer again.
    strip.drag(90.0, 95.0);
    near(strip.host.control.kind.colour, colour(32.0, 1.0, 0.9));
}

/// The first press put the handle there, and the second asks for the default.
#[test]
fn a_double_click_asks_for_the_default() {
    for part in [Part::Field, Part::Brightness, Part::Alpha] {
        let mut player = Player::new(part, colour(32.0, 1.0, 0.2));
        player.send(&PRESS, at(50.0, 5.0));
        player.send(&LIFT, at(50.0, 5.0));
        let second = player.send(&PRESS, at(50.0, 5.0));
        assert_eq!(second, Some(Picked::Home), "{part:?}");
        assert_eq!(player.drag(80.0, 5.0), None);
    }
}

#[test]
fn arrows_step_the_hue_round_and_the_saturation_to_its_ends() {
    use Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    let mut field = Player::new(Part::Field, colour(1.8, 0.995, 1.0));
    near(field.key(ArrowRight, NONE), colour(5.4, 0.995, 1.0));
    near(field.key(ArrowRight, SHIFT), colour(6.3, 0.995, 1.0));
    near(field.key(ArrowUp, NONE), colour(6.3, 1.0, 1.0));
    near(field.key(ArrowUp, NONE), colour(6.3, 1.0, 1.0));
    near(field.key(ArrowDown, NONE), colour(6.3, 0.99, 1.0));
    near(field.key(ArrowLeft, NONE), colour(2.7, 0.99, 1.0));
    near(field.key(ArrowLeft, NONE), colour(359.1, 0.99, 1.0));
    near(field.key(ArrowRight, NONE), colour(2.7, 0.99, 1.0));
}

#[test]
fn a_strip_steps_by_up_and_down_alone() {
    let mut strip = Player::new(Part::Alpha, colour(32.0, 1.0, 1.0));
    let clear = |alpha| PickedColour {
        alpha,
        ..colour(32.0, 1.0, 1.0)
    };
    near(strip.key(Named::ArrowDown, NONE), clear(0.99));
    near(strip.key(Named::ArrowLeft, NONE), clear(0.99));
    near(strip.key(Named::ArrowUp, SHIFT), clear(0.9925));
}

#[test]
fn a_held_arrow_is_one_gesture_ended_as_it_comes_up() {
    let mut field = Player::new(Part::Field, colour(36.0, 0.5, 1.0));
    let right = Named::ArrowRight;
    // A repeat of a key that went down elsewhere starts nothing.
    assert_eq!(field.send(&key(right, NONE, true), NOWHERE), None);
    for repeat in [false, true, true] {
        let said = field.send(&key(right, NONE, repeat), NOWHERE);
        assert!(matches!(said, Some(Picked::Change(_))), "{said:?}");
    }
    let Some(Picked::Release(ended)) = field.send(&key_up(right), NOWHERE) else {
        panic!("a release")
    };
    near(ended, colour(46.8, 0.5, 1.0));
    // The window losing the keyboard ends one too.
    field.send(&key(right, NONE, false), NOWHERE);
    let ended = field.send(&BLUR, NOWHERE);
    assert!(matches!(ended, Some(Picked::Release(_))), "{ended:?}");
}

#[test]
fn map_mode_takes_every_part_from_the_hand() {
    let mut field = Player::new(Part::Field, colour(36.0, 0.5, 1.0));
    field.host.live = false;
    field.send(&PRESS, at(10.0, 10.0));
    assert_eq!(field.drag(60.0, 60.0), None);
    let right = key(Named::ArrowRight, NONE, false);
    assert_eq!(field.send(&right, NOWHERE), None);
}

#[track_caller]
fn says(said: Option<Picked>, expected: Picked) {
    match (said, expected) {
        (Some(Picked::Change(said)), Picked::Change(expected))
        | (Some(Picked::Release(said)), Picked::Release(expected)) => near(said, expected),
        _ => panic!("{said:?}, not {expected:?}"),
    }
}

/// Moves that come faster than the part is drawn each go on from the one before, not from what it shows.
#[test]
fn several_moves_between_draws_add_up() {
    use Picked::{Change, Release};
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    field.drawn = false;
    // From the handle, a little off its middle.
    assert_eq!(field.send(&PRESS, at(52.0, 49.0)), None);
    says(field.drag(62.0, 49.0), Change(colour(216.0, 0.5, 0.7)));
    says(field.drag(62.0, 29.0), Change(colour(216.0, 0.7, 0.7)));
    // Out past the top the handle waits, though it wasn't put under the pointer.
    says(field.drag(62.0, -21.0), Change(colour(216.0, 1.0, 0.7)));
    assert_eq!(field.drag(62.0, -5.0), None);
    field.send(&modifiers(SHIFT), NOWHERE);
    let off = mouse::Cursor::Levitating(Point::new(10.0 + 82.0, 20.0 - 5.0));
    let on = colour(234.0, 1.0, 0.7);
    says(field.send(&moved(off), off), Change(on));
    says(field.send(&LIFT, at(82.0, -5.0)), Release(on));
    // Each key says the whole colour, with what the other has done.
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    field.drawn = false;
    let (right, up) = (Named::ArrowRight, Named::ArrowUp);
    field.send(&key(right, NONE, false), NOWHERE);
    let both = colour(183.6, 0.51, 0.7);
    says(field.send(&key(up, NONE, false), NOWHERE), Change(both));
    says(field.send(&key_up(right), NOWHERE), Release(both));
}

#[test]
fn the_window_losing_focus_and_map_mode_coming_on_end_a_drag_and_a_held_arrow_where_they_are() {
    let right = key(Named::ArrowRight, NONE, false);
    let ends: [fn(&mut Player) -> Option<Picked>; 2] = [
        |field| field.send(&BLUR, NOWHERE),
        // Whatever the part hears next, which here is the pointer.
        |field| {
            field.host.live = false;
            let said = field.drag(90.0, 90.0);
            field.host.live = true;
            said
        },
    ];
    for end in ends {
        let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
        field.send(&PRESS, at(10.0, 10.0));
        field.drag(20.0, 30.0);
        says(end(&mut field), Picked::Release(colour(72.0, 0.7, 0.7)));
        assert_eq!(field.drag(60.0, 60.0), None, "nothing is held any more");
        field.send(&right, NOWHERE);
        says(end(&mut field), Picked::Release(colour(75.6, 0.7, 0.7)));
        assert_eq!(field.send(&key_up(Named::ArrowRight), NOWHERE), None);
        // A press on the handle that moved nothing ends with nothing said.
        let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
        field.send(&PRESS, at(50.0, 50.0));
        assert_eq!(end(&mut field), None);
        assert_eq!(field.drag(60.0, 60.0), None);
    }
}

#[test]
fn a_part_that_is_not_selected_takes_no_arrow_and_a_drag_takes_none_either() {
    let right = |repeat| key(Named::ArrowRight, NONE, repeat);
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    field.host.focused = false;
    assert_eq!(field.send(&right(false), NOWHERE), None);
    field.host.focused = true;
    field.send(&right(false), NOWHERE);
    field.host.focused = false;
    let ended = Picked::Release(colour(183.6, 0.5, 0.7));
    says(field.send(&right(true), NOWHERE), ended);
    field.host.focused = true;
    field.send(&PRESS, at(10.0, 10.0));
    assert_eq!(field.send(&right(false), NOWHERE), None);
    assert_eq!(field.send(&key_up(Named::ArrowRight), NOWHERE), None);
}

struct Palette {
    host: ChipsHost<fn(Chipped) -> Chipped, TestKey>,
    state: Along,
}

impl Palette {
    /// Colours at the places 0, 1, 4 and 7.
    fn new() -> Self {
        let mut palette = vec![None; PALETTE_COLOURS];
        for place in [0, 1, 4, 7] {
            palette[place] = Some(colour(place as f64 * 40.0, 1.0, 1.0));
        }
        let kind = Chips {
            palette,
            lit: None,
            chosen: 0,
            in_popup: false,
        };
        let host = ChipsHost {
            control: Control::new(id(), TestHelp::SurfaceNumber, kind),
            theme: LIVE_DARK,
            focused: true,
            live: true,
            on_chip: (|chipped| chipped) as fn(Chipped) -> Chipped,
        };
        let state = Along::default();
        Self { host, state }
    }

    fn send(&mut self, event: &canvas::Event, cursor: mouse::Cursor) -> Option<Chipped> {
        let action = self.host.update(&mut self.state, event, BOUNDS, cursor);
        let said = action.and_then(|action| action.into_inner().0);
        if let Some(Chipped::Take(place, _)) = said {
            self.host.control.kind.chosen = place;
        }
        said
    }

    /// A press in the middle of the chip at `place`.
    fn press(&mut self, place: usize, button: mouse::Button) -> Option<Chipped> {
        let middle = chips(Rectangle::with_size(BOUNDS.size()))[place].center();
        let press = mouse::Event::ButtonPressed(button);
        self.send(&canvas::Event::Mouse(press), at(middle.x, middle.y))
    }
}

#[test]
fn a_chip_is_taken_filled_or_asked_for_its_menu_by_a_press() {
    let mut palette = Palette::new();
    let left = mouse::Button::Left;
    assert_eq!(palette.press(4, left), Some(Chipped::Take(4, true)));
    assert_eq!(palette.press(5, left), Some(Chipped::Fill(5)));
    let right = mouse::Button::Right;
    assert_eq!(palette.press(1, right), Some(Chipped::Menu(1)));
    palette.host.live = false;
    assert_eq!(palette.press(4, left), None);
}

#[test]
fn left_and_right_take_each_chip_passed_but_the_empty_ones() {
    let mut palette = Palette::new();
    let mut said = vec![];
    for repeat in [false, true, true, true] {
        said.push(palette.send(&key(Named::ArrowRight, NONE, repeat), NOWHERE));
    }
    let take = |place| Some(Chipped::Take(place, false));
    assert_eq!(said, [take(1), take(4), take(7), None]);
    let end = palette.send(&key_up(Named::ArrowRight), NOWHERE);
    assert_eq!(end, Some(Chipped::Take(7, true)));
    let left = palette.send(&key(Named::ArrowLeft, NONE, false), NOWHERE);
    assert_eq!(left, take(4));
    assert_eq!(
        palette.send(&BLUR, NOWHERE),
        Some(Chipped::Take(4, true)),
        "the window going ends it"
    );
    // At the end there is nothing to take, and so nothing to end.
    palette.host.control.kind.chosen = 7;
    assert_eq!(
        palette.send(&key(Named::ArrowRight, NONE, false), NOWHERE),
        None
    );
    assert_eq!(palette.send(&key_up(Named::ArrowRight), NOWHERE), None);
    // Up and down are not the chips'.
    assert_eq!(
        palette.send(&key(Named::ArrowUp, NONE, false), NOWHERE),
        None
    );
}

#[test]
fn chips_and_mapped_parts_fill_their_row_without_touching() {
    for width in [109.0, 110.0, 216.0] {
        let row = Rectangle::with_size(Size::new(width, 11.0));
        let places = chips(row);
        assert_eq!(places[0].x, 0.0);
        let last = places[PALETTE_COLOURS - 1];
        assert_eq!(last.x + last.width, width);
        for pair in places.windows(2) {
            assert_eq!(pair[0].x + pair[0].width + CHIP_GAP, pair[1].x);
        }
        for count in [3, 4] {
            let parts = parted(row.size(), count);
            assert_eq!(parts.len(), count);
            let last = parts[count - 1];
            assert_eq!(last.x + last.width, width);
            for pair in parts.windows(2) {
                assert_eq!(pair[0].x + pair[0].width + 1.0, pair[1].x);
            }
        }
    }
}

/// `program` drawn off-screen, `size` large, as rows of pixels.
fn drawn<M: 'static>(
    program: impl Program<M> + 'static,
    size: Size,
) -> impl Fn(f32, f32) -> [u8; 3] {
    use iced::advanced::renderer::Headless;
    let (width, height) = (size.width as u32, size.height as u32);
    let mut renderer = iced::futures::executor::block_on(<Renderer as Headless>::new(
        iced::Font::DEFAULT,
        iced::Pixels(12.0),
        Some("tiny-skia"),
    ))
    .expect("the software renderer");
    let widget = crate::control::pixels::Canvas::new(LIVE_DARK.pixels, program)
        .width(size.width)
        .height(size.height);
    let mut ui = iced_runtime::UserInterface::build(
        iced::Element::from(widget),
        size,
        iced_runtime::user_interface::Cache::default(),
        &mut renderer,
    );
    let style = iced::advanced::renderer::Style {
        text_color: Color::WHITE,
    };
    ui.draw(&mut renderer, &iced::Theme::Dark, &style, NOWHERE);
    let pixels = renderer.screenshot(Size::new(width, height), 1.0, Color::BLACK);
    move |x, y| {
        let at = (y as u32 * width + x as u32) as usize * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    }
}

fn picker(part: Part, colour: PickedColour, theme: Theme, inactive: bool) -> impl Program<Picked> {
    let mut host = Player::new(part, colour).host;
    host.theme = theme;
    host.control.state.inactive = inactive;
    host
}

#[track_caller]
fn looks_like(pixel: [u8; 3], colour: PickedColour, where_: &str) {
    let ink = colour.rgb().map(|part| part * 255.0);
    let off = |(is, should): (&u8, f64)| (f64::from(*is) - should).abs();
    let most = pixel.iter().zip(ink).map(off).fold(0.0, f64::max);
    assert!(most <= 6.0, "{where_}: {pixel:?}, not {ink:?}");
}

#[test]
fn the_field_and_strips_show_the_colour_a_hand_would_get_there() {
    let size = Size::new(110.0, 60.0);
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        for brightness in [1.0, 0.5] {
            // The handle stands in a corner, out of the way.
            let field = drawn(
                picker(Part::Field, colour(0.0, 0.0, brightness), theme, false),
                size,
            );
            for (x, y) in [(20.0, 10.0), (55.0, 30.0), (90.0, 5.0), (70.0, 50.0)] {
                let there = colour(
                    f64::from((x + 0.5) / 110.0) * 360.0,
                    f64::from(1.0 - (y + 0.5) / 60.0),
                    brightness,
                );
                looks_like(field(x, y), there, "the field");
            }
        }
        let strip = picker(Part::Brightness, colour(32.0, 1.0, 0.0), theme, false);
        let strip = drawn(strip, Size::new(110.0, 10.0));
        for x in [30.0, 80.0] {
            let there = colour(32.0, 1.0, f64::from((x + 0.5) / 110.0));
            looks_like(strip(x, 5.0), there, "the strip");
        }
    }
}

#[test]
fn a_device_that_is_off_veils_the_colours_and_leaves_them_apart() {
    let size = Size::new(110.0, 60.0);
    let shown = |inactive| {
        drawn(
            picker(Part::Field, colour(0.0, 0.0, 1.0), LIVE_DARK, inactive),
            size,
        )
    };
    let (on, off) = (shown(false), shown(true));
    let spread = |[r, g, b]: [u8; 3]| r.max(g).max(b) - r.min(g).min(b);
    let (red, blue) = ((4.0, 4.0), (73.0, 4.0));
    assert!(spread(off(red.0, red.1)) < spread(on(red.0, red.1)) / 2);
    let apart = |a: [u8; 3], b: [u8; 3]| a[0].abs_diff(b[0]).max(a[2].abs_diff(b[2]));
    assert!(apart(off(red.0, red.1), off(blue.0, blue.1)) > 40);
    // A swatch's bar and the chips too, each by its own paint.
    let bar = |inactive| {
        let kind = Bar {
            colour: colour(0.0, 1.0, 1.0),
            clip: None,
        };
        let mut host = BarHost::<Picked, TestKey> {
            control: Control::new(id(), TestHelp::SurfaceNumber, kind),
            theme: LIVE_DARK,
            on_press: None,
        };
        host.control.state.inactive = inactive;
        drawn(host, size)(50.0, 30.0)
    };
    let chip = |inactive| {
        let mut host = Palette::new().host;
        host.control.state.inactive = inactive;
        drawn(host, size)(6.0, 30.0)
    };
    for (on, off) in [(bar(false), bar(true)), (chip(false), chip(true))] {
        assert_eq!(on, [255, 0, 0]);
        assert!(spread(off) < spread(on) / 2 && spread(off) > 40, "{off:?}");
    }
}

#[test]
fn a_bar_shows_the_clips_colour_at_its_foot_and_the_board_through_a_clear_one() {
    let bar = |alpha, clip| {
        let kind = Bar {
            colour: PickedColour {
                alpha,
                ..colour(120.0, 1.0, 1.0)
            },
            clip,
        };
        let host = BarHost::<Picked, TestKey> {
            control: Control::new(id(), TestHelp::SurfaceNumber, kind),
            theme: LIVE_DARK,
            on_press: None,
        };
        drawn(host, Size::new(110.0, 22.0))
    };
    let green = [0, 255, 0];
    let opaque = bar(1.0, None);
    assert_eq!([opaque(5.0, 5.0), opaque(100.0, 20.0)], [green; 2]);
    let taken = bar(1.0, Some(colour(240.0, 1.0, 1.0)));
    assert_eq!([taken(5.0, 5.0), taken(5.0, 20.0)], [green, [0, 0, 255]]);
    let clear = bar(0.0, None);
    assert_eq!(clear(5.0, 5.0), green);
    let checks = [clear(57.0, 2.0), clear(62.0, 2.0)];
    assert_eq!(checks, [[0x5a; 3], [0x9a; 3]]);
}

#[test]
fn a_move_up_or_down_from_a_strips_handle_says_nothing() {
    let held = colour(180.0, 0.5, 0.7);
    for (part, x) in [(Part::Brightness, 70.0), (Part::Alpha, 98.0)] {
        let mut strip = Player::new(part, held);
        assert_eq!(strip.send(&PRESS, at(x, 50.0)), None);
        for y in [49.0, 20.0, 80.0] {
            assert_eq!(strip.drag(x, y), None, "{part:?}");
        }
        assert_eq!(strip.send(&LIFT, at(x, 80.0)), None, "{part:?}");
        strip.send(&PRESS, at(x, 5.0));
        assert!(strip.drag(x - 10.0, 0.0).is_some(), "across still counts");
    }
}

#[test]
fn the_window_losing_focus_ends_a_drag_and_the_arrow_held_through_it() {
    let mut field = Player::new(Part::Field, colour(180.0, 0.5, 0.7));
    field.send(&key(Named::ArrowRight, NONE, false), NOWHERE);
    field.send(&PRESS, at(10.0, 10.0));
    field.drag(20.0, 30.0);
    let left = Picked::Release(colour(72.0, 0.7, 0.7));
    says(field.send(&BLUR, NOWHERE), left);
    assert_eq!(field.drag(60.0, 60.0), None, "nothing is held any more");
    assert_eq!(field.send(&key_up(Named::ArrowRight), NOWHERE), None);
}
